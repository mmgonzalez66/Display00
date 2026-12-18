#![allow(dead_code)]
//! Utilidades compartidas. No toca Hyprland ni el HOME real.

use display00_core::Monitor;
use std::sync::Once;

static INIT: Once = Once::new();

/// Aísla el proceso de test de la sesión real (una vez por proceso):
/// - HOME y todas las carpetas XDG (también `XDG_RUNTIME_DIR`, donde van la marca de prueba
///   y el pid del daemon) y las copias de seguridad, en un directorio temporal vacío;
/// - sin `HYPRLAND_INSTANCE_SIGNATURE` ni `WAYLAND_DISPLAY`;
/// - `hyprctl`, `systemctl` y `loginctl` de mentira, que siempre fallan, delante en `PATH`;
/// - sin tapa (`DISPLAY00_LID_FILE` apunta a un fichero que no existe) y sin consultar los
///   conectores de `/sys` (`DISPLAY00_ASSUME_CONNECTORS`).
pub fn isolate_env() {
    INIT.call_once(|| {
        let dir = std::env::temp_dir().join(format!("display00-core-it-{}", std::process::id()));
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        for tool in ["hyprctl", "systemctl", "loginctl"] {
            let p = bin.join(tool);
            std::fs::write(
                &p,
                "#!/bin/sh\necho \"$0: no disponible en los tests\" >&2\nexit 1\n",
            )
            .unwrap();
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let runtime = dir.join("run");
        {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&runtime)
                .unwrap();
        }
        let path = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        // SAFETY: se ejecuta una sola vez, antes de que los tests lean estas variables.
        unsafe {
            std::env::set_var("DISPLAY00_ASSUME_CONNECTORS", "1");
            std::env::set_var("DISPLAY00_LID_FILE", dir.join("sin-tapa"));
            std::env::set_var("DISPLAY00_BACKUP_DIR", dir.join("backups"));
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("config"));
            std::env::set_var("XDG_STATE_HOME", dir.join("state"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
            std::env::set_var("XDG_CACHE_HOME", dir.join("cache"));
            std::env::set_var("XDG_RUNTIME_DIR", &runtime);
            std::env::remove_var("HYPRLAND_INSTANCE_SIGNATURE");
            std::env::remove_var("WAYLAND_DISPLAY");
            std::env::set_var("PATH", path);
        }
    });
}

/// `Monitor::is_virtual` consulta /sys/class/drm fuera de `cfg(test)` del crate: los
/// conectores usados en los tests deben existir en la máquina para contar como físicos.
pub fn connectors_present(names: &[&str]) -> bool {
    let Ok(dir) = std::fs::read_dir("/sys/class/drm") else {
        return true;
    };
    let entries: Vec<String> = dir
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(String::from))
        .collect();
    names.iter().all(|n| {
        entries
            .iter()
            .any(|e| e.starts_with("card") && e.ends_with(&format!("-{n}")))
    })
}

pub fn mon(name: &str, desc: &str, w: u32, h: u32, hz: f64, x: i32, modes: &[&str]) -> Monitor {
    Monitor {
        id: 0,
        name: name.into(),
        description: desc.into(),
        make: String::new(),
        model: String::new(),
        serial: String::new(),
        width: w,
        height: h,
        refresh_rate: hz,
        x,
        y: 0,
        scale: 1.0,
        transform: 0,
        focused: false,
        disabled: false,
        dpms_status: true,
        vrr: false,
        available_modes: modes.iter().map(|s| s.to_string()).collect(),
        mirror_of: "none".into(),
        mirror: None,
        dup_desc: false,
        modeline_ok: false,
    }
}
