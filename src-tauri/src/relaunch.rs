//! Reinicio de la app tras una actualización: vigila si su ejecutable ha sido sustituido
//! (lo instala el daemon en segundo plano, el botón «Instalar ahora» o el gestor de
//! paquetes) y avisa a la interfaz, que decide cuándo relanzar (sin cambios a medias).

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use display00_core::update::{self, InstallKind};
use tauri::{AppHandle, Emitter};

/// Variable con el pid del proceso anterior: la nueva instancia espera a que termine
/// antes de arrancar (si no, lo tomaría por otra instancia abierta y solo lo enfocaría).
pub const WAIT_PID_ENV: &str = "DISPLAY00_WAIT_PID";

const POLL: Duration = Duration::from_secs(5);
/// Tras detectar el cambio, margen para que el instalador termine de copiar ficheros.
const SETTLE: Duration = Duration::from_secs(3);

static RELAUNCHING: AtomicBool = AtomicBool::new(false);

/// Ejecutable que hay que relanzar: el AppImage (el montaje temporal desaparece al salir),
/// el lanzador del paquete de Nix (elige la versión actualizada) o el propio binario, sin
/// el " (deleted)" que añade Linux si fue sustituido.
fn target() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("APPIMAGE").filter(|v| !v.is_empty()) {
        return Some(p.into());
    }
    if let Some(n) = update::nix_self_active() {
        return Some(n.launcher("display00"));
    }
    let exe = std::fs::read_link("/proc/self/exe").ok()?;
    Some(PathBuf::from(
        exe.to_string_lossy().trim_end_matches(" (deleted)"),
    ))
}

/// Identidad del fichero en disco: (inodo, mtime, tamaño).
fn stamp(path: &PathBuf) -> Option<(u64, i64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(path).ok()?;
    Some((m.ino(), m.mtime(), m.size()))
}

/// Emite `app-updated` (una vez) cuando el ejecutable cambia en disco. No vigila las
/// compilaciones de desarrollo: ahí el binario cambia con cada `cargo build`.
pub fn watch(app: AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    // Nix: la versión nueva no sustituye al binario de la store; se escribe `version`.
    let nix = update::nix_self_active();
    let Some(path) = nix.as_ref().map(|n| n.version_file()).or_else(target) else {
        return;
    };
    // Sin `version` todavía (Nix sin actualizar nunca): cualquier fichero nuevo cuenta.
    let initial = stamp(&path);
    if initial.is_none() && nix.is_none() {
        return;
    }
    thread::spawn(move || {
        if update::detect_install_kind() == InstallKind::Dev {
            return;
        }
        loop {
            thread::sleep(POLL);
            let now = stamp(&path);
            if now.is_none() || now == initial {
                continue; // sin cambios, o a mitad de sustitución
            }
            thread::sleep(SETTLE);
            if stamp(&path).is_none() {
                continue;
            }
            let _ = app.emit("app-updated", ());
            return;
        }
    });
}

/// Arranca la versión instalada y cierra esta. La nueva instancia espera a que esta
/// termine (ver [`wait_for_previous`]); al salir se ejecuta la limpieza normal.
pub fn relaunch(app: &AppHandle) -> Result<(), String> {
    if RELAUNCHING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let result = (|| {
        let exe = target().ok_or("no se encuentra el ejecutable de Display00")?;
        if stamp(&exe).is_none() {
            return Err(format!("no existe {}", exe.display()));
        }
        let pid = std::process::id().to_string();
        let base = |c: &mut Command| {
            c.env(WAIT_PID_ENV, &pid)
                .env("DISPLAY00_DETACHED", "1")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
        };
        // Sesión propia: que no muera con este proceso ni con la terminal que lo lanzó.
        let mut c = Command::new("setsid");
        c.arg(&exe);
        base(&mut c);
        let spawned = c.spawn().or_else(|_| {
            use std::os::unix::process::CommandExt;
            let mut c = Command::new(&exe);
            base(&mut c);
            c.process_group(0).spawn()
        });
        spawned
            .map(|_| ())
            .map_err(|e| format!("no se pudo reiniciar Display00: {e}"))
    })();
    match result {
        Ok(()) => {
            app.exit(0);
            Ok(())
        }
        Err(e) => {
            RELAUNCHING.store(false, Ordering::SeqCst);
            Err(e)
        }
    }
}

/// En la instancia relanzada: espera (como mucho 10 s) a que termine la anterior.
pub fn wait_for_previous(pid: &str) {
    let Ok(pid) = pid.trim().parse::<u32>() else {
        return;
    };
    let stat = PathBuf::from(format!("/proc/{pid}/stat"));
    for _ in 0..200 {
        // Terminado: ya no existe, o es un zombi que su padre aún no ha recogido.
        let alive = std::fs::read_to_string(&stat).is_ok_and(|s| {
            s.rsplit_once(')')
                .is_some_and(|(_, rest)| !rest.trim_start().starts_with('Z'))
        });
        if !alive {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
}
