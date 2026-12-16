#![allow(dead_code)]
//! Utilidades compartidas. No toca Hyprland ni el HOME real.

use display00_core::Monitor;
use std::sync::Once;

static INIT: Once = Once::new();

/// Redirige HOME/XDG a un directorio temporal vacío (una vez por proceso de test).
pub fn isolate_env() {
    INIT.call_once(|| {
        let dir = std::env::temp_dir().join(format!("display00-core-it-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: se ejecuta una sola vez, antes de que los tests lean estas variables.
        unsafe {
            std::env::set_var("DISPLAY00_ASSUME_CONNECTORS", "1");
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("config"));
            std::env::set_var("XDG_STATE_HOME", dir.join("state"));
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
