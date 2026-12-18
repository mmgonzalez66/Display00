pub mod relaunch;
mod watch;

use display00_core::ipc::{Flavor, Hyprland};
use display00_core::settings::Settings;
use display00_core::update::{self, UpdateStatus};
use display00_core::{Monitor, config, lid, profiles, service, takeover};
use serde::Serialize;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};

#[derive(Serialize)]
struct ConfigPreview {
    lua: String,
    conf: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LidStatus {
    /// Nombre de la pantalla interna (p. ej. `eDP-1`), si la hay.
    internal: Option<String>,
    /// `open` / `closed`, o `null` si el equipo no tiene tapa.
    lid: Option<&'static str>,
    enabled: bool,
    active: bool,
    /// La configuración de Hyprland ya tiene binds de tapa que pueden interferir.
    conflict: bool,
}

/// Instancia de Hyprland en ejecución, o un error claro si no la hay.
pub(crate) fn hyprland() -> Result<Hyprland, String> {
    Hyprland::discover().map_err(|_| "Hyprland no está en ejecución".to_string())
}

/// Monitores detectados por Hyprland.
#[tauri::command]
async fn get_monitors() -> Result<Vec<Monitor>, String> {
    physical_monitors()
}

/// Monitores reales (sin salidas virtuales), que son los que muestra la app.
pub(crate) fn physical_monitors() -> Result<Vec<Monitor>, String> {
    physical_monitors_of(&hyprland()?)
}

pub(crate) fn physical_monitors_of(hypr: &Hyprland) -> Result<Vec<Monitor>, String> {
    Ok(hypr
        .monitors()?
        .into_iter()
        .filter(|m| !m.is_virtual())
        .collect())
}

/// Genera (sin escribir nada) la configuración para la disposición indicada.
#[tauri::command]
fn preview_config(mut monitors: Vec<Monitor>) -> ConfigPreview {
    // Como al aplicar desde la app (ver `apply_monitors`): con el modeline HDMI permitido.
    for m in &mut monitors {
        m.modeline_ok = true;
    }
    ConfigPreview {
        lua: config::to_lua(&monitors),
        conf: config::to_conf(&monitors),
    }
}

#[tauri::command]
async fn lid_status() -> Result<LidStatus, String> {
    let hypr = hyprland()?;
    let internal = hypr
        .monitors()?
        .into_iter()
        .find(|m| m.is_internal())
        .map(|m| m.name);
    let conflict = hypr
        .bind_keys()
        .map(|keys| keys.iter().any(|k| k.contains("Lid Switch")))
        .unwrap_or(false);
    Ok(LidStatus {
        internal,
        lid: lid::state().map(|l| match l {
            lid::Lid::Open => "open",
            lid::Lid::Closed => "closed",
        }),
        enabled: Settings::load().lid_mode,
        active: service::is_running(),
        conflict,
    })
}

/// Guarda los ajustes y arranca/para el daemon según haga falta. Si la unidad la gestiona
/// un paquete (o no hace falta el daemon) no se necesita localizar el binario.
fn store_settings(settings: &Settings) -> Result<(), String> {
    // Se comprueba antes de guardar: si no, el ajuste quedaría cambiado en disco mientras
    // la interfaz muestra el error y el valor anterior.
    let bin = daemon_bin()?;
    settings.save()?;
    service::sync(settings, bin.as_deref())?;
    // El servicio ya arranca: un error del arranque al abrir la app quedó viejo.
    *DAEMON_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = None;
    Ok(())
}

/// Binario del daemon, o `None` si la unidad la gestiona un paquete; error si no hay forma
/// de arrancarlo.
fn daemon_bin() -> Result<Option<std::path::PathBuf>, String> {
    match service::find_daemon() {
        Ok(b) => Ok(Some(b)),
        Err(_) if service::is_managed() => Ok(None),
        Err(e) => Err(e),
    }
}

/// Activa o desactiva el modo tapa.
#[tauri::command]
async fn set_lid_mode(enabled: bool) -> Result<LidStatus, String> {
    let mut settings = Settings::load();
    settings.lid_mode = enabled;
    store_settings(&settings)?;
    lid_status().await
}

/// Activa o desactiva la autoconfiguración de monitores.
#[tauri::command]
async fn set_auto_configure(enabled: bool) -> Result<Settings, String> {
    let mut settings = Settings::load();
    settings.auto_configure = enabled;
    store_settings(&settings)?;
    Ok(settings)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct KnownMonitor {
    id: String,
    conf: profiles::MonitorConf,
    position: Option<profiles::Position>,
    connected: bool,
    profiles: usize,
}

/// Monitores recordados (los conectados primero).
#[tauri::command]
async fn known_monitors() -> Result<Vec<KnownMonitor>, String> {
    // Un monitors.json ilegible es un error que mostrar, no «ningún monitor recordado».
    let db = profiles::Db::load()?.unwrap_or_default();
    let connected: Vec<String> = hyprland()
        .and_then(|h| h.monitors())
        .map(|ms| {
            profiles::physical(&ms)
                .into_iter()
                .map(|(id, _)| id)
                .collect()
        })
        .unwrap_or_default();
    let mut list: Vec<KnownMonitor> = db
        .monitors
        .iter()
        .map(|(id, conf)| KnownMonitor {
            id: id.clone(),
            conf: conf.clone(),
            position: db.positions.get(id).copied(),
            connected: connected.contains(id),
            profiles: db.profiles.values().filter(|p| p.contains_key(id)).count(),
        })
        .collect();
    list.sort_by_key(|k| (!k.connected, k.id.clone()));
    Ok(list)
}

/// Olvida un monitor: la próxima vez que se conecte se tratará como nuevo.
#[tauri::command]
async fn forget_monitor(id: String) -> Result<(), String> {
    let mut db = profiles::Db::load()?.unwrap_or_default();
    db.forget(&id);
    db.save()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SystemInfo {
    flavor: Flavor,
    hyprland_version: String,
    include: config::IncludeStatus,
    lid_available: bool,
    /// `systemd` o `none`.
    service_manager: &'static str,
    /// La unidad la aporta un paquete o NixOS, no Display00.
    service_managed: bool,
    /// Comando de bloqueo sugerido por defecto en este sistema.
    lock_command: String,
    hyprland_running: bool,
    /// No existe todavía `~/.config/display00/settings.json`.
    first_run: bool,
    daemon_running: bool,
    /// Por qué no se pudo arrancar el daemon al abrir la app (si sigue parado).
    daemon_error: Option<String>,
    /// Sin systemd: el fichero de monitores arranca de verdad el daemon con Hyprland.
    hyprland_autostart: bool,
    /// `settings.json` existe pero no se puede leer: se usan los valores por defecto.
    settings_error: Option<String>,
}

/// Error de `service::ensure_running` al abrir la app, para mostrarlo en Ajustes.
static DAEMON_ERROR: Mutex<Option<String>> = Mutex::new(None);

/// Información del entorno para que la interfaz adapte avisos y opciones.
#[tauri::command]
async fn system_info() -> SystemInfo {
    let hypr = hyprland().ok();
    let include = config::include_status();
    let lock_command =
        if service::which("loginctl").is_none() && service::which("hyprlock").is_some() {
            "hyprlock"
        } else {
            "loginctl lock-session"
        };
    let daemon_running = service::is_running();
    SystemInfo {
        daemon_running,
        daemon_error: if daemon_running {
            None
        } else {
            DAEMON_ERROR
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        },
        hyprland_running: hypr.is_some(),
        first_run: !Settings::exists() && matches!(profiles::Db::load(), Ok(None)),
        flavor: hypr.as_ref().map_or(include.flavor, Hyprland::flavor),
        hyprland_version: hypr
            .and_then(|h| h.version())
            .unwrap_or_else(|| "desconocida".into()),
        include,
        lid_available: lid::available(),
        service_manager: service::service_manager(),
        service_managed: service::is_managed(),
        lock_command: lock_command.into(),
        hyprland_autostart: config::autostart_programmed(),
        settings_error: display00_core::settings::problem(),
    }
}

/// Añade a la configuración de Hyprland la línea que carga los monitores guardados.
#[tauri::command]
async fn add_include() -> Result<(), String> {
    config::add_include()
}

/// Conflictos con la configuración de monitores previa del usuario.
#[tauri::command]
async fn scan_conflicts() -> Result<Vec<takeover::Conflict>, String> {
    takeover::scan()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TakeoverReport {
    disabled: usize,
    files: Vec<String>,
    backups: Vec<String>,
    include_added: bool,
    monitors_file: String,
    /// Si la autoconfiguración quedó activada.
    auto_configure: bool,
    /// Lo que no se pudo completar con el control ya tomado.
    warning: Option<String>,
}

/// Recarga Hyprland para que lea la configuración ya escrita. El fichero de monitores Lua
/// lleva una guarda que mantiene apagada la pantalla interna al recargar con la tapa
/// cerrada, así que en modo Lua se recarga siempre. En modo clásico no hay guarda: con
/// `skip_if_lid_closed` y la tapa cerrada se omite (el daemon aplica la disposición y los
/// cambios se leen en la próxima recarga).
fn reload_config(hypr: &Hyprland, skip_if_lid_closed: bool) -> Result<(), String> {
    if skip_if_lid_closed
        && hypr.flavor() == Flavor::Classic
        && lid::state() == Some(lid::Lid::Closed)
    {
        return Ok(());
    }
    hypr.reload()
        .map_err(|e| format!("No se pudo recargar Hyprland: {e}"))
}

/// Toma el control de los monitores: guarda lo actual, añade el include, desactiva la
/// configuración previa (comentada, con copia) y activa la autoconfiguración.
#[tauri::command]
async fn takeover() -> Result<TakeoverReport, String> {
    let hypr = hyprland()?;
    let monitors = physical_monitors_of(&hypr)?;
    // Se valida todo antes de escribir nada: si el desactivado no es posible, no se toca nada.
    let conflicts = takeover::scan()?;
    takeover::validate_disable(&conflicts)?;
    daemon_bin()?; // sin daemon no hay autoconfiguración: no tocar la configuración

    let mut db = match profiles::Db::load()? {
        Some(db) => db,
        None => profiles::Db::seed(&monitors),
    };
    db.remember(&monitors);
    db.save()?;
    let monitors_file = config::save(&monitors)?;
    let include_added = !config::include_status().included;
    let main = config::include_status().main;
    // Copia para deshacer el include (None: el fichero no existía). Si no se puede leer, no
    // se toca nada: no habría forma de deshacerlo.
    let snapshot = if include_added {
        match std::fs::read(&main) {
            Ok(b) => Some(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(format!("No se pudo leer {}: {e}", main.display())),
        }
    } else {
        None
    };
    if include_added {
        config::add_include()?;
    }
    let backups = match takeover::disable(&conflicts) {
        Ok(b) => b,
        Err(e) if include_added => {
            // Deshace el include para que el estado quede como estaba.
            return Err(match undo_include(&main, snapshot.as_deref()) {
                Ok(()) => e,
                Err(u) => format!(
                    "{e}. Tampoco se pudo quitar el include de {}: {u}",
                    main.display()
                ),
            });
        }
        Err(e) => return Err(e),
    };
    let mut files: Vec<String> = conflicts
        .iter()
        .map(|c| c.file.display().to_string())
        .collect();
    files.dedup();
    // Los ficheros ya están escritos: un fallo de recarga no es fatal (el daemon aplica).
    if let Err(e) = reload_config(&hypr, true) {
        eprintln!("Display00: {e}");
    }
    // La configuración ya es de Display00: un fallo al activar el servicio no la deshace.
    // Se avisa (en vez de un error que haría creer que no se tocó nada) y la interfaz
    // muestra el estado real del ajuste.
    let mut settings = Settings::load();
    settings.auto_configure = true;
    let stored = store_settings(&settings);
    let auto_configure = Settings::load().auto_configure;
    let warning = stored.err().map(|e| takeover_warning(&e, auto_configure));
    Ok(TakeoverReport {
        auto_configure,
        warning,
        disabled: conflicts
            .iter()
            .map(|c| c.end_line - c.start_line + 1)
            .sum(),
        files,
        backups: backups.iter().map(|b| b.display().to_string()).collect(),
        include_added,
        monitors_file: monitors_file.display().to_string(),
    })
}

/// Devuelve el fichero principal de Hyprland a `snapshot` (su contenido antes de añadir el
/// include; `None` si no existía). Atómico y a través del enlace: un fallo no lo deja vacío.
fn undo_include(main: &std::path::Path, snapshot: Option<&[u8]>) -> Result<(), String> {
    match snapshot {
        Some(orig) => config::write_atomic(main, &String::from_utf8_lossy(orig)),
        None => std::fs::remove_file(main),
    }
    .map_err(|e| e.to_string())
}

/// Devuelve el control a la configuración previa y desactiva la autoconfiguración.
#[tauri::command]
async fn restore_previous_config() -> Result<usize, String> {
    let n = takeover::restore()?;
    let mut settings = Settings::load();
    settings.auto_configure = false;
    store_settings(&settings)?;
    // Siempre se recarga: el usuario pide volver a su configuración y debe aplicarse (si
    // procede, el daemon vuelve a apagar la pantalla interna con la tapa cerrada).
    if let Ok(h) = hyprland() {
        reload_config(&h, false)
            .map_err(|e| format!("Configuración restaurada, pero no se aplicó: {e}"))?;
    }
    Ok(n)
}

/// Disposición deseada para los monitores conectados, sin aplicarla.
#[tauri::command]
async fn auto_plan() -> Result<Vec<Monitor>, String> {
    let monitors = physical_monitors()?;
    let mut db = match profiles::Db::load()? {
        Some(db) => db,
        None => profiles::Db::seed(&monitors),
    };
    Ok(profiles::plan(&mut db, &monitors, None).desired)
}

/// Marca la primera ejecución como completada (crea el fichero de ajustes).
#[tauri::command]
async fn complete_onboarding() -> Result<(), String> {
    Settings::load().save()
}

const REPO_URL: &str = "https://github.com/mmgonzalez66/Display00";

/// Abre el repositorio en el navegador: la webview no abre enlaces `target="_blank"`.
/// Solo esta URL fija (la interfaz no puede pedir abrir otra cosa).
#[tauri::command]
async fn open_repo() -> Result<(), String> {
    let mut child = std::process::Command::new("xdg-open")
        .arg(REPO_URL)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("No se pudo abrir el navegador: {e}"))?;
    // Recogerlo al terminar (xdg-open puede esperar al navegador): sin zombis.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[tauri::command]
async fn get_settings() -> Settings {
    Settings::load()
}

/// Guarda las opciones de bloqueo (los interruptores de funciones tienen sus propios
/// comandos, para no pisarlos con un estado antiguo de la interfaz).
#[tauri::command]
async fn save_settings(settings: Settings) -> Result<Settings, String> {
    let mut current = Settings::load();
    current.lock_on_lid_close = settings.lock_on_lid_close;
    current.lock_command = settings.lock_command;
    current.auto_update = settings.auto_update;
    current.save()?;
    Ok(current)
}

// ---------------------------------------------------------------------------
// Aplicar con confirmación (como Windows): si no se confirma en REVERT_SECS, el
// backend restaura la configuración anterior aunque la ventana no se vea.
// ---------------------------------------------------------------------------

const REVERT_SECS: u64 = 15;
/// Margen del temporizador real sobre la cuenta atrás que se muestra (que empieza algo
/// después): pulsar «Mantener» viendo «1 s» nunca debe llegar tarde.
const REVERT_GRACE: Duration = Duration::from_millis(1000);

#[derive(Default)]
struct Pending {
    id: u64,
    previous: Option<Vec<Monitor>>,
    applied: Option<Vec<Monitor>>,
}

type PendingState = Mutex<Pending>;

/// Bloqueo tolerante a envenenamiento: un pánico previo no debe inutilizar los comandos.
fn lock(state: &PendingState) -> std::sync::MutexGuard<'_, Pending> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

/// Deshace el cambio pendiente (si lo hay) con el bloqueo ya tomado. La marca de pendiente
/// se limpia DESPUÉS de revertir, para que el daemon no aprenda el estado intermedio. Si la
/// reversión falla (tras un reintento) la marca se deja: al caducar, el daemon restaura lo
/// recordado en vez de dar por bueno un estado sin confirmar.
fn revert_locked(p: &mut Pending) -> Option<Result<(), String>> {
    p.id += 1;
    p.applied = None;
    let prev = p.previous.take()?;
    let r = retry_once(
        || hyprland().and_then(|h| config::apply(&h, &prev)),
        RETRY_PAUSE,
    );
    if r.is_ok() {
        clear_pending();
    }
    Some(r)
}

/// Aviso cuando el takeover terminó pero no se pudo activar la autoconfiguración, según
/// si el ajuste llegó a guardarse (`auto_on`) o no.
fn takeover_warning(e: &str, auto_on: bool) -> String {
    if auto_on {
        format!(
            "La autoconfiguración está activada, pero no se pudo arrancar el servicio que la \
             aplica: {e}. Vuelve a activarla para reintentarlo."
        )
    } else {
        format!(
            "No se pudo activar la autoconfiguración: {e}. Vuelve a activarla para \
             reintentarlo, o restaura la configuración anterior desde Ajustes."
        )
    }
}

/// Quita la marca de cambio pendiente. Si no se puede, el daemon la da por abandonada al
/// caducar y restaura lo recordado: se registra para poder explicarlo.
fn clear_pending() {
    if let Err(e) = profiles::mark_pending(false) {
        eprintln!("Display00: no se pudo quitar la marca de prueba: {e}");
    }
}

/// Pausa antes del segundo intento de volver a una disposición (un fallo de `hyprctl`
/// suele ser pasajero: Hyprland ocupado o recargando).
const RETRY_PAUSE: Duration = Duration::from_millis(500);

/// `f`, y si falla, otra vez tras `pause`.
fn retry_once(f: impl Fn() -> Result<(), String>, pause: Duration) -> Result<(), String> {
    f().or_else(|_| {
        std::thread::sleep(pause);
        f()
    })
}

/// Tras un `apply` fallido y el intento de volver a la disposición anterior (`back`):
/// el error a mostrar y si se puede quitar la marca de pendiente. Como en
/// [`revert_locked`], si volver atrás también falla la marca se deja (al caducar, el daemon
/// restaura lo recordado en vez de aprender la disposición a medias). Si había otro cambio
/// en prueba, la marca es suya.
fn failed_apply_outcome(
    err: String,
    back: Result<(), String>,
    had_pending: bool,
) -> (String, bool) {
    match back {
        Ok(()) => (err, !had_pending),
        Err(b) => (
            format!("{err}. Tampoco se pudo volver a la disposición anterior: {b}"),
            false,
        ),
    }
}

/// Comprueba que la disposición es segura de aplicar: al menos una pantalla activa y
/// ningún duplicado inválido (a sí misma, a una desactivada o desconocida, o en cadena o
/// círculo). Es la última barrera: la interfaz ya lo evita, pero esto nunca debe dejar
/// Hyprland sin imagen.
fn validate_layout(monitors: &[Monitor]) -> Result<(), String> {
    if monitors.is_empty() {
        return Err("No hay pantallas que aplicar".into());
    }
    if monitors.iter().all(|m| m.disabled) {
        return Err("No se pueden desactivar todas las pantallas".into());
    }
    for m in monitors.iter().filter(|m| !m.disabled) {
        if m.width == 0 || m.height == 0 || !m.scale.is_finite() || m.scale <= 0.0 {
            return Err(format!("Modo o escala no válidos en {}", m.name));
        }
        let Some(src) = &m.mirror else { continue };
        let source = monitors.iter().find(|o| &o.name == src);
        match source {
            _ if *src == m.name => {
                return Err(format!("{} no puede duplicarse a sí misma", m.name));
            }
            None => {
                return Err(format!(
                    "{} duplica una pantalla desconocida ({src})",
                    m.name
                ));
            }
            Some(o) if o.disabled => {
                return Err(format!("{} duplica {src}, que está desactivada", m.name));
            }
            Some(o) if o.mirror.is_some() => {
                return Err(format!(
                    "{} duplica {src}, que a su vez duplica otra pantalla",
                    m.name
                ));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ApplyStarted {
    revert_in: u64,
}

#[tauri::command]
async fn apply_monitors(
    app: AppHandle,
    state: State<'_, PendingState>,
    mut monitors: Vec<Monitor>,
) -> Result<ApplyStarted, String> {
    validate_layout(&monitors)?;
    let hypr = hyprland()?;
    // Sin salidas virtuales (no son reales y no hay que reescribirlas al revertir).
    let live = physical_monitors_of(&hypr)?;
    // Aplicado por el usuario, con reversión si no lo confirma: se puede generar el modeline
    // HDMI (ver `modes`). Los caminos automáticos (daemon) no lo crean.
    for m in &mut monitors {
        m.modeline_ok = true;
    }
    // Si ya había un cambio pendiente, se conserva su "anterior" original.
    let previous = lock(&state).previous.clone().unwrap_or(live);
    // La marca va antes de tocar nada: el daemon no debe aprender el estado intermedio. Sin
    // ella la prueba no es segura (el daemon podría deshacer o aprender el cambio).
    profiles::mark_pending(true)
        .map_err(|e| format!("No se pudo preparar la prueba de {REVERT_SECS} s: {e}"))?;
    if let Err(e) = config::apply(&hypr, &monitors) {
        // Un fallo a medias deja la disposición mezclada: se intenta volver a la anterior.
        let back = retry_once(|| config::apply(&hypr, &previous), RETRY_PAUSE);
        let (err, clear) = failed_apply_outcome(e, back, lock(&state).previous.is_some());
        if clear {
            clear_pending();
        }
        return Err(err);
    }

    // Renueva la marca: la prueba de REVERT_SECS empieza ahora, no cuando empezó a aplicarse.
    // Si falla, sigue la de antes (su plazo cubre de sobra la prueba).
    if let Err(e) = profiles::mark_pending(true) {
        eprintln!("Display00: no se pudo renovar la marca de prueba: {e}");
    }
    let id = {
        let mut p = lock(&state);
        p.id += 1;
        p.previous = Some(previous);
        p.applied = Some(monitors);
        p.id
    };

    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(REVERT_SECS) + REVERT_GRACE);
        let state = app.state::<PendingState>();
        let mut p = lock(&state);
        if p.id != id {
            return; // confirmado, revertido o sustituido por otro cambio
        }
        if let Some(r) = revert_locked(&mut p) {
            let _ = app.emit("apply-reverted", r.err());
        }
    });

    Ok(ApplyStarted {
        revert_in: REVERT_SECS,
    })
}

/// Confirma el cambio pendiente y lo guarda en disco. Devuelve la ruta del fichero.
#[tauri::command]
async fn confirm_apply(state: State<'_, PendingState>) -> Result<String, String> {
    let applied = {
        let mut p = lock(&state);
        p.id += 1;
        p.previous = None;
        p.applied.take()
    };
    let result = match applied {
        None => Err("No hay cambios pendientes de confirmar".to_string()),
        Some(monitors) => {
            // Recordar esta configuración para este conjunto de monitores.
            let db = profiles::Db::load().map(Option::unwrap_or_default);
            db.and_then(|mut db| {
                db.remember(&monitors);
                db.save()
            })
            .and_then(|_| config::save(&monitors))
            .map(|p| p.display().to_string())
        }
    };
    clear_pending();
    result
}

/// Deshace el cambio pendiente ahora mismo.
#[tauri::command]
async fn revert_apply(state: State<'_, PendingState>) -> Result<(), String> {
    match revert_locked(&mut lock(&state)) {
        Some(r) => r,
        None => {
            clear_pending(); // nada pendiente: limpiar una marca huérfana
            Ok(())
        }
    }
}

/// Estado de las actualizaciones según lo último consultado (solo consulta la red si
/// nunca se ha comprobado).
#[tauri::command]
async fn update_status() -> Result<UpdateStatus, String> {
    blocking(|| match update::cached() {
        Some(s) => Ok(s),
        None => update::check(),
    })
    .await
}

/// Ejecuta trabajo bloqueante (red, pkexec...) fuera de los hilos del ejecutor asíncrono.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| format!("Error interno: {e}"))?
}

/// Fuerza una consulta a GitHub.
#[tauri::command]
async fn check_updates() -> Result<UpdateStatus, String> {
    blocking(update::check_now).await
}

/// Instala la actualización (Deb/Rpm piden permisos con pkexec). `false` = ya estaba al día.
#[tauri::command]
async fn install_update() -> Result<bool, String> {
    blocking(|| {
        let status = update::check_now()?;
        if let Some(e) = status.error.clone() {
            return Err(e);
        }
        if !status.available {
            return Ok(false);
        }
        match update::install(&status, true) {
            Ok(()) => Ok(true),
            Err(e) if e == update::UP_TO_DATE => Ok(false),
            Err(e) => Err(e),
        }
    })
    .await
}

/// Cierra la app y arranca la versión recién instalada.
#[tauri::command]
fn relaunch_app(app: AppHandle) -> Result<(), String> {
    relaunch::relaunch(&app)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Una segunda ejecución solo enfoca la ventana de la primera.
    if notify_running_instance() {
        return;
    }
    let instance = bind_instance();
    let app = tauri::Builder::default()
        .manage(PendingState::default())
        .setup(move |app| {
            serve_focus(instance, app.handle().clone());
            watch::spawn(app.handle().clone());
            relaunch::watch(app.handle().clone());
            // El daemon siempre debe estar activo (AppImage, primera ejecución...).
            std::thread::spawn(|| {
                if let Err(e) = service::ensure_running() {
                    eprintln!("Display00: no se pudo asegurar el daemon: {e}");
                    *DAEMON_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_monitors,
            preview_config,
            lid_status,
            set_lid_mode,
            get_settings,
            save_settings,
            apply_monitors,
            confirm_apply,
            revert_apply,
            set_auto_configure,
            known_monitors,
            forget_monitor,
            system_info,
            add_include,
            scan_conflicts,
            takeover,
            restore_previous_config,
            auto_plan,
            complete_onboarding,
            update_status,
            check_updates,
            install_update,
            relaunch_app,
            open_repo
        ])
        .build(tauri::generate_context!())
        .expect("error al iniciar Display00");
    app.run(|app, event| {
        // Si se cierra la ventana (o el proceso termina) con un cambio sin confirmar,
        // se deshace: no habría nadie para revertirlo.
        if matches!(event, RunEvent::ExitRequested { .. } | RunEvent::Exit) {
            let state = app.state::<PendingState>();
            revert_locked(&mut lock(&state));
        }
        if matches!(event, RunEvent::Exit) {
            let _ = std::fs::remove_file(instance_socket());
        }
    });
}

fn instance_socket() -> std::path::PathBuf {
    display00_core::service::runtime_dir().join("display00-gui.sock")
}

/// ¿Hay ya otra instancia? Si la hay, se le avisa para que enfoque su ventana.
fn notify_running_instance() -> bool {
    use std::io::Write;
    UnixStream::connect(instance_socket()).is_ok_and(|mut s| s.write_all(b"focus").is_ok())
}

fn bind_instance() -> Option<UnixListener> {
    let path = instance_socket();
    let _ = std::fs::remove_file(&path); // resto de una ejecución que terminó mal
    // Si no se puede crear el socket, se arranca igualmente (mejor dos ventanas que ninguna).
    UnixListener::bind(&path).ok()
}

fn serve_focus(listener: Option<UnixListener>, app: AppHandle) {
    let Some(listener) = listener else { return };
    std::thread::spawn(move || {
        for _ in listener.incoming().flatten() {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regresión: si aplicar fallaba y volver atrás también, el segundo error se descartaba
    /// y se quitaba la marca de pendiente, así que el daemon aprendía la disposición a
    /// medias. Como en `revert_locked`, la marca se deja y el error lo cuenta.
    #[test]
    fn si_tampoco_se_puede_volver_atras_la_marca_se_queda() {
        let (err, clear) = failed_apply_outcome("falla A".into(), Err("falla B".into()), false);
        assert!(!clear, "la marca debe quedarse");
        assert!(err.contains("falla A") && err.contains("falla B"), "{err}");
    }

    /// Regresión: `apply_monitors` permite el modeline HDMI (`modeline_ok`) y la vista
    /// previa no: con un modo de televisión mostraba una regla distinta de la aplicada.
    #[test]
    fn la_vista_previa_muestra_el_modo_que_se_aplicara() {
        let hdmi: Monitor = serde_json::from_value(serde_json::json!({
            "name": "HDMI-A-1", "description": "AOC 25G3ZM X", "width": 1920,
            "height": 1080, "refreshRate": 60.0, "scale": 1.0,
            "availableModes": ["1920x1080@60.00Hz", "1920x1080@59.94Hz"]
        }))
        .unwrap();
        let p = preview_config(vec![hdmi]);
        assert!(p.conf.contains("modeline 138.50"), "{}", p.conf);
        assert!(p.lua.contains("modeline 138.50"), "{}", p.lua);
    }

    /// Regresión: si el ajuste quedó guardado pero el servicio no arrancó, el aviso decía
    /// «No se pudo activar la autoconfiguración» con el interruptor en «Activada».
    #[test]
    fn el_aviso_del_takeover_cuadra_con_el_ajuste() {
        let on = takeover_warning("sin systemctl", true);
        assert!(
            on.starts_with("La autoconfiguración está activada, pero"),
            "{on}"
        );
        assert!(on.contains("sin systemctl"), "{on}");
        let off = takeover_warning("disco lleno", false);
        assert!(
            off.starts_with("No se pudo activar la autoconfiguración: disco lleno"),
            "{off}"
        );
    }

    #[test]
    fn deshacer_el_include_devuelve_el_fichero_principal() {
        let dir = std::env::temp_dir().join(format!("d00-undo-include-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let main = dir.join("hyprland.conf");
        std::fs::write(&main, "source = monitors.conf\nmonitor=,preferred,auto,1\n").unwrap();
        undo_include(&main, Some(b"monitor=,preferred,auto,1\n")).unwrap();
        assert_eq!(
            std::fs::read_to_string(&main).unwrap(),
            "monitor=,preferred,auto,1\n"
        );
        // No existía: se quita.
        undo_include(&main, None).unwrap();
        let gone = !main.exists();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(gone);
    }

    /// Volver atrás tras un `apply` fallido se reintenta una vez, como la reversión normal.
    #[test]
    fn volver_atras_se_reintenta_una_vez() {
        let calls = std::cell::Cell::new(0);
        let flaky = || {
            calls.set(calls.get() + 1);
            if calls.get() == 1 {
                Err("ocupado".to_string())
            } else {
                Ok(())
            }
        };
        assert_eq!(retry_once(flaky, Duration::ZERO), Ok(()));
        assert_eq!(calls.get(), 2);
        calls.set(0);
        let broken = || {
            calls.set(calls.get() + 1);
            Err::<(), _>("roto".to_string())
        };
        assert_eq!(retry_once(broken, Duration::ZERO), Err("roto".to_string()));
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn si_se_vuelve_atras_la_marca_se_quita_salvo_cambio_pendiente() {
        assert_eq!(
            failed_apply_outcome("falla A".into(), Ok(()), false),
            ("falla A".to_string(), true)
        );
        // Otro cambio sigue en prueba: su marca no es nuestra.
        assert_eq!(
            failed_apply_outcome("falla A".into(), Ok(()), true),
            ("falla A".to_string(), false)
        );
    }
}
