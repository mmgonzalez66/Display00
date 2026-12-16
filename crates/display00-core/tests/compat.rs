//! Compatibilidad entre distros y versiones de Hyprland: detección de sabor (Lua/clásico),
//! argumentos de `hyprctl keyword monitor`, directorios de socket y JSON antiguo.
mod common;
use common::mon;
use display00_core::Monitor;
use display00_core::config::{classic_keyword, conf_rule};
use display00_core::ipc::{Flavor, detect_flavor, socket_dirs};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("display00-compat-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn dp(desc: &str) -> Monitor {
    mon("DP-1", desc, 2560, 1440, 144.0, 1920, &[])
}

// ---- detect_flavor ----

#[test]
fn flavor_lua_present() {
    let d = tmp("lua");
    std::fs::write(d.join("hyprland.lua"), "").unwrap();
    assert_eq!(detect_flavor(&d), Flavor::Lua);
}

#[test]
fn flavor_empty_dir_is_classic() {
    assert_eq!(detect_flavor(&tmp("empty")), Flavor::Classic);
}

#[test]
fn flavor_conf_only_is_classic() {
    let d = tmp("conf");
    std::fs::write(d.join("hyprland.conf"), "").unwrap();
    assert_eq!(detect_flavor(&d), Flavor::Classic);
}

#[test]
fn flavor_both_prefers_lua() {
    let d = tmp("both");
    std::fs::write(d.join("hyprland.conf"), "").unwrap();
    std::fs::write(d.join("hyprland.lua"), "").unwrap();
    assert_eq!(detect_flavor(&d), Flavor::Lua);
}

#[test]
fn flavor_missing_dir_is_classic() {
    assert_eq!(
        detect_flavor(Path::new("/nonexistent/display00/zzz")),
        Flavor::Classic
    );
}

#[test]
fn flavor_other_lua_file_ignored() {
    let d = tmp("otherlua");
    std::fs::write(d.join("monitors.lua"), "").unwrap();
    assert_eq!(detect_flavor(&d), Flavor::Classic);
}

// ---- classic_keyword ----

#[test]
fn keyword_equals_conf_rule_without_prefix_and_newline() {
    let mut cases = vec![
        dp("Dell U2720Q ABC"),
        mon("DP-2", "", 1920, 1080, 60.0, 0, &[]),
    ];
    let mut t = dp("Panel");
    t.scale = 1.25;
    t.transform = 3;
    t.vrr = true;
    t.mirror = Some("eDP-1".into());
    cases.push(t);
    for m in &cases {
        let expected = conf_rule(m);
        let expected = expected
            .strip_prefix("monitor=")
            .unwrap()
            .trim_end_matches('\n');
        assert_eq!(classic_keyword(m), expected);
        assert!(!classic_keyword(m).contains('\n'));
        assert!(!classic_keyword(m).starts_with("monitor="));
    }
}

#[test]
fn keyword_normal() {
    assert_eq!(
        classic_keyword(&dp("Dell U2720Q ABC")),
        "desc:Dell U2720Q ABC,2560x1440@144.00,1920x0,1.0,transform,0,vrr,0"
    );
}

#[test]
fn keyword_falls_back_to_name() {
    assert!(classic_keyword(&dp("")).starts_with("DP-1,2560x1440@144.00,"));
}

#[test]
fn keyword_disabled() {
    let mut m = dp("Dell");
    m.disabled = true;
    assert_eq!(classic_keyword(&m), "desc:Dell,disable");
    let mut n = dp("");
    n.disabled = true;
    assert_eq!(classic_keyword(&n), "DP-1,disable");
}

#[test]
fn keyword_mirror_transform_vrr_scale() {
    let mut m = dp("");
    m.scale = 1.5;
    m.transform = 1;
    m.vrr = true;
    m.mirror = Some("eDP-1".into());
    assert_eq!(
        classic_keyword(&m),
        "DP-1,2560x1440@144.00,1920x0,1.5,transform,1,vrr,1,mirror,eDP-1"
    );
}

#[test]
fn keyword_negative_position() {
    let mut m = dp("");
    m.x = -2560;
    m.y = -300;
    assert!(classic_keyword(&m).contains(",-2560x-300,"));
}

