// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::IsTerminal;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

const USAGE: &str = concat!(
    "Uso: display00 [--foreground] [--version] [--help]\n",
    "\n",
    "  -f, --foreground  no se desacopla de la terminal\n",
    "  -V, --version     muestra la versión\n",
    "  -h, --help        muestra esta ayuda",
);

/// Relanza el proceso desacoplado de la terminal (nueva sesión, sin stdio).
/// Devuelve true si el hijo se ha lanzado y este proceso debe terminar.
fn detach(args: &[String]) -> bool {
    // En AppImage, current_exe apunta a un montaje temporal que desaparece al salir el padre.
    let exe = match std::env::var_os("APPIMAGE").filter(|v| !v.is_empty()) {
        Some(p) => p.into(),
        None => match std::env::current_exe() {
            Ok(p) => p,
            Err(_) => return false,
        },
    };
    let base = |c: &mut Command| {
        c.args(args)
            .env("DISPLAY00_DETACHED", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
    };
    // setsid crea una sesión nueva: el cierre de la terminal (SIGHUP) no la alcanza.
    let mut c = Command::new("setsid");
    c.arg(&exe);
    base(&mut c);
    if c.spawn().is_ok() {
        return true;
    }
    let mut c = Command::new(&exe);
    base(&mut c);
    c.process_group(0).spawn().is_ok()
}

/// La composición por GPU de WebKitGTK (DMA-BUF) es fiable aquí: hay un nodo de render y no
/// está cargado el controlador propietario de NVIDIA (ventanas en blanco con algunas versiones).
fn gpu_compositing_ok() -> bool {
    let render_node = std::fs::read_dir("/dev/dri").is_ok_and(|d| {
        d.flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("renderD"))
    });
    render_node && !std::path::Path::new("/sys/module/nvidia").exists()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str, b: &str| args.iter().any(|x| x == a || x == b);
    if has("--version", "-V") {
        println!("display00 {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if has("--help", "-h") {
        println!("{USAGE}");
        return;
    }
    if has("--install-daemon", "--install-daemon") {
        // Lo usa el daemon tras actualizar el AppImage: refresca su copia y lo reinicia.
        if let Err(e) = display00_core::service::ensure_running() {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    let interactive = std::io::stdin().is_terminal() || std::io::stdout().is_terminal();
    if interactive
        && !has("--foreground", "-f")
        && std::env::var_os("DISPLAY00_DETACHED").is_none()
        && detach(&args)
    {
        return;
    }

    // Relanzada tras una actualización: esperar a que se cierre la versión anterior.
    if let Some(pid) = std::env::var_os(display00_lib::relaunch::WAIT_PID_ENV) {
        // SAFETY: se ejecuta al inicio, antes de crear ningún hilo.
        unsafe { std::env::remove_var(display00_lib::relaunch::WAIT_PID_ENV) };
        display00_lib::relaunch::wait_for_previous(&pid.to_string_lossy());
    }

    // WebKitGTK: el renderizador DMA-BUF compone en la GPU. Sin él, cada fotograma se pinta
    // en la CPU y se copia: los diálogos animaban a ~30 fps en vez de a la frecuencia de la
    // pantalla (medido en WebKitGTK 2.54 a 120 Hz). Solo se desactiva donde suele fallar
    // (controlador propietario de NVIDIA) o no hay GPU. Se respeta el valor del usuario.
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() && !gpu_compositing_ok() {
        // SAFETY: se ejecuta al inicio, antes de crear ningún hilo.
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
    }
    display00_lib::run()
}
