//! Instalación y control del daemon `display00d`.
//!
//! Tres casos:
//! - **Gestionado**: una unidad de systemd aportada por un paquete o por NixOS. No se
//!   escribe nada; solo `enable --now` / `disable --now`.
//! - **systemd propio**: se copia el binario y se escribe una unidad de usuario.
//! - **Sin systemd** (Void, Artix, Gentoo-OpenRC...): arranque inmediato desacoplado, con
//!   fichero de pid, y un bloque en el fichero de monitores para que Hyprland lo arranque
//!   al iniciarse (`exec-once` o `hl.on("hyprland.start")`, ver
//!   `config::autostart_block`): Hyprland no lee el autoarranque XDG. Se escribe también
//!   la entrada XDG (`~/.config/autostart`) para otros entornos.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

pub const UNIT: &str = "display00d.service";
const BIN: &str = "display00d";

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}

fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
}

/// Copia instalada del daemon (independiente de la carpeta de compilación).
pub fn installed_binary() -> PathBuf {
    home().join(".local/share/display00").join(BIN)
}

/// Marca del modo sin systemd: contiene la ruta del daemon que Hyprland debe arrancar al
/// iniciarse (bloque `exec-once` del fichero de monitores, ver `config::with_autostart`).
fn hyprland_autostart_marker() -> PathBuf {
    installed_binary().with_file_name("hyprland-autostart")
}

/// Daemon que el fichero de monitores debe arrancar con Hyprland (solo sin systemd).
pub fn hyprland_autostart() -> Option<PathBuf> {
    let p = std::fs::read_to_string(hyprland_autostart_marker()).ok()?;
    let p = PathBuf::from(p.trim_end_matches('\n'));
    (p.is_absolute() && p.is_file()).then_some(p)
}

/// Activa o retira el arranque del daemon desde el fichero de monitores.
fn set_hyprland_autostart(bin: Option<&Path>) -> Result<(), String> {
    let marker = hyprland_autostart_marker();
    let changed = match bin {
        Some(b) => write_if_changed(&marker, &b.to_string_lossy())?,
        None => match std::fs::remove_file(&marker) {
            Ok(()) => true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => return Err(format!("No se pudo quitar {}: {e}", marker.display())),
        },
    };
    // Con el modo activo se comprueba siempre (alguien pudo editar el fichero a mano).
    if changed || bin.is_some() {
        crate::config::sync_autostart()?;
    }
    Ok(())
}

/// Retira el arranque desde el fichero de monitores (cambio de modo, desinstalar). Un
/// fallo no impide lo demás: se registra.
fn clear_hyprland_autostart() {
    if let Err(e) = set_hyprland_autostart(None) {
        crate::clamshell::log(&e);
    }
}

/// Ruta del AppImage del que se copió el daemon instalado.
pub fn appimage_marker() -> PathBuf {
    installed_binary().with_file_name("appimage-path")
}

fn unit_path() -> PathBuf {
    config_home().join("systemd/user").join(UNIT)
}

fn autostart_path() -> PathBuf {
    config_home().join("autostart/display00d.desktop")
}

/// Carpeta para pid, marcas y sockets: `$XDG_RUNTIME_DIR` o, sin ella (SSH, sesiones
/// sin logind), una carpeta propia `0700` en el estado del usuario. Nunca `/tmp`: es
/// compartido y otro usuario podría plantar ahí un enlace o un socket con ese nombre.
pub fn runtime_dir() -> PathBuf {
    runtime_dir_from(
        std::env::var_os("XDG_RUNTIME_DIR").as_deref(),
        std::env::var_os("XDG_STATE_HOME").as_deref(),
        &home(),
    )
}

/// [`runtime_dir`] con las variables dadas: `xdg_runtime` si no está vacía; si no,
/// [`private_run_dir`], que se crea con `0700`.
fn runtime_dir_from(
    xdg_runtime: Option<&std::ffi::OsStr>,
    xdg_state: Option<&std::ffi::OsStr>,
    home: &Path,
) -> PathBuf {
    if let Some(d) = xdg_runtime.filter(|v| !v.is_empty()) {
        return PathBuf::from(d);
    }
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let dir = private_run_dir(xdg_state, home);
    let _ = std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir);
    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    dir
}

