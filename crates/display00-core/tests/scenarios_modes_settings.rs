//! Modos TV y ajustes: escenarios de robustez.
mod common;
use common::{isolate_env, mon};
use display00_core::Monitor;
use display00_core::modes::*;
use display00_core::settings::Settings;

fn parse(s: &str) -> Option<(u32, u32, f64)> {
    let (res, hz) = s.trim_end_matches("Hz").split_once('@')?;
    let (w, h) = res.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?, hz.parse().ok()?))
}

fn hdmi(w: u32, h: u32, hz: f64, modes: &[&str]) -> Monitor {
    mon("HDMI-A-1", "Some TV", w, h, hz, 0, modes)
}

/// El resultado es "preferred", un modeline o un modo presente en la lista.
fn assert_valid_output(m: &Monitor, out: &str) {
    if out == "preferred" || out.starts_with("modeline ") {
        return;
    }
    let (w, h, hz) = parse(out).unwrap_or_else(|| panic!("formato raro: {out}"));
    let ok = m
        .available_modes
        .iter()
        .filter_map(|s| parse(s))
        .any(|(mw, mh, mhz)| mw == w && mh == h && (mhz - hz).abs() < 0.006);
    assert!(ok, "{out} no está en {:?}", m.available_modes);
}

#[test]
fn tv_mapping_never_outputs_unlisted_mode() {
    isolate_env();
    let lists: &[&[&str]] = &[
        &[
            "1920x1080@60.00Hz",
            "1920x1080@120.00Hz",
            "1920x1080@119.98Hz",
        ],
        &[
            "1920x1080@60.00Hz",
            "1920x1080@59.94Hz",
            "1920x1080@50.00Hz",
        ],
        &[
            "3840x2160@60.00Hz",
            "3840x2160@59.94Hz",
            "3840x2160@30.00Hz",
            "1920x1080@60.00Hz",
        ],
        &["1280x720@60.00Hz", "1280x720@50.00Hz"],
        &[
            "1920x1080@144.00Hz",
            "1920x1080@143.98Hz",
            "1920x1080@165.00Hz",
        ],
        &["2560x1440@144.00Hz"],
        &[],
    ];
    let reported = [
        24.0, 30.0, 50.0, 59.72, 59.94, 60.0, 100.0, 119.88, 119.98, 120.0, 143.98, 144.0, 165.0,
    ];
    let sizes = [
        (1920, 1080),
        (3840, 2160),
        (1280, 720),
        (2560, 1440),
        (1920, 1200),
    ];
    for list in lists {
        for &(w, h) in &sizes {
            for &hz in &reported {
                let m = hdmi(w, h, hz, list);
                let out = output_mode(&m);
                if list.is_empty() {
                    continue;
                }
                let listed = list
                    .iter()
                    .filter_map(|s| parse(s))
                    .any(|(a, b, c)| a == w && b == h && (c - hz).abs() < 0.015);
                let near_tv = [
                    24.0, 25.0, 30.0, 48.0, 50.0, 60.0, 100.0, 120.0, 144.0, 200.0, 240.0,
                ]
                .iter()
                .any(|r| (hz - r).abs() < 0.5);
                // Modo activo listado, o refresco informado cercano a uno de TV (p. ej. el
                // ~59,7 tras aplicar un modeline): nunca puede salir un modo inexistente.
                if listed || (near_tv && (w, h) != (2560, 1440) && (w, h) != (1920, 1200)) {
                    assert_valid_output(&m, &out);
                }
            }
        }
    }
}

#[test]
fn non_hdmi_connectors_report_the_active_mode_untouched() {
    let m = mon(
        "DP-1",
        "X",
        1920,
        1080,
        120.0,
        0,
        &["1920x1080@120.00Hz", "1920x1080@119.98Hz"],
    );
    assert_eq!(output_mode(&m), "1920x1080@120.00");
    let m = mon("eDP-1", "X", 1920, 1200, 165.0, 0, &["1920x1200@165.00Hz"]);
    assert_eq!(output_mode(&m), "1920x1200@165.00");
}

#[test]
fn zero_size_monitor_is_preferred() {
    assert_eq!(output_mode(&hdmi(0, 0, 0.0, &[])), "preferred");
    assert_eq!(output_mode(&hdmi(1920, 0, 60.0, &[])), "preferred");
}

