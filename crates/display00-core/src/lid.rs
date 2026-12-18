//! Estado físico de la tapa.
//!
//! Fuentes, por orden:
//! 1. ACPI (`/proc/acpi/button/lid/*/state`): la mayoría de portátiles x86.
//! 2. El interruptor `SW_LID` del dispositivo de entrada que lo anuncia (portátiles ARM
//!    como los Apple Silicon con Asahi o los Snapdragon, equipos sin ACPI), leído con
//!    `EVIOCGSW` si el usuario puede abrir `/dev/input/eventN`.
//! 3. Si no, la propiedad `LidClosed` de logind/elogind (`busctl` o `dbus-send`).
//!
//! Las fuentes 2 y 3 solo se usan si algún dispositivo de entrada anuncia `SW_LID`: en
//! un sobremesa (`None`) no se lanza ningún proceso.
//!
//! Solo para tests: con `DISPLAY00_LID_FILE` la tapa sale de ese fichero (ver
//! [`simulated`]) y no se mira el hardware.

use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Lid {
    Open,
    Closed,
}

/// `None` si el equipo no expone la tapa (sobremesa) o no se puede leer.
pub fn state() -> Option<Lid> {
    if let Some(file) = std::env::var_os("DISPLAY00_LID_FILE") {
        // Solo para tests: si llega al entorno de una sesión de verdad, que se note en el registro.
        static WARNED: std::sync::Once = std::sync::Once::new();
        WARNED.call_once(|| {
            eprintln!(
                "Display00: DISPLAY00_LID_FILE={} — la tapa se lee de ese fichero, no del hardware",
                file.to_string_lossy()
            );
        });
        return simulated(std::fs::read_to_string(file).ok().as_deref());
    }
    acpi_state().or_else(switch_state)
}

/// Tapa de los tests (`DISPLAY00_LID_FILE`): `open` o `closed`; un fichero ausente o con
/// otra cosa es un equipo sin tapa.
fn simulated(text: Option<&str>) -> Option<Lid> {
    match text?.trim() {
        "open" => Some(Lid::Open),
        "closed" => Some(Lid::Closed),
        _ => None,
    }
}

/// ¿Expone este equipo el estado de la tapa? (Falso en sobremesas.)
pub fn available() -> bool {
    state().is_some()
}

fn acpi_state() -> Option<Lid> {
    let dir = std::fs::read_dir("/proc/acpi/button/lid").ok()?;
    // `LID`, `LID0`, `LID1`...: orden estable, el primero legible manda.
    let mut entries: Vec<_> = dir.flatten().map(|e| e.path()).collect();
    entries.sort();
    for entry in entries {
        let Ok(s) = std::fs::read_to_string(entry.join("state")) else {
            continue;
        };
        if s.contains("closed") {
            return Some(Lid::Closed);
        }
        if s.contains("open") {
            return Some(Lid::Open);
        }
    }
    None
}

/// `/dev/input/eventN` del dispositivo que anuncia `SW_LID` (se busca una vez).
fn lid_device() -> Option<&'static PathBuf> {
    static DEV: OnceLock<Option<PathBuf>> = OnceLock::new();
    DEV.get_or_init(find_lid_device).as_ref()
}

fn find_lid_device() -> Option<PathBuf> {
    let mut inputs: Vec<PathBuf> = std::fs::read_dir("/sys/class/input")
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("input"))
        })
        .collect();
    inputs.sort();
    inputs.into_iter().find_map(|input| {
        let caps = std::fs::read_to_string(input.join("capabilities/sw")).ok()?;
        if !has_sw_lid(&caps) {
            return None;
        }
        std::fs::read_dir(&input).ok()?.flatten().find_map(|e| {
            let name = e.file_name().into_string().ok()?;
            name.starts_with("event")
                .then(|| PathBuf::from("/dev/input").join(name))
        })
    })
}

/// `capabilities/sw` es una máscara hexadecimal en palabras (la menos significativa al
/// final); `SW_LID` es el bit 0.
fn has_sw_lid(caps: &str) -> bool {
    caps.split_whitespace()
        .last()
        .and_then(|w| u64::from_str_radix(w, 16).ok())
        .is_some_and(|w| w & 1 == 1)
}

fn switch_state() -> Option<Lid> {
    let dev = lid_device()?;
    evdev_state(dev).or_else(cached_logind_state)
}