#[test]
fn keyword_hdmi_120_maps_to_119_98() {
    let m = mon(
        "HDMI-A-1",
        "TV",
        1920,
        1080,
        120.0,
        0,
        &["1920x1080@119.98Hz"],
    );
    assert!(
        classic_keyword(&m).contains("1920x1080@119.98"),
        "{}",
        classic_keyword(&m)
    );
    assert!(!classic_keyword(&m).contains("@120.00"));
}

#[test]
fn keyword_hdmi_60_becomes_modeline_only_when_chosen_in_the_app() {
    let mut m = mon(
        "HDMI-A-1",
        "TV",
        1920,
        1080,
        60.0,
        0,
        &["1920x1080@60.00Hz"],
    );
    // Camino automático: el modo de televisión anunciado, sin modeline nuevo.
    assert!(classic_keyword(&m).starts_with("desc:TV,1920x1080@60.00,"));
    m.modeline_ok = true;
    let k = classic_keyword(&m);
    assert!(k.starts_with("desc:TV,modeline "), "{k}");
    assert!(k.ends_with(",0x0,1.0,transform,0,vrr,0"), "{k}");
    // Ya en uso (Hyprland informa ~59,93, que no está en la lista): se conserva.
    m.modeline_ok = false;
    m.refresh_rate = 59.93;
    assert!(classic_keyword(&m).starts_with("desc:TV,modeline "));
}

#[test]
fn keyword_dp_untouched_even_at_tv_rate() {
    let m = mon("DP-1", "Mon", 1920, 1080, 60.0, 0, &["1920x1080@60.00Hz"]);
    assert!(classic_keyword(&m).contains(",1920x1080@60.00,"));
}

// ---- socket_dirs ----

fn uid() -> u32 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").unwrap().uid()
}

fn with_runtime<R>(val: Option<&str>, f: impl FnOnce() -> R) -> R {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let old = std::env::var_os("XDG_RUNTIME_DIR");
    // SAFETY: serializado por ENV_LOCK; ningún otro test de este binario toca XDG_RUNTIME_DIR.
    unsafe {
        match val {
            Some(v) => std::env::set_var("XDG_RUNTIME_DIR", v),
            None => std::env::remove_var("XDG_RUNTIME_DIR"),
        }
    }
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    unsafe {
        match old {
            Some(v) => std::env::set_var("XDG_RUNTIME_DIR", v),
            None => std::env::remove_var("XDG_RUNTIME_DIR"),
        }
    }
    match r {
        Ok(r) => r,
        Err(e) => std::panic::resume_unwind(e),
    }
}

#[test]
fn socket_dirs_order_with_xdg() {
    let dirs = with_runtime(Some("/run/custom-xdg"), socket_dirs);
    assert_eq!(
        dirs,
        vec![
            PathBuf::from("/run/custom-xdg/hypr"),
            PathBuf::from(format!("/run/user/{}/hypr", uid())),
            PathBuf::from("/tmp/hypr"),
        ]
    );
}

#[test]
fn socket_dirs_without_xdg() {
    let dirs = with_runtime(None, socket_dirs);
    assert!(dirs.contains(&PathBuf::from(format!("/run/user/{}/hypr", uid()))));
    assert_eq!(dirs.last(), Some(&PathBuf::from("/tmp/hypr")));
    assert!(!dirs.is_empty());
}

#[test]
fn socket_dirs_xdg_equal_to_run_user_has_no_reorder() {
    let x = format!("/run/user/{}", uid());
    let dirs = with_runtime(Some(&x), socket_dirs);
    assert_eq!(dirs[0], PathBuf::from(format!("{x}/hypr")));
    assert_eq!(dirs.last(), Some(&PathBuf::from("/tmp/hypr")));
}

// ---- JSON de Hyprland antiguo ----

const JSON_034: &str = r#"[{
 "id": 0, "name": "eDP-1", "description": "BOE 0x0BCA", "make": "BOE", "model": "0x0BCA",
 "serial": "", "width": 1920, "height": 1080, "refreshRate": 60.00100,
 "x": 0, "y": 0, "activeWorkspace": {"id": 1, "name": "1"}, "reserved": [0,0,0,0],
 "scale": 1.00, "transform": 0, "focused": true, "dpmsStatus": true, "vrr": false,
 "activelyTearing": false
},{
 "id": 1, "name": "HDMI-A-1", "description": "Samsung Electric Company SAMSUNG 0x01000E00",
 "make": "Samsung Electric Company", "model": "SAMSUNG", "serial": "0x01000E00",
 "width": 3840, "height": 2160, "refreshRate": 30.00000, "x": 1920, "y": 0,
 "scale": 2.00, "transform": 1, "focused": false
}]"#;

