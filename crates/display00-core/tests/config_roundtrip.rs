//! Render -> parse de las reglas de monitor (Lua y clásico).
mod common;
use common::{isolate_env, mon};
use display00_core::Monitor;
use display00_core::config::*;

const MODES: &[&str] = &[
    "2560x1440@144.00Hz",
    "1920x1080@60.00Hz",
    "1920x1080@119.98Hz",
];

fn m(name: &str, desc: &str, w: u32, h: u32, hz: f64, x: i32, y: i32) -> Monitor {
    let mut v = mon(name, desc, w, h, hz, x, MODES);
    v.y = y;
    v
}

fn parse_one(mon: &Monitor) -> display00_core::profiles::MonitorConf {
    let rules = parse_lua_rules(&lua_rule(mon));
    assert_eq!(rules.len(), 1, "regla no legible:\n{}", lua_rule(mon));
    rules.into_iter().next().unwrap().1
}

#[test]
fn lua_roundtrip_basic_fields() {
    isolate_env();
    for (scale, transform, vrr, x, y) in [
        (1.0, 0u8, false, 0, 0),
        (1.25, 0, true, 1920, 0),
        (1.5, 1, false, -1440, -200),
        (1.0 + 1.0 / 3.0, 3, true, -2560, 120),
    ] {
        let mut v = m("DP-1", "Dell A", 2560, 1440, 144.0, x, y);
        v.scale = scale;
        v.transform = transform;
        v.vrr = vrr;
        let rules = parse_lua_rules(&lua_rule(&v));
        assert_eq!(rules.len(), 1);
        let (out, conf, pos) = &rules[0];
        assert_eq!(out, "desc:Dell A");
        assert_eq!((conf.width, conf.height), (2560, 1440));
        assert!((conf.refresh - 144.0).abs() < 0.01);
        assert!(
            (conf.scale - scale).abs() < 0.001,
            "{scale} -> {}",
            conf.scale
        );
        assert_eq!(conf.transform, transform);
        assert_eq!(conf.vrr, vrr);
        assert_eq!(*pos, Some((x, y)));
    }
}

#[test]
fn lua_scale_is_written_without_float_noise() {
    let mut v = m("DP-1", "Dell A", 2560, 1440, 144.0, 0, 0);
    for (s, txt) in [
        (1.25, "scale = 1.25,"),
        (1.5, "scale = 1.5,"),
        (1.0, "scale = 1.0,"),
    ] {
        v.scale = s;
        assert!(lua_rule(&v).contains(txt), "{}", lua_rule(&v));
    }
    v.scale = 1.0 + 1.0 / 3.0;
    assert!(lua_rule(&v).contains("scale = 1.333,"), "{}", lua_rule(&v));
}

#[test]
fn lua_roundtrip_modeline_on_hdmi() {
    // 1080p60 en HDMI sin equivalente de PC, elegido en la app: se escribe un modeline.
    let mut v = m("HDMI-A-1", "TV B", 1920, 1080, 60.0, 0, 0);
    v.modeline_ok = true;
    let rule = lua_rule(&v);
    assert!(rule.contains("modeline"), "{rule}");
    let conf = parse_one(&v);
    assert_eq!((conf.width, conf.height), (1920, 1080));
    assert!((conf.refresh - 59.93).abs() < 0.05, "{}", conf.refresh);
}

#[test]
fn lua_roundtrip_hdmi_pc_mode() {
    let v = m("HDMI-A-1", "TV B", 1920, 1080, 120.0, 0, 0);
    let conf = parse_one(&v);
    assert!((conf.refresh - 119.98).abs() < 0.01, "{}", conf.refresh);
}

#[test]
fn lua_disabled_has_no_importable_rule_but_is_valid() {
    let mut v = m("DP-1", "Dell A", 2560, 1440, 144.0, 0, 0);
    v.disabled = true;
    let r = lua_rule(&v);
    assert!(r.contains("disabled = true"));
    assert!(!r.contains("mode ="));
    assert!(parse_lua_rules(&r).is_empty());
}

#[test]
fn lua_mirror_is_written_and_classic_too() {
    let mut v = m("HDMI-A-1", "TV B", 1920, 1080, 60.0, 0, 0);
    v.mirror = Some("DP-1".into());
    assert!(lua_rule(&v).contains("mirror = \"DP-1\""));
    assert!(classic_keyword(&v).ends_with(",mirror,DP-1"));
    // Y sin espejo no aparece.
    v.mirror = None;
    assert!(!lua_rule(&v).contains("mirror"));
    assert!(!classic_keyword(&v).contains("mirror"));
}

#[test]
fn classic_keyword_fields() {
    let mut v = m("DP-1", "Dell A", 2560, 1440, 144.0, -2560, -10);
    v.scale = 1.25;
    v.transform = 2;
    v.vrr = true;
    assert_eq!(
        classic_keyword(&v),
        "desc:Dell A,2560x1440@144.00,-2560x-10,1.25,transform,2,vrr,1"
    );
    v.disabled = true;
    assert_eq!(classic_keyword(&v), "desc:Dell A,disable");
    assert_eq!(conf_rule(&v), "monitor=desc:Dell A,disable\n");
}

#[test]
fn empty_description_falls_back_to_connector_name() {
    let v = m("DP-1", "", 2560, 1440, 144.0, 0, 0);
    let r = parse_lua_rules(&lua_rule(&v));
    assert_eq!(r[0].0, "DP-1");
    assert!(classic_keyword(&v).starts_with("DP-1,"));
}