/// Carpeta de ejecución propia, sin `XDG_RUNTIME_DIR`: `<estado>/display00/run`, con el
/// estado en `xdg_state` o en `home/.local/state`.
fn private_run_dir(xdg_state: Option<&std::ffi::OsStr>, home: &Path) -> PathBuf {
    xdg_state
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/state"))
        .join("display00/run")
}

/// Fichero con el pid del daemon (`display00d.pid` en `runtime_dir()`).
pub fn pid_file() -> PathBuf {
    runtime_dir().join("display00d.pid")
}

/// Busca un ejecutable en `$PATH`.
pub fn which(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

/// Localiza el daemon: `$DISPLAY00D`, junto al ejecutable actual, rutas de sistema, `$PATH`.
pub fn find_daemon() -> Result<PathBuf, String> {
    let from_env = std::env::var_os("DISPLAY00D").map(PathBuf::from);
    let sibling = std::env::current_exe().ok().map(|e| e.with_file_name(BIN));
    let fixed = [
        "/usr/bin/display00d",
        "/usr/lib/display00/display00d",
        "/usr/local/bin/display00d",
    ]
    .map(PathBuf::from);
    from_env
        .into_iter()
        .chain(sibling)
        .chain(fixed)
        .chain(which(BIN))
        .find(|p| p.is_file())
        .ok_or_else(|| {
            "No se encuentra display00d. Instálalo con el paquete o compílalo con: \
             cargo build --release -p display00d"
                .into()
        })
}

// ---------------------------------------------------------------------------
// Detección del entorno
// ---------------------------------------------------------------------------

fn systemctl(args: &[&str]) -> Result<String, String> {
    let out = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .output()
        .map_err(|e| format!("No se pudo ejecutar systemctl: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() {
        Ok(stdout)
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        Err([stdout.as_str(), stderr.trim()]
            .iter()
            .filter(|t| !t.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(": "))
    }
}

/// ¿Hay un gestor de usuario de systemd utilizable? (se calcula una vez)
pub fn has_systemd() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| which("systemctl").is_some() && systemctl(&["show-environment"]).is_ok())
}

/// Unidad aportada por un paquete o por NixOS/Home Manager (no creada por nosotros).
pub fn packaged_unit() -> Option<PathBuf> {
    let dirs = [
        "/usr/lib/systemd/user",
        "/lib/systemd/user",
        "/usr/local/lib/systemd/user",
        "/etc/systemd/user",
        "/run/current-system/sw/lib/systemd/user",
        "/run/current-system/sw/share/systemd/user",
    ];
    if let Some(p) = dirs
        .iter()
        .map(|d| Path::new(d).join(UNIT))
        .find(|p| p.exists())
    {
        return Some(p);
    }
    let ours = unit_path();
    std::fs::canonicalize(&ours)
        .is_ok_and(|real| real.starts_with("/nix/store"))
        .then_some(ours)
}

/// ¿Gestiona la unidad otro (paquete / NixOS) y no nosotros?
pub fn is_managed() -> bool {
    has_systemd() && packaged_unit().is_some()
}

/// Cómo se arranca el daemon en este sistema. La interfaz lo recibe tal cual
/// (`"managed" | "systemd" | "autostart"`), sin estados imposibles como «sin systemd y
/// gestionado por un paquete».
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Unidad de systemd aportada por un paquete o por NixOS, no por Display00.
    Managed,
    /// Unidad de systemd instalada por Display00.
    Systemd,
    /// Sin systemd: arranca con Hyprland desde el archivo de monitores.
    Autostart,
}

pub fn mode() -> Mode {
    if !has_systemd() {
        Mode::Autostart
    } else if packaged_unit().is_some() {
        Mode::Managed
    } else {
        Mode::Systemd
    }
}

// ---------------------------------------------------------------------------
// Estado
// ---------------------------------------------------------------------------

