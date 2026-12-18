#[cfg(test)]
mod contract;
pub mod relaunch;
mod trial;
mod watch;

use display00_core::ipc::{Flavor, Hyprland};
use display00_core::settings::Settings;
use display00_core::update::{self, UpdateStatus};
use display00_core::{Monitor, config, lid, profiles, service, takeover};
use serde::Serialize;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};
use trial::{PendingState, REVERT_SECS};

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
    lid: Option<lid::Lid>,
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
        lid: lid::state(),
        enabled: Settings::load().lid_mode,
        active: service::is_running(),
        conflict,
    })
}

/// Guarda los ajustes y se asegura de que el daemon está instalado y en marcha (siempre
/// lo está: lee los ajustes en vivo, así que no hace falta reiniciarlo ni pararlo).
fn store_settings(settings: &Settings) -> Result<(), String> {
    // Se comprueba antes de guardar: si no, el ajuste quedaría cambiado en disco mientras
    // la interfaz muestra el error y el valor anterior.
    daemon_available()?;
    settings.save()?;
    service::sync(None)?;
    // El servicio ya arranca: un error del arranque al abrir la app quedó viejo.
    *DAEMON_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = None;
    Ok(())
}

/// ¿Se puede arrancar el daemon? Hace falta su binario, salvo que la unidad la aporte un
/// paquete (entonces basta con ella).
fn daemon_available() -> Result<(), String> {
    match service::find_daemon() {
        Ok(_) => Ok(()),
        Err(_) if service::is_managed() => Ok(()),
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
    id: profiles::MonitorId,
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
    let connected: Vec<profiles::MonitorId> = hyprland()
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
    service_mode: service::Mode,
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
        service_mode: service::mode(),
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
    daemon_available()?; // sin daemon no hay autoconfiguración: no tocar la configuración

    let mut db = match profiles::Db::load()? {
        Some(db) => db,
        None => profiles::Db::seed(&monitors),
    };
    db.remember(&monitors);
    db.save()?;
    let status = config::include_status();
    let written = write_takeover(
        &status.main,
        status.included,
        || config::save(&monitors),
        config::add_include,
        || takeover::disable(&conflicts),
    )?;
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
        backups: written
            .backups
            .iter()
            .map(|b| b.display().to_string())
            .collect(),
        include_added: written.include_added,
        monitors_file: written.monitors_file.display().to_string(),
    })
}

/// Lo que escribió [`write_takeover`].
struct TakeoverFiles {
    monitors_file: PathBuf,
    include_added: bool,
    backups: Vec<PathBuf>,
}