const JSON_041: &str = r#"[{
 "id": 0, "name": "DP-1", "description": "Dell Inc. DELL U2720Q ABC123",
 "make": "Dell Inc.", "model": "DELL U2720Q", "serial": "ABC123",
 "width": 3840, "height": 2160, "physicalWidth": 600, "physicalHeight": 340,
 "refreshRate": 59.99700, "x": 0, "y": 0,
 "activeWorkspace": {"id": 1, "name": "1"}, "specialWorkspace": {"id": 0, "name": ""},
 "reserved": [0,0,0,0], "scale": 1.50, "transform": 0, "focused": true,
 "dpmsStatus": true, "vrr": true, "solitary": "0", "activelyTearing": false,
 "disabled": false, "currentFormat": "XRGB8888", "mirrorOf": "none",
 "availableModes": ["3840x2160@59.99Hz", "3840x2160@30.00Hz", "1920x1080@60.00Hz"]
},{
 "id": 1, "name": "HDMI-A-1", "description": "LG Electronics LG TV 0x01010101",
 "make": "LG Electronics", "model": "LG TV", "serial": "0x01010101",
 "width": 1920, "height": 1080, "refreshRate": 60.00000, "x": 2560, "y": 0,
 "scale": 1.00, "transform": 0, "focused": false, "dpmsStatus": false, "vrr": false,
 "disabled": true, "mirrorOf": "0", "availableModes": ["1920x1080@60.00Hz"]
}]"#;

#[test]
fn json_034_minimal_defaults() {
    let ms: Vec<Monitor> = serde_json::from_str(JSON_034).unwrap();
    assert_eq!(ms.len(), 2);
    let a = &ms[0];
    assert_eq!((a.name.as_str(), a.width, a.height), ("eDP-1", 1920, 1080));
    assert!(a.focused && a.dpms_status && !a.vrr && !a.disabled);
    assert!(a.available_modes.is_empty());
    assert!(a.mirror.is_none());
    let b = &ms[1];
    assert_eq!((b.transform, b.x), (1, 1920));
    assert!(b.dpms_status, "dpmsStatus ausente debe ser true");
    assert!((b.scale - 2.0).abs() < 1e-9);
    assert_eq!(b.serial, "0x01000E00");
}

#[test]
fn json_041_full() {
    let ms: Vec<Monitor> = serde_json::from_str(JSON_041).unwrap();
    assert!(ms[0].vrr && ms[0].focused);
    assert_eq!(ms[0].available_modes.len(), 3);
    assert_eq!(ms[0].mirror_of, "none");
    assert!(ms[1].disabled && !ms[1].dpms_status);
    assert_eq!(ms[1].mirror_of, "0");
    assert!(ms[1].mirror.is_none());
}

#[test]
fn json_missing_optionals_only_required_fields() {
    let j =
        r#"{"id":3,"name":"DP-9","width":1,"height":1,"refreshRate":60.0,"x":0,"y":0,"scale":1.0}"#;
    let m: Monitor = serde_json::from_str(j).unwrap();
    assert!(m.dpms_status && !m.vrr && !m.disabled && !m.focused);
    assert_eq!(m.transform, 0);
    assert!(m.description.is_empty() && m.make.is_empty() && m.mirror_of.is_empty());
    // y se puede generar una regla a partir de él
    assert_eq!(
        classic_keyword(&m),
        "DP-9,1x1@60.00,0x0,1.0,transform,0,vrr,0"
    );
}

#[test]
fn json_missing_required_field_errors() {
    let j = r#"{"id":3,"name":"DP-9","width":1,"height":1,"x":0,"y":0,"scale":1.0}"#;
    assert!(serde_json::from_str::<Monitor>(j).is_err());
}

#[test]
fn json_034_rules_are_usable() {
    let ms: Vec<Monitor> = serde_json::from_str(JSON_034).unwrap();
    assert_eq!(
        classic_keyword(&ms[0]),
        "desc:BOE 0x0BCA,1920x1080@60.00,0x0,1.0,transform,0,vrr,0"
    );
}