/// `EVIOCGSW`: estado actual de los interruptores del dispositivo.
#[cfg(any(
    target_arch = "x86_64",
    target_arch = "x86",
    target_arch = "aarch64",
    target_arch = "arm",
    target_arch = "riscv64",
    target_arch = "loongarch64"
))]
fn evdev_state(dev: &std::path::Path) -> Option<Lid> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    // Sin permiso (lo normal: root/input) falla al abrir y se pasa a logind.
    let f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(dev)
        .ok()?;
    let mut bits = [0u8; 8];
    // _IOC(_IOC_READ, 'E', 0x1b, len) en las arquitecturas con la codificación genérica.
    let request = (2u64 << 30) | ((bits.len() as u64) << 16) | (0x45 << 8) | 0x1b;
    // SAFETY: `bits` es un búfer válido del tamaño indicado en la petición; el descriptor
    // sigue abierto mientras dura la llamada.
    let r = unsafe { libc::ioctl(f.as_raw_fd(), request as _, bits.as_mut_ptr()) };
    (r >= 0).then(|| {
        if bits[0] & 1 == 1 {
            Lid::Closed
        } else {
            Lid::Open
        }
    })
}

#[cfg(not(any(
    target_arch = "x86_64",
    target_arch = "x86",
    target_arch = "aarch64",
    target_arch = "arm",
    target_arch = "riscv64",
    target_arch = "loongarch64"
)))]
fn evdev_state(_dev: &std::path::Path) -> Option<Lid> {
    None
}

/// logind se consulta como mucho cada medio segundo (el daemon y la app sondean).
fn cached_logind_state() -> Option<Lid> {
    static LAST: Mutex<Option<(Instant, Option<Lid>)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((t, v)) = *last
        && t.elapsed() < Duration::from_millis(500)
    {
        return v;
    }
    let v = logind_state();
    *last = Some((Instant::now(), v));
    v
}

fn logind_state() -> Option<Lid> {
    let run = |prog: &str, args: &[&str]| -> Option<String> {
        let mut cmd = std::process::Command::new(prog);
        cmd.args(args)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let (ok, out, _) = crate::ipc::run_with_timeout(cmd, Duration::from_secs(2)).ok()?;
        ok.then_some(out)
    };
    if let Some(out) = run(
        "busctl",
        &[
            "get-property",
            "org.freedesktop.login1",
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            "LidClosed",
        ],
    ) {
        return parse_bool_reply(&out);
    }
    // elogind sin busctl: dbus-send (paquete dbus).
    let out = run(
        "dbus-send",
        &[
            "--system",
            "--print-reply",
            "--dest=org.freedesktop.login1",
            "/org/freedesktop/login1",
            "org.freedesktop.DBus.Properties.Get",
            "string:org.freedesktop.login1.Manager",
            "string:LidClosed",
        ],
    )?;
    parse_bool_reply(&out)
}

/// `b true` (busctl) o `variant boolean true` (dbus-send).
fn parse_bool_reply(out: &str) -> Option<Lid> {
    let last = out.split_whitespace().last()?;
    match last {
        "true" => Some(Lid::Closed),
        "false" => Some(Lid::Open),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mascara_sw_lid() {
        assert!(has_sw_lid("1\n"));
        assert!(has_sw_lid("3"));
        assert!(!has_sw_lid("2")); // solo SW_TABLET_MODE
        assert!(has_sw_lid("10000 1"));
        assert!(!has_sw_lid("1 0"));
        assert!(!has_sw_lid(""));
    }

    #[test]
    fn respuesta_de_logind() {
        assert_eq!(parse_bool_reply("b true\n"), Some(Lid::Closed));
        assert_eq!(parse_bool_reply("b false\n"), Some(Lid::Open));
        assert_eq!(
            parse_bool_reply(
                "method return time=1 sender=:1.2 -> destination=:1.9\n   variant       boolean true\n"
            ),
            Some(Lid::Closed)
        );
        assert_eq!(parse_bool_reply(""), None);
    }

    /// La interfaz recibe `"open"`/`"closed"` (ver `LidStatus` en `types.ts`).
    #[test]
    fn se_serializa_en_minusculas() {
        assert_eq!(serde_json::to_string(&Lid::Open).unwrap(), r#""open""#);
        assert_eq!(serde_json::to_string(&Lid::Closed).unwrap(), r#""closed""#);
    }

    #[test]
    fn tapa_simulada_de_los_tests() {
        assert_eq!(simulated(Some("open\n")), Some(Lid::Open));
        assert_eq!(simulated(Some("closed")), Some(Lid::Closed));
        // Fichero ausente o con otra cosa: equipo sin tapa.
        assert_eq!(simulated(None), None);
        assert_eq!(simulated(Some("")), None);
        assert_eq!(simulated(Some("abierta")), None);
    }
}