fn read_pid() -> Option<u32> {
    std::fs::read_to_string(pid_file())
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// Pid del daemon si el fichero apunta a un proceso `display00d` vivo.
fn running_pid() -> Option<u32> {
    let pid = read_pid()?;
    std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .is_ok_and(|c| c.trim_end() == BIN)
        .then_some(pid)
}

/// Lo llama el daemon al arrancar, para poder pararlo sin systemd.
pub fn write_pid_file() {
    let _ = std::fs::write(pid_file(), std::process::id().to_string());
}

pub fn is_active() -> bool {
    match mode() {
        Mode::Autostart => running_pid().is_some(),
        _ => systemctl(&["is-active", UNIT]).is_ok(),
    }
}

/// Como `is_active`, pero sin lanzar procesos si el fichero de pid ya apunta a un daemon
/// vivo (el daemon lo escribe siempre al arrancar). Para consultas frecuentes de la
/// interfaz; `sync` sigue usando `is_active`, que mira la unidad de systemd.
pub fn is_running() -> bool {
    running_pid().is_some() || is_active()
}

pub fn is_enabled() -> bool {
    match mode() {
        Mode::Autostart => autostart_path().exists(),
        _ => systemctl(&["is-enabled", UNIT]).is_ok(),
    }
}

// ---------------------------------------------------------------------------
// Ficheros generados
// ---------------------------------------------------------------------------

/// Contenido de la unidad de usuario de systemd para el daemon en `exec`.
pub fn unit_file(exec: &Path) -> String {
    format!(
        "[Unit]
Description=Display00: autoconfiguración de monitores y modo tapa (Hyprland)
After=graphical-session.target
# No para los usuarios de sistema (pantalla de inicio de sesión gdm/sddm, root...).
ConditionUser=!@system
StartLimitIntervalSec=0

[Service]
Type=simple
ExecStart={}
KillMode=process
Restart=always
RestartSec=2

[Install]
WantedBy=default.target
",
        exec_arg(exec)
    )
}

/// Ruta para `ExecStart=`: systemd separa por espacios, expande `%` y `$` e interpreta
/// `\` y comillas.
fn exec_arg(exec: &Path) -> String {
    let e = exec
        .display()
        .to_string()
        .replace('%', "%%")
        .replace('$', "$$");
    if e.contains(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '\\')) {
        format!("\"{}\"", e.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        e
    }
}

/// Ruta para `Exec=` de un `.desktop`: `%` se duplica y los argumentos con caracteres
/// reservados van entre comillas (la barra inversa, 4 veces: regla de la especificación).
fn desktop_exec_arg(exec: &Path) -> String {
    let e = exec.display().to_string().replace('%', "%%");
    const RESERVED: &str = " \t\n\"'\\><~|&;$*?#()`";
    if !e.contains(|c: char| RESERVED.contains(c)) {
        return e;
    }
    let mut out = String::from("\"");
    for c in e.chars() {
        match c {
            '\\' => out.push_str("\\\\\\\\"),
            '"' | '`' | '$' => {
                out.push_str("\\\\");
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Entrada de autoarranque XDG para el daemon en `exec`.
pub fn desktop_file(exec: &Path) -> String {
    let e = desktop_exec_arg(exec);
    format!(
        "[Desktop Entry]
Type=Application
Name=Display00 (daemon)
Comment=Autoconfiguración de monitores y modo tapa (Hyprland)
Exec={e}
Terminal=false
NoDisplay=true
X-GNOME-Autostart-enabled=true
Hidden=false
"
    )
}

/// Rutas que sobreviven a la app (paquete, `install.sh` en `~/.local/bin`): se usan sin
/// copiar. Quedan fuera las compilaciones (`target/`) y los montajes de AppImage.
fn is_stable_path(p: &Path) -> bool {
    stable_in(p, &home())
}

fn stable_in(p: &Path, home: &Path) -> bool {
    use std::path::Component;
    // `target/` (compilaciones), `/tmp` y montajes de AppImage (`.mount_*`, también si
    // `$TMPDIR` o `/run/user/<uid>` los alojan).
    if p.components().any(|c| {
        matches!(c, Component::Normal(n)
            if n == "target" || n.to_string_lossy().starts_with(".mount_"))
    }) || p.starts_with("/tmp")
        || p.starts_with("/run/user")
    {
        return false;
    }
    let local_bin = (!home.as_os_str().is_empty()).then(|| home.join(".local/bin"));
    ["/usr/", "/opt/", "/nix/store/", "/run/current-system/"]
        .iter()
        .any(|d| p.starts_with(d))
        || local_bin.is_some_and(|d| p.starts_with(d))
}

/// Binario a usar: el de sistema tal cual, o una copia en `~/.local/share/display00/`
/// (AppImage, compilaciones locales). Devuelve la ruta y si cambió.
fn install_binary(source: &Path) -> Result<(PathBuf, bool), String> {
    if is_stable_path(source) {
        return Ok((source.to_path_buf(), false));
    }
    let bin = installed_binary();
    std::fs::create_dir_all(bin.parent().unwrap()).map_err(|e| e.to_string())?;
    // El daemon no hereda `$APPIMAGE`: se recuerda de qué AppImage viene para actualizarlo.
    if let Some(app) = crate::update::own_appimage() {
        let _ = write_if_changed(&appimage_marker(), &app.to_string_lossy());
    }
    let new_bytes =
        std::fs::read(source).map_err(|e| format!("No se pudo leer {}: {e}", source.display()))?;
    if std::fs::read(&bin).is_ok_and(|old| old == new_bytes) {
        return Ok((bin, false));
    }
    // Copia + rename: permite actualizar aunque el binario antiguo esté en ejecución.
    let tmp = bin.with_extension("new");
    std::fs::write(&tmp, &new_bytes)
        .map_err(|e| format!("No se pudo copiar {}: {e}", source.display()))?;
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    std::fs::rename(&tmp, &bin).map_err(|e| e.to_string())?;
    Ok((bin, true))
}

fn write_if_changed(path: &Path, text: &str) -> Result<bool, String> {
    if std::fs::read_to_string(path).is_ok_and(|t| t == text) {
        return Ok(false);
    }
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(path, text)
        .map_err(|e| format!("No se pudo escribir {}: {e}", path.display()))?;
    Ok(true)
}

// ---------------------------------------------------------------------------
// Activar / desactivar
// ---------------------------------------------------------------------------

/// ¿Es `text` una unidad de usuario generada por nosotros (y no de otro ni del store de
/// Nix) que tapa a la del paquete? Solo entonces se elimina.
fn is_stale_override(text: &str, nix_store: bool) -> bool {
    !nix_store && text.lines().any(|l| l.trim() == UNIT_MARK_LINE)
}

/// Línea `Description` de las unidades que genera Display00 (`unit_file`, `install.sh`).
const UNIT_MARK_LINE: &str =
    "Description=Display00: autoconfiguración de monitores y modo tapa (Hyprland)";

/// Quita la unidad de usuario nuestra que oculta a la del paquete. `true` si la quitó.
fn remove_stale_override() -> bool {
    let p = unit_path();
    let Ok(text) = std::fs::read_to_string(&p) else {
        return false;
    };
    let nix = std::fs::canonicalize(&p).is_ok_and(|r| r.starts_with("/nix/store"));
    if !is_stale_override(&text, nix) {
        return false;
    }
    std::fs::remove_file(&p).is_ok()
}

fn enable_managed() -> Result<(), String> {
    // Una unidad nuestra en ~/.config (AppImage/install.sh previos) tiene prioridad sobre la
    // del paquete y dejaría ejecutándose un binario viejo: se retira y se reinicia.
    if remove_stale_override() {
        systemctl(&["daemon-reload"])?;
        systemctl(&["enable", UNIT]).ok();
        systemctl(&["restart", UNIT])?;
        return Ok(());
    }
    if is_active() && is_enabled() {
        return Ok(());
    }
    // Ya activada para todos (`systemctl --global enable` del paquete): solo arrancarla.
    // Un `enable` por usuario dejaría un enlace en ~/.config/systemd/user que sobrevive a
    // la desinstalación del paquete.
    if is_enabled() {
        return systemctl(&["start", UNIT]).map(|_| ());
    }
    // En NixOS `enable` puede fallar con unidades del store: basta con arrancarla (el
    // daemon no hace nada si todas las funciones están apagadas).
    if systemctl(&["enable", "--now", UNIT]).is_err() {
        systemctl(&["start", UNIT])?;
    }
    Ok(())
}

fn enable_systemd(source: &Path) -> Result<(), String> {
    let (bin, bin_changed) = install_binary(source)?;
    let unit = unit_path();
    let unit_text = unit_file(&bin);
    let unit_changed = std::fs::read_to_string(&unit).map_or(true, |t| t != unit_text);
    if !bin_changed && !unit_changed && is_enabled() && is_active() {
        return Ok(());
    }
    // `daemon-reload` solo si la unidad cambió (recarga todo el gestor de usuario).
    if write_if_changed(&unit, &unit_text)? {
        systemctl(&["daemon-reload"])?;
    }
    systemctl(&["enable", UNIT])?;
    systemctl(&["restart", UNIT])?;
    Ok(())
}

fn spawn_detached(bin: &Path) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    // `setsid` (util-linux) sin `-f` no hace fork aquí: el pid del hijo es el del daemon.
    let mut cmd = match which("setsid") {
        Some(s) => {
            let mut c = Command::new(s);
            c.arg(bin);
            c
        }
        None => {
            let mut c = Command::new(bin);
            c.process_group(0);
            c
        }
    };
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("No se pudo arrancar {}: {e}", bin.display()))?;
    let _ = std::fs::write(pid_file(), child.id().to_string());
    // Somos su padre: si el daemon muere mientras la app sigue abierta, hay que recogerlo.
    // Un zombi conserva `/proc/<pid>/comm` y parecería vivo (no se volvería a lanzar).
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Todos los `display00d` de este usuario salvo el proceso actual: el del fichero de pid
/// y cualquier copia que espere el cerrojo de instancia única (tomaría el relevo).
fn user_daemons() -> Vec<u32> {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: `getuid` no tiene precondiciones.
    let uid = unsafe { libc::getuid() };
    let me = std::process::id();
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return running_pid().into_iter().collect();
    };
    dir.flatten()
        .filter_map(|e| {
            let pid: u32 = e.file_name().to_str()?.parse().ok()?;
            let ours = pid != me && e.metadata().ok()?.uid() == uid;
            let comm = std::fs::read_to_string(e.path().join("comm")).ok()?;
            (ours && comm.trim_end() == BIN).then_some(pid)
        })
        .collect()
}

/// SIGTERM al daemon (sin depender de un binario `kill` externo).
fn terminate(pid: u32) {
    if let Ok(pid) = libc::pid_t::try_from(pid) {
        // SAFETY: `kill` solo envía una señal; el pid se comprobó contra `/proc/<pid>/comm`
        // (y es de este usuario).
        unsafe { libc::kill(pid, libc::SIGTERM) };
    }
}

fn enable_autostart(source: &Path) -> Result<(), String> {
    let (bin, changed) = install_binary(source)?;
    write_if_changed(&autostart_path(), &desktop_file(&bin))?;
    // Hyprland no lee el autoarranque XDG: el fichero de monitores lo arranca. Si no se
    // puede, el daemon funciona en esta sesión pero no arrancará en la siguiente. No corta
    // lo demás (guardar ajustes, restaurar...): se registra y Ajustes lo muestra
    // (`config::autostart_programmed`).
    if let Err(e) = set_hyprland_autostart(Some(&bin)) {
        crate::clamshell::log(&format!("el servicio no arrancará solo con Hyprland: {e}"));
    }
    if changed && running_pid().is_some() {
        user_daemons().into_iter().for_each(terminate);
        let _ = std::fs::remove_file(pid_file());
    }
    if running_pid().is_none() {
        spawn_detached(&bin)?;
    }
    Ok(())
}

/// Instala (o actualiza) el daemon y lo arranca. Si ya está instalado, idéntico y en
/// marcha no se reinicia (los ajustes se leen en vivo): así activar o desactivar una
/// opción no corta el daemon ni suelta el bloqueo de la tapa.
pub fn enable(source_binary: Option<&Path>) -> Result<(), String> {
    let need = |s: Option<&Path>| -> Result<PathBuf, String> {
        s.map(Path::to_path_buf).map_or_else(find_daemon, Ok)
    };
    match mode() {
        Mode::Managed => {
            clear_hyprland_autostart();
            enable_managed()
        }
        Mode::Systemd => {
            clear_hyprland_autostart();
            enable_systemd(&need(source_binary)?)
        }
        Mode::Autostart => enable_autostart(&need(source_binary)?),
    }
}

/// Para y desactiva el daemon (solo para desinstalar). Antes de parar, el daemon no restaura nada: si la tapa
/// está cerrada con el externo activo, el usuario sigue con el externo como único.
pub fn disable() -> Result<(), String> {
    match mode() {
        Mode::Managed => {
            if systemctl(&["disable", "--now", UNIT]).is_err() {
                systemctl(&["stop", UNIT])?;
            }
        }
        Mode::Systemd => {
            if unit_path().exists() {
                systemctl(&["disable", "--now", UNIT])?;
            }
        }
        Mode::Autostart => {
            let _ = std::fs::remove_file(autostart_path());
            clear_hyprland_autostart();
            user_daemons().into_iter().for_each(terminate);
            let _ = std::fs::remove_file(pid_file());
        }
    }
    Ok(())
}

/// Asegura que el daemon está instalado, activado y en marcha (siempre: en reposo apenas
/// consume y lee los ajustes en vivo). Idempotente: si ya está todo al día no reinicia
/// nada.
pub fn sync(source_binary: Option<&Path>) -> Result<(), String> {
    enable(source_binary)
}

/// Lo llama la app en cada arranque (AppImage, primera ejecución...).
pub fn ensure_running() -> Result<(), String> {
    let bin = find_daemon().ok();
    if bin.is_none() && !is_managed() {
        return Err(find_daemon().unwrap_err());
    }
    enable(bin.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unidad_generada() {
        let u = unit_file(Path::new("/usr/bin/display00d"));
        assert!(u.contains("ExecStart=/usr/bin/display00d\n"));
        for k in [
            "Restart=always",
            "StartLimitIntervalSec=0",
            "KillMode=process",
            "WantedBy=default.target",
        ] {
            assert!(u.contains(k), "{k}");
        }
    }

    #[test]
    fn unidad_ajena_o_nix_no_se_toca() {
        let ours = unit_file(Path::new("/x/display00d"));
        assert!(is_stale_override(&ours, false));
        assert!(!is_stale_override(&ours, true));
        assert!(!is_stale_override("[Unit]\nDescription=Otra cosa\n", false));
    }

    #[test]
    fn unidad_generada_igual_a_la_del_paquete() {
        let pkg = include_str!("../../../packaging/systemd/display00d.service");
        assert_eq!(pkg, unit_file(Path::new("/usr/bin/display00d")));
    }

    #[test]
    fn install_sh_genera_la_misma_unidad() {
        let sh = include_str!("../../../scripts/install.sh");
        // El script solo sustituye ExecStart con el mismo escapado que `exec_arg`.
        for l in [
            r#"exe="${exe//\%/%%}""#,
            r#"exe="${exe//\$/\$\$}""#,
            r#"exe="${exe//\\/\\\\}""#,
            r#"exe="${exe//\"/\\\"}""#,
        ] {
            assert!(sh.contains(l), "{l}");
        }
    }

    #[test]
    fn unidad_con_espacios_y_porcentaje() {
        let u = unit_file(Path::new("/home/a b/100%/display00d"));
        assert!(
            u.contains("ExecStart=\"/home/a b/100%%/display00d\"\n"),
            "{u}"
        );
    }

    #[test]
    fn unidad_con_dolar_y_comillas() {
        assert_eq!(exec_arg(Path::new("/a/$HOME/d")), "/a/$$HOME/d");
        assert_eq!(exec_arg(Path::new("/a/\"b/d")), "\"/a/\\\"b/d\"");
    }

    #[test]
    fn desktop_reservados() {
        assert_eq!(desktop_exec_arg(Path::new("/a/100%/d")), "/a/100%%/d");
        assert_eq!(desktop_exec_arg(Path::new("/a/$b/d")), "\"/a/\\\\$b/d\"");
    }

    const INSTALL_SH: &str = include_str!("../../../scripts/install.sh");
    const PACKAGING_DESKTOP: &str = include_str!("../../../packaging/display00.desktop");

    #[test]
    fn install_sh_desktop_exec_igual_que_rust() {
        let start = "# >>> desktop_exec";
        let end = "# <<< desktop_exec";
        let a = INSTALL_SH.find(start).expect("falta marcador de inicio");
        let b = INSTALL_SH.find(end).expect("falta marcador de fin");
        assert!(a < b, "marcadores en orden incorrecto");
        let func = &INSTALL_SH[a + start.len()..b];

        let script = format!("{func}\ndesktop_exec \"$1\"");
        let paths = [
            "/home/u/.local/bin/display00",
            "/home/u/mi dir/display00",
            "/home/u/100%/display00",
            "/home/u/$HOME/display00",
            "/home/u/\"q\"/display00",
            "/home/u/a\\b/display00",
            "/home/u/`x`/display00",
            "/home/u/it's/display00",
            "/home/u/#c/display00",
            "/home/u/~/display00",
            "/home/u/*/display00",
            "/home/u/(p)/display00",
            "/home/josé/.local/bin/display00",
            "/a/%$\"`\\ '/d",
        ];
        for p in paths {
            let out = match std::process::Command::new("bash")
                .args(["-c", &script, "_", p])
                .output()
            {
                Ok(o) => o,
                Err(e) => {
                    eprintln!("bash no disponible, se omite: {e}");
                    return;
                }
            };
            assert!(
                out.status.success(),
                "bash falló para {p:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let got = String::from_utf8(out.stdout).unwrap();
            let got = got.strip_suffix('\n').unwrap_or(&got);
            assert_eq!(got, desktop_exec_arg(Path::new(p)), "ruta {p:?}");
        }
    }

    #[test]
    fn install_sh_bloque_de_arranque_igual_que_rust() {
        let start = "# >>> hypr_autostart";
        let end = "# <<< hypr_autostart";
        let a = INSTALL_SH.find(start).expect("falta marcador de inicio");
        let b = INSTALL_SH.find(end).expect("falta marcador de fin");
        let func = &INSTALL_SH[a + start.len()..b];
        let script = format!("say() {{ :; }}\n{func}\nhypr_autostart \"$1\"");
        let paths = [
            "/home/u/.local/bin/display00d",
            "/home/u/mi dir/display00d",
            "/home/u/it's/display00d",
            "/home/u/#c/display00d",
            "/home/u/\"q\"/display00d",
            "/home/u/a\\b/display00d",
            "/home/u/$HOME/`x`/display00d",
        ];
        for lua in [false, true] {
            for p in paths {
                let home = std::env::temp_dir()
                    .join(format!("d00-hypr-autostart-{}-{lua}", std::process::id()));
                let hypr = home.join(".config/hypr");
                std::fs::create_dir_all(&hypr).unwrap();
                let file = hypr.join(if lua { "monitors.lua" } else { "monitors.conf" });
                std::fs::write(&file, "reglas\n").unwrap();
                if lua {
                    std::fs::write(hypr.join("hyprland.lua"), "").unwrap();
                }
                let out = match std::process::Command::new("bash")
                    .args(["-c", &script, "_", p])
                    .env("HOME", &home)
                    .env_remove("XDG_CONFIG_HOME")
                    .env_remove("XDG_DATA_HOME")
                    .env_remove("XDG_STATE_HOME")
                    .output()
                {
                    Ok(o) => o,
                    Err(e) => {
                        eprintln!("bash no disponible, se omite: {e}");
                        return;
                    }
                };
                assert!(
                    out.status.success(),
                    "{}",
                    String::from_utf8_lossy(&out.stderr)
                );
                let got = std::fs::read_to_string(&file).unwrap();
                let want = format!(
                    "reglas\n{}",
                    crate::config::autostart_block(Path::new(p), lua)
                );
                assert_eq!(got, want, "ruta {p:?} (lua={lua})");
                let marker = home.join(".local/share/display00/hyprland-autostart");
                assert_eq!(std::fs::read_to_string(marker).unwrap(), p);
                let _ = std::fs::remove_dir_all(&home);
            }
        }
    }

    #[test]
    fn install_sh_escribe_exec_absoluto() {
        assert!(
            !INSTALL_SH.contains("install -Dm644 \"$DESKTOP_SRC\""),
            "install.sh aún instala $DESKTOP_SRC tal cual"
        );
        assert!(
            INSTALL_SH.contains("desktop_exec \"$PREFIX/bin/display00\""),
            "install.sh no llama a desktop_exec con la ruta absoluta"
        );
    }

    #[test]
    fn packaging_desktop_tiene_un_solo_exec() {
        let n = PACKAGING_DESKTOP
            .lines()
            .filter(|l| l.starts_with("Exec="))
            .count();
        assert_eq!(n, 1, "debe haber exactamente una línea Exec=");
    }

    /// La carpeta de ejecución es la que da la sesión (`XDG_RUNTIME_DIR`, aunque esté bajo
    /// /tmp: es decisión de quien la define). Sin ella, nunca el /tmp compartido: una
    /// carpeta `0700` propia en el estado del usuario, aunque falte HOME.
    #[test]
    fn carpeta_de_ejecucion_sin_tmp_compartido() {
        use std::ffi::OsStr;
        use std::os::unix::fs::PermissionsExt;
        let none = Path::new("");
        let run = Path::new("/run/user/1000");
        assert_eq!(
            runtime_dir_from(Some(OsStr::new("/run/user/1000")), None, none),
            run
        );

        let base = std::env::temp_dir().join(format!("d00-runtime-{}", std::process::id()));
        let state = base.join("state");
        let home = base.join("home");
        let want = state.join("display00/run");
        for xdg in [None, Some(OsStr::new(""))] {
            let d = runtime_dir_from(xdg, Some(state.as_os_str()), &home);
            assert_eq!(d, want);
            let mode = std::fs::metadata(&d).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700, "{}", d.display());
        }
        // Sin XDG_STATE_HOME: en el HOME dado.
        let d = runtime_dir_from(None, Some(OsStr::new("")), &home);
        assert_eq!(d, home.join(".local/state/display00/run"));
        let _ = std::fs::remove_dir_all(&base);
        // Sin HOME (ni estado): una ruta relativa, nunca /tmp (no se crea aquí: quedaría
        // en la carpeta del test).
        let rel = private_run_dir(None, none);
        assert!(!rel.starts_with("/tmp"), "{}", rel.display());
        assert_eq!(rel, Path::new(".local/state/display00/run"));
    }

    #[test]
    fn desktop_con_espacios() {
        let d = desktop_file(Path::new("/tmp/a b/display00d"));
        assert!(d.contains("Exec=\"/tmp/a b/display00d\"\n"), "{d}");
        assert!(d.starts_with("[Desktop Entry]"));
    }

    #[test]
    fn rutas_estables_locales_y_dev() {
        let h = Path::new("/home/u");
        assert!(stable_in(Path::new("/home/u/.local/bin/display00d"), h));
        assert!(stable_in(Path::new("/usr/local/bin/display00d"), h));
        assert!(!stable_in(
            Path::new("/home/u/.local/share/display00/display00d"),
            h
        ));
        assert!(!stable_in(
            Path::new("/home/u/g/D/target/release/display00d"),
            h
        ));
        assert!(!stable_in(
            Path::new("/tmp/.mount_abc/usr/bin/display00d"),
            h
        ));
    }

    #[test]
    fn rutas_estables() {
        assert!(is_stable_path(Path::new("/usr/bin/display00d")));
        assert!(!is_stable_path(Path::new(
            "/tmp/.mount_x/usr/bin/display00d"
        )));
        assert!(!is_stable_path(Path::new(
            "/home/u/target/release/display00d"
        )));
    }
}
