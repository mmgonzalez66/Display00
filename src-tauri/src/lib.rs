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
fn preview_config(monitors: Vec<Monitor>) -> ConfigPreview {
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
    service::sync(settings, bin.as_deref())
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
    let db = profiles::Db::load().ok().flatten().unwrap_or_default();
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
}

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
    SystemInfo {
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
    let snapshot = std::fs::read(&main).ok();
    if include_added {
        config::add_include()?;
    }
    let backups = match takeover::disable(&conflicts) {
        Ok(b) => b,
        Err(e) => {
            // Deshace el include para que el estado quede como estaba.
            if include_added && let Some(orig) = snapshot {
                // Atómico y a través del enlace: un fallo aquí no puede dejarlo vacío.
                let _ = config::write_atomic(&main, &String::from_utf8_lossy(&orig));
            }
            return Err(e);
        }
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
    let mut settings = Settings::load();
    settings.auto_configure = true;
    store_settings(&settings)?;
    Ok(TakeoverReport {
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
    let try_once = || hyprland().and_then(|h| config::apply(&h, &prev));
    let r = try_once().or_else(|_| {
        std::thread::sleep(std::time::Duration::from_millis(500));
        try_once()
    });
    if r.is_ok() {
        profiles::mark_pending(false);
    }
    Some(r)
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
    // La marca va antes de tocar nada: el daemon no debe aprender el estado intermedio.
    profiles::mark_pending(true);
    if let Err(e) = config::apply(&hypr, &monitors) {
        // Un fallo a medias deja la disposición mezclada: se intenta volver a la anterior.
        let _ = config::apply(&hypr, &previous);
        if lock(&state).previous.is_none() {
            profiles::mark_pending(false);
        }
        return Err(e);
    }

    // Renueva la marca: la prueba de REVERT_SECS empieza ahora, no cuando empezó a aplicarse.
    profiles::mark_pending(true);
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
    profiles::mark_pending(false);
    result
}

/// Deshace el cambio pendiente ahora mismo.
#[tauri::command]
async fn revert_apply(state: State<'_, PendingState>) -> Result<(), String> {
    match revert_locked(&mut lock(&state)) {
        Some(r) => r,
        None => {
            profiles::mark_pending(false); // nada pendiente: limpiar una marca huérfana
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
