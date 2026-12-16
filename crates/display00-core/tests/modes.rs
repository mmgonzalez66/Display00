mod common;
use common::mon;
use display00_core::modes::*;

const AOC_MODES: &[&str] = &[
    "1920x1080@60.00Hz",
    "1920x1080@120.00Hz",
    "1920x1080@119.88Hz",
    "1920x1080@119.98Hz",
    "1920x1080@59.94Hz",
];

fn hdmi(name: &str, hz: f64, modes: &[&str]) -> display00_core::Monitor {
    mon(name, "AOC", 1920, 1080, hz, 0, modes)
}

#[test]
fn tv_mode_detection() {
    assert!(is_tv_mode(1920, 1080, 60.0));
    assert!(is_tv_mode(1920, 1080, 59.94));
    assert!(is_tv_mode(3840, 2160, 30.0));
    assert!(is_tv_mode(1280, 720, 50.0));
    assert!(!is_tv_mode(1920, 1080, 119.98));
    assert!(!is_tv_mode(2560, 1440, 60.0));
    assert!(!is_tv_mode(1920, 1080, 75.0));
    assert!(!is_tv_mode(0, 0, 60.0));
}

#[test]
fn hdmi_tv_maps_to_pc_equivalent() {
    assert_eq!(
        output_mode(&hdmi("HDMI-A-1", 120.0, AOC_MODES)),
        "1920x1080@119.98"
    );
    // 119.88 es de TV (NTSC) pero 119.98 está a 0.1 Hz: se prefiere el más cercano no-TV.
    assert_eq!(
        output_mode(&hdmi("HDMI-A-1", 119.88, AOC_MODES)),
        "1920x1080@119.98"
    );
    // Ya es de PC: se queda.
    assert_eq!(
        output_mode(&hdmi("HDMI-A-1", 119.98, AOC_MODES)),
        "1920x1080@119.98"
    );
}

#[test]
fn hdmi_tv_without_equivalent_uses_cvt_modeline() {
    let mut m = hdmi("HDMI-A-1", 60.0, &["1920x1080@60.00Hz"]);
    // Automático: el modo de televisión anunciado, sin modeline nuevo.
    assert_eq!(output_mode(&m), "1920x1080@60.00");
    m.modeline_ok = true; // elegido en la app (con reversión)
    let out = output_mode(&m);
    assert_eq!(
        out,
        "modeline 138.50 1920 1968 2000 2080 1080 1083 1088 1111 +hsync -vsync"
    );
    let (w, h, hz) = parse_modeline(&out).unwrap();
    assert_eq!((w, h), (1920, 1080));
    assert!((hz - 60.0).abs() < 0.2, "{hz}");
}

#[test]
fn hdmi_equivalent_must_be_within_tolerance_and_same_resolution() {
    // Mismo refresco pero otra resolución: no cuenta.
    let mut m = hdmi(
        "HDMI-A-1",
        60.0,
        &["1280x720@59.80Hz", "1920x1080@60.00Hz", "1920x1080@61.00Hz"],
    );
    m.modeline_ok = true;
    assert!(output_mode(&m).starts_with("modeline "));
}

#[test]
fn non_hdmi_and_non_tv_untouched() {
    assert_eq!(
        output_mode(&hdmi("DP-1", 120.0, AOC_MODES)),
        "1920x1080@120.00"
    );
    assert_eq!(
        output_mode(&hdmi("eDP-1", 60.0, AOC_MODES)),
        "1920x1080@60.00"
    );
    let mut m = hdmi("HDMI-A-1", 75.03, AOC_MODES);
    (m.width, m.height) = (1280, 1024);
    assert_eq!(output_mode(&m), "1280x1024@75.03");
    let m = mon("HDMI-A-2", "x", 2560, 1440, 144.0, 0, &[]);
    assert_eq!(output_mode(&m), "2560x1440@144.00");
}

#[test]
fn zero_size_is_preferred() {
    assert_eq!(
        output_mode(&mon("HDMI-A-1", "x", 0, 0, 0.0, 0, &[])),
        "preferred"
    );
    assert_eq!(
        output_mode(&mon("DP-1", "x", 0, 1080, 60.0, 0, &[])),
        "preferred"
    );
}

#[test]
fn hdmi_ignores_unparseable_modes() {
    let m = hdmi(
        "HDMI-A-1",
        60.0,
        &["garbage", "", "1920x1080@abcHz", "axb@60Hz"],
    );
    assert!(output_mode(&m).starts_with("modeline "));
}

#[test]
fn modeline_roundtrip_many() {
    for &(w, h, hz) in &[
        (1920u32, 1080u32, 60.0f64),
        (1920, 1080, 120.0),
        (3840, 2160, 60.0),
        (1280, 720, 50.0),
        (1280, 800, 60.0),   // 16:10
        (1024, 768, 60.0),   // 4:3
        (1280, 1024, 60.0),  // 5:4
        (2560, 1080, 144.0), // otra relación
    ] {
        let ml = cvt_rb_modeline(w, h, hz);
        let (pw, ph, phz) = parse_modeline(&ml).unwrap_or_else(|| panic!("{ml}"));
        assert_eq!((pw, ph), (w, h), "{ml}");
        assert!((phz - hz).abs() < 0.5, "{w}x{h}@{hz}: {ml} -> {phz}");
    }
}

#[test]
fn cvt_known_values() {
    assert_eq!(
        cvt_rb_modeline(1920, 1080, 120.0),
        "modeline 285.50 1920 1968 2000 2080 1080 1083 1088 1144 +hsync -vsync"
    );
}

#[test]
fn parse_modeline_rejects_garbage() {
    assert_eq!(parse_modeline(""), None);
    assert_eq!(parse_modeline("1920x1080@60"), None);
    assert_eq!(parse_modeline("modeline"), None);
    assert_eq!(parse_modeline("modeline 1 2 3"), None);
    assert_eq!(parse_modeline("modeline a b c d e f g h i"), None);
}