/// Escribe la toma de control, en este orden: el fichero de monitores (`save_monitors`),
/// el include en la configuración principal `main` si aún no lo tiene (`add_include`) y el
/// desactivado de la configuración previa (`disable`, que devuelve las copias).
///
/// Si el desactivado falla, el include añadido se quita y `main` vuelve a su contenido
/// exacto: Hyprland sigue cargando la configuración previa. El fichero de monitores ya
/// escrito se queda: sin el include no se carga, y la próxima toma de control lo reescribe.
/// Si `main` existe pero no se puede leer, no se añade el include: no se podría deshacer.
fn write_takeover(
    main: &Path,
    included: bool,
    save_monitors: impl FnOnce() -> Result<PathBuf, String>,
    add_include: impl FnOnce() -> Result<(), String>,
    disable: impl FnOnce() -> Result<Vec<PathBuf>, String>,
) -> Result<TakeoverFiles, String> {
    let monitors_file = save_monitors()?;
    let include_added = !included;
    // Copia para deshacer el include (None: el fichero no existía).
    let snapshot = if include_added {
        match std::fs::read(main) {
            Ok(b) => Some(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(format!("No se pudo leer {}: {e}", main.display())),
        }
    } else {
        None
    };
    if include_added {
        add_include()?;
    }
    let backups = match disable() {
        Ok(b) => b,
        Err(e) if include_added => {
            // Deshace el include para que el estado quede como estaba.
            return Err(match undo_include(main, snapshot.as_deref()) {
                Ok(()) => e,
                Err(u) => format!(
                    "{e}. Tampoco se pudo quitar el include de {}: {u}",
                    main.display()
                ),
            });
        }
        Err(e) => return Err(e),
    };
    Ok(TakeoverFiles {
        monitors_file,
        include_added,
        backups,
    })
}

/// Devuelve el fichero principal de Hyprland a `snapshot` (su contenido antes de añadir el
/// include; `None` si no existía). Atómico y a través del enlace: un fallo no lo deja vacío.
fn undo_include(main: &Path, snapshot: Option<&[u8]>) -> Result<(), String> {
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
// Aplicar con confirmación (ver `trial`): si no se confirma en REVERT_SECS, el backend
// restaura la configuración anterior aunque la ventana no se vea.
// ---------------------------------------------------------------------------

/// Margen del temporizador real sobre la cuenta atrás que se muestra (que empieza algo
/// después): pulsar «Mantener» viendo «1 s» nunca debe llegar tarde.
const REVERT_GRACE: Duration = Duration::from_millis(1000);

/// Aplica en la instancia de Hyprland que haya ahora: al revertir pudo reiniciarse
/// durante la prueba.
fn apply_live(monitors: &[Monitor]) -> Result<(), String> {
    hyprland().and_then(|h| config::apply(&h, monitors))
}

/// Efectos reales de la prueba: Hyprland y la marca que respeta el daemon.
fn live_effects() -> trial::Effects<'static> {
    trial::Effects {
        apply: &apply_live,
        mark: &profiles::mark_pending,
        pause: trial::RETRY_PAUSE,
    }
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
        if m.width == 0 || m.height == 0 {
            return Err(format!("Modo no válido en {}", m.name));
        }
        m.check_numeric()?;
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
    let apply = |ms: &[Monitor]| config::apply(&hypr, ms);
    let fx = trial::Effects {
        apply: &apply,
        ..live_effects()
    };
    let id = trial::begin(&state, live, monitors, &fx)?;

    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(REVERT_SECS) + REVERT_GRACE);
        let state = app.state::<PendingState>();
        // Nada si se confirmó, revirtió o sustituyó por otro cambio.
        if let Some(r) = trial::expire(&state, id, &live_effects()) {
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
    let save = |monitors: Vec<Monitor>| {
        // Recordar esta configuración para este conjunto de monitores.
        let db = profiles::Db::load().map(Option::unwrap_or_default);
        db.and_then(|mut db| {
            db.remember(&monitors);
            db.save()
        })
        .and_then(|_| config::save(&monitors))
        .map(|p| p.display().to_string())
    };
    trial::confirm(&state, save, &live_effects())
}

/// Deshace el cambio pendiente ahora mismo.
#[tauri::command]
async fn revert_apply(state: State<'_, PendingState>) -> Result<(), String> {
    trial::revert(&state, &live_effects())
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
            trial::revert_locked(&mut trial::lock(&state), &live_effects());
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

    /// Texto entre `start` y el primer `end` posterior.
    fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
        let from = text.find(start).expect(start) + start.len();
        &text[from..from + text[from..].find(end).expect(end)]
    }

    /// Nombres entre comillas o identificadores separados por comas.
    fn names(list: &str) -> Vec<String> {
        let mut v: Vec<String> = list
            .split(',')
            .map(|n| n.trim().trim_matches('"').to_string())
            .filter(|n| !n.is_empty())
            .collect();
        v.sort();
        v
    }

    /// Un comando registrado pero sin permiso en la capacidad de la ventana fallaría solo al
    /// usarlo («not allowed»): los comandos de `generate_handler!`, los declarados en
    /// build.rs y los permitidos a la ventana deben ser los mismos, y cada `invoke` de
    /// api.ts debe usar uno de ellos.
    #[test]
    fn los_comandos_registrados_estan_permitidos() {
        let src = include_str!("lib.rs");
        let registered = names(between(src, "generate_handler![", "]"));
        let declared = names(between(
            include_str!("../build.rs"),
            "const COMMANDS: &[&str] = &[",
            "];",
        ));
        assert_eq!(registered.len(), 24, "{registered:?}");
        assert_eq!(registered, declared, "build.rs");

        let cap: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        let mut allowed: Vec<String> = cap["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|p| p.as_str()?.strip_prefix("allow-"))
            .map(|p| p.replace('-', "_"))
            .collect();
        allowed.sort();
        assert_eq!(allowed, registered, "capabilities/default.json");

        let api = include_str!("../../src/lib/api.ts");
        let invoked: Vec<&str> = api
            .split("invoke")
            .skip(1)
            .filter_map(|rest| rest.split_once("(\"")?.1.split_once('"'))
            .map(|(name, _)| name)
            .collect();
        assert!(invoked.len() >= 20, "{invoked:?}");
        for name in invoked {
            assert!(registered.iter().any(|r| r == name), "api.ts invoca {name}");
        }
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

    fn mon(name: &str, extra: serde_json::Value) -> Monitor {
        let mut v = serde_json::json!({
            "name": name, "width": 1920, "height": 1080, "refreshRate": 60.0, "scale": 1.0
        });
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        serde_json::from_value(v).unwrap()
    }

    /// `validate_layout` es la última barrera antes de `hyprctl`: ninguna disposición que
    /// deje Hyprland sin imagen o con una regla imposible debe pasar.
    #[test]
    fn validar_la_disposicion() {
        use serde_json::json as j;
        let ok = |ms: &[Monitor]| validate_layout(ms);
        let err = |ms: &[Monitor], want: &str| {
            let e = validate_layout(ms).unwrap_err();
            assert!(e.contains(want), "{e} (se esperaba «{want}»)");
        };
        let a = mon("eDP-1", j!({}));
        let b = mon("DP-1", j!({"x": 1920}));
        assert_eq!(ok(&[a.clone(), b.clone()]), Ok(()));
        // Espejo válido: de una activa que no duplica a nadie.
        assert_eq!(
            ok(&[a.clone(), mon("DP-1", j!({"mirror": "eDP-1"}))]),
            Ok(())
        );
        // Una desactivada no lleva modo ni escala.
        let off = mon("DP-1", j!({"disabled": true, "width": 0, "scale": 0.0}));
        assert_eq!(ok(&[a.clone(), off.clone()]), Ok(()));

        err(&[], "No hay pantallas");
        let mut a_off = a.clone();
        a_off.disabled = true;
        err(&[a_off.clone(), off], "todas las pantallas");
        err(&[mon("eDP-1", j!({"mirror": "eDP-1"}))], "a sí misma");
        err(
            &[a.clone(), mon("DP-1", j!({"mirror": "HDMI-A-9"}))],
            "desconocida",
        );
        err(
            &[a_off, b.clone(), mon("DP-2", j!({"mirror": "eDP-1"}))],
            "desactivada",
        );
        // En cadena (C → B → A) y en círculo (A ↔ B).
        let chain = [
            a.clone(),
            mon("DP-1", j!({"mirror": "eDP-1"})),
            mon("DP-2", j!({"mirror": "DP-1"})),
        ];
        err(&chain, "a su vez duplica");
        let circle = [
            mon("eDP-1", j!({"mirror": "DP-1"})),
            mon("DP-1", j!({"mirror": "eDP-1"})),
        ];
        err(&circle, "a su vez duplica");
        err(&[mon("DP-1", j!({"width": 0}))], "Modo no válido en DP-1");
        for scale in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let mut m = b.clone();
            m.scale = scale;
            err(&[a.clone(), m], "Escala no válida en DP-1");
        }
        err(
            &[mon("DP-1", j!({"transform": 8}))],
            "Rotación no válida en DP-1",
        );
        for hz in [f64::NAN, f64::INFINITY] {
            let mut m = b.clone();
            m.refresh_rate = hz;
            err(&[m], "Refresco no válido en DP-1");
        }
    }

    /// La misma tabla que comprueba `layoutProblem` en `src/lib/layout.test.ts`: la interfaz
    /// y esta barrera no deben dar veredictos distintos sin que la tabla lo diga.
    #[test]
    fn validar_la_disposicion_con_la_tabla_compartida() {
        let tabla: serde_json::Value =
            serde_json::from_str(include_str!("../../src/lib/layout-cases.json")).unwrap();
        let casos = tabla["casos"].as_array().unwrap();
        assert!(casos.len() >= 10);
        for c in casos {
            let ms: Vec<Monitor> = c["pantallas"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| mon(p["name"].as_str().unwrap(), p.clone()))
                .collect();
            let res = validate_layout(&ms);
            assert_eq!(
                res.is_ok(),
                c["ok"].as_bool().unwrap(),
                "{}: {res:?}",
                c["caso"]
            );
        }
    }

    /// Carpeta temporal propia de cada test (se borra al terminar).
    struct TmpDir(PathBuf);
    impl TmpDir {
        fn new(tag: &str) -> Self {
            let d = std::env::temp_dir().join(format!("d00-tk-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Self(d)
        }
    }
    impl Drop for TmpDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const MAIN: &[u8] = b"monitor=DP-1,preferred,auto,1\r\nbind = SUPER, Q, exec, kitty";

    /// Escribe la toma de control con un include que añade una línea a `main` y un
    /// desactivado que da `disable`.
    fn takeover_in(
        dir: &Path,
        main: &Path,
        included: bool,
        disable: Result<Vec<PathBuf>, String>,
    ) -> Result<TakeoverFiles, String> {
        let monitors = dir.join("monitors.conf");
        write_takeover(
            main,
            included,
            || {
                std::fs::write(&monitors, "monitor=desc:X,1920x1080@60,0x0,1\n").unwrap();
                Ok(monitors.clone())
            },
            || {
                let mut text = std::fs::read(main).unwrap_or_default();
                text.extend_from_slice(b"\nsource = monitors.conf\n");
                std::fs::write(main, text).map_err(|e| e.to_string())
            },
            || disable,
        )
    }

    #[test]
    fn si_falla_el_desactivado_el_principal_queda_igual() {
        let t = TmpDir::new("falla");
        let main = t.0.join("hyprland.conf");
        std::fs::write(&main, MAIN).unwrap();
        let r = takeover_in(&t.0, &main, false, Err("disco lleno".into()));
        assert_eq!(r.err().as_deref(), Some("disco lleno"));
        assert_eq!(std::fs::read(&main).unwrap(), MAIN, "byte a byte");
        // El fichero de monitores se queda, pero sin include no se carga.
        assert!(t.0.join("monitors.conf").exists());
    }

    #[test]
    fn si_falla_el_desactivado_y_no_habia_principal_se_quita() {
        let t = TmpDir::new("sin-principal");
        let main = t.0.join("hyprland.conf");
        let r = takeover_in(&t.0, &main, false, Err("disco lleno".into()));
        assert!(r.is_err());
        assert!(!main.exists());
    }

    #[test]
    fn un_include_que_ya_estaba_no_se_toca() {
        let t = TmpDir::new("ya-incluido");
        let main = t.0.join("hyprland.conf");
        std::fs::write(&main, MAIN).unwrap();
        let r = takeover_in(&t.0, &main, true, Err("disco lleno".into()));
        assert!(r.is_err());
        assert_eq!(std::fs::read(&main).unwrap(), MAIN);
        let ok = takeover_in(&t.0, &main, true, Ok(vec![])).unwrap();
        assert!(!ok.include_added);
        assert_eq!(std::fs::read(&main).unwrap(), MAIN);
    }

    #[test]
    fn la_toma_de_control_deja_el_include_y_las_copias() {
        let t = TmpDir::new("ok");
        let main = t.0.join("hyprland.conf");
        std::fs::write(&main, MAIN).unwrap();
        let bak = t.0.join("hyprland.conf.bak");
        let w = takeover_in(&t.0, &main, false, Ok(vec![bak.clone()])).unwrap();
        assert!(w.include_added);
        assert_eq!(w.backups, [bak]);
        assert_eq!(w.monitors_file, t.0.join("monitors.conf"));
        let text = std::fs::read_to_string(&main).unwrap();
        assert!(text.ends_with("source = monitors.conf\n"), "{text}");
    }

    /// Sin poder leer el principal no habría cómo deshacer el include: no se añade.
    #[test]
    fn un_principal_ilegible_no_recibe_el_include() {
        let t = TmpDir::new("ilegible");
        let main = t.0.join("hyprland.conf");
        std::fs::create_dir(&main).unwrap(); // leerlo falla con EISDIR
        let added = std::cell::Cell::new(false);
        let r = write_takeover(
            &main,
            false,
            || Ok(t.0.join("monitors.conf")),
            || {
                added.set(true);
                Ok(())
            },
            || Ok(vec![]),
        );
        assert!(r.err().is_some_and(|e| e.starts_with("No se pudo leer")));
        assert!(!added.get());
    }
}