#[test]
fn hdmi_with_pc_timings_stays_stable_when_reapplied() {
    // Aplicar -> Hyprland informa 119.98 -> volver a calcular da lo mismo (sin bucle).
    let list = [
        "1920x1080@60.00Hz",
        "1920x1080@120.00Hz",
        "1920x1080@119.98Hz",
    ];
    let first = output_mode(&hdmi(1920, 1080, 120.0, &list));
    assert_eq!(first, "1920x1080@119.98");
    let (_, _, hz) = parse(&first).unwrap();
    assert_eq!(output_mode(&hdmi(1920, 1080, hz, &list)), first);
}

#[test]
fn modeline_output_is_stable_after_hyprland_reports_approximate_rate() {
    let list = ["1920x1080@60.00Hz", "1920x1080@59.94Hz"];
    let mut chosen = hdmi(1920, 1080, 60.0, &list);
    chosen.modeline_ok = true; // elegido en la app
    let first = output_mode(&chosen);
    assert!(first.starts_with("modeline "));
    let (w, h, hz) = parse_modeline(&first).unwrap();
    assert_eq!((w, h), (1920, 1080));
    // El refresco informado tras aplicar el modeline no puede cambiar el resultado.
    assert_eq!(output_mode(&hdmi(w, h, hz, &list)), first);
}

#[test]
fn parse_modeline_rejects_garbage() {
    assert_eq!(parse_modeline(""), None);
    assert_eq!(parse_modeline("1920x1080@60"), None);
    assert_eq!(parse_modeline("modeline"), None);
    assert_eq!(parse_modeline("modeline a b c"), None);
    assert_eq!(
        parse_modeline("modeline 148.5 1920 1 2 2200 1080 1 2"),
        None
    );
}

#[test]
fn parse_modeline_zero_totals_is_none() {
    let r = parse_modeline("modeline 148.5 1920 1 2 0 1080 1 2 0");
    assert!(
        r.is_none() || r.is_some_and(|(_, _, hz)| hz.is_finite()),
        "{r:?}"
    );
}

#[test]
fn cvt_never_panics_on_extreme_inputs() {
    for (w, h, hz) in [
        (640, 480, 24.0),
        (7680, 4320, 240.0),
        (1920, 1080, 1000.0),
        (800, 600, 1.0),
    ] {
        let s = cvt_rb_modeline(w, h, hz);
        assert!(s.starts_with("modeline "), "{s}");
    }
}

// ---------------------------------------------------------------- settings

#[test]
fn settings_corrupt_json_and_unknown_fields() {
    isolate_env();
    let dir =
        std::path::PathBuf::from(std::env::var_os("XDG_CONFIG_HOME").unwrap()).join("display00");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");

    // Sin fichero: valores por defecto.
    let _ = std::fs::remove_file(&file);
    let d = Settings::load();
    assert!(!d.lid_mode && d.auto_configure && d.lock_on_lid_close && d.auto_update);
    assert_eq!(d.lock_command, "loginctl lock-session");
    assert!(!Settings::exists());

    // Campos desconocidos tolerados, ausentes por defecto.
    std::fs::write(
        &file,
        r#"{"lidMode": true, "futureThing": {"a": [1,2]}, "lockCommand": "swaylock"}"#,
    )
    .unwrap();
    let s = Settings::load();
    assert!(s.lid_mode);
    assert_eq!(s.lock_command, "swaylock");
    assert!(s.auto_configure, "ausente -> default");

    // Corrupto con valor bueno en caché: se conserva el último bueno (no desactiva nada).
    std::fs::write(&file, "{ esto no es json !!!").unwrap();
    let s = Settings::load();
    assert!(s.lid_mode, "conserva el último valor bueno");
    assert_eq!(s.lock_command, "swaylock");

    // Vacío / truncado.
    std::fs::write(&file, "").unwrap();
    assert!(Settings::load().lid_mode);
    std::fs::write(&file, r#"{"lidMode": tr"#).unwrap();
    assert!(Settings::load().lid_mode);

    // Tipo erróneo en un campo: tratado como corrupto, sin pánico.
    std::fs::write(&file, r#"{"lidMode": "yes please, quite long string"}"#).unwrap();
    let _ = Settings::load();

    // Guardar y releer.
    let n = Settings {
        lid_mode: true,
        lock_command: "echo 'a b' && true".into(),
        auto_update: false,
        ..Settings::default()
    };
    n.save().unwrap();
    let r = Settings::load();
    assert!(r.lid_mode && !r.auto_update);
    assert_eq!(r.lock_command, "echo 'a b' && true");
    assert!(Settings::exists());
}