#[test]
fn lua_roundtrip_unicode_description() {
    let v = m(
        "DP-1",
        "Écran Ünï 日本語 – 27 pulgadas",
        2560,
        1440,
        144.0,
        0,
        0,
    );
    let r = parse_lua_rules(&lua_rule(&v));
    assert_eq!(r[0].0, v.output_id());
}

#[test]
fn lua_roundtrip_description_with_commas() {
    let v = m("DP-1", "Acme, Inc. Monitor, 27", 2560, 1440, 144.0, 0, 0);
    let r = parse_lua_rules(&lua_rule(&v));
    assert_eq!(r[0].0, v.output_id());
}

#[test]
fn lua_roundtrip_description_with_quotes() {
    let v = m("DP-1", "Acme 27\" Pro", 2560, 1440, 144.0, 0, 0);
    let r = parse_lua_rules(&lua_rule(&v));
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].0, v.output_id(), "output leído = {:?}", r[0].0);
}

#[test]
fn lua_resave_with_quotes_in_desc_does_not_duplicate() {
    isolate_env();
    let v = m("DP-1", "Acme 27\" Pro", 2560, 1440, 144.0, 0, 0);
    let first = render_file(std::slice::from_ref(&v), "", true);
    let second = render_file(&[v], &first, true);
    assert_eq!(second.matches("hl.monitor(").count(), 1, "{second}");
}

#[test]
fn lua_resave_is_idempotent_with_plain_and_comma_desc() {
    isolate_env();
    for desc in ["Dell A", "Acme, Inc. Monitor, 27", "Écran Ünï 日本語"] {
        let v = m("DP-1", desc, 2560, 1440, 144.0, 0, 0);
        let first = render_file(std::slice::from_ref(&v), "", true);
        let second = render_file(&[v], &first, true);
        assert_eq!(first, second, "no idempotente para {desc:?}");
    }
}

#[test]
fn conf_resave_is_idempotent_plain_desc() {
    isolate_env();
    let v = m("DP-1", "Dell A", 2560, 1440, 144.0, -10, 0);
    let first = render_file(std::slice::from_ref(&v), "", false);
    let second = render_file(&[v], &first, false);
    assert_eq!(first, second);
}

#[test]
fn conf_resave_with_comma_desc_does_not_duplicate() {
    isolate_env();
    let v = m("DP-1", "Acme, Inc. Monitor, 27", 2560, 1440, 144.0, 0, 0);
    let first = render_file(std::slice::from_ref(&v), "", false);
    let second = render_file(&[v], &first, false);
    assert_eq!(second.matches("monitor=").count(), 1, "{second}");
}

#[test]
fn render_keeps_disconnected_rules_and_replaces_connected() {
    isolate_env();
    for lua in [true, false] {
        let a = m("DP-1", "Dell A", 2560, 1440, 144.0, 0, 0);
        let b = m("DP-2", "Dell B", 1920, 1080, 60.0, 2560, 0);
        let file = render_file(&[a.clone(), b.clone()], "", lua);
        // Solo A conectado, y cambia de posición.
        let mut a2 = a.clone();
        a2.x = 500;
        let out = render_file(&[a2], &file, lua);
        assert!(
            out.contains("Dell B"),
            "se pierde el desconectado (lua={lua})"
        );
        assert!(out.contains("se conservan"));
        assert_eq!(
            out.matches("Dell A").count(),
            1,
            "A duplicado (lua={lua})\n{out}"
        );
        assert!(out.contains("500x0"));
        // Y al volver a conectar B no queda duplicado.
        let back = render_file(&[a.clone(), b.clone()], &out, lua);
        assert_eq!(back.matches("Dell B").count(), 1);
        assert!(!back.contains("se conservan"));
    }
}

#[test]
fn render_matches_by_connector_name_when_description_changed() {
    isolate_env();
    let old = m("DP-1", "Old desc", 2560, 1440, 144.0, 0, 0);
    let file = render_file(&[old], "", true);
    // Regla previa con output = nombre de conector: no se duplica.
    let existing = format!(
        "{file}hl.monitor({{\n    output = \"DP-1\",\n    mode = \"1920x1080@60.00\"\n}})\n"
    );
    let new = m("DP-1", "New desc", 2560, 1440, 144.0, 0, 0);
    let out = render_file(&[new], &existing, true);
    assert!(!out.contains("output = \"DP-1\""), "{out}");
}

#[test]
fn render_file_empty_inputs() {
    assert!(render_file(&[], "", true).starts_with("--"));
    assert!(render_file(&[], "", false).starts_with('#'));
    assert!(to_lua(&[]).starts_with("--"));
    assert!(to_conf(&[]).starts_with('#'));
}

#[test]
fn parse_lua_rules_tolerates_garbage() {
    assert!(parse_lua_rules("").is_empty());
    assert!(parse_lua_rules("hl.monitor(").is_empty());
    assert!(parse_lua_rules("hl.monitor({ output = \"x\" })").is_empty());
    let src = "-- c\nhl.monitor({\n output = \"DP-1\",\n mode = \"abc\",\n})\nhl.monitor({\n output = \"DP-2\",\n mode = \"1920x1080@60\",\n position = \"zxz\"\n})\n";
    let r = parse_lua_rules(src);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].0, "DP-2");
    assert_eq!(r[0].2, None);
    assert_eq!(r[0].1.scale, 1.0);
}
