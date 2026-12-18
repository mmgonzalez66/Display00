mod common;
use common::{isolate_env, mon};
use display00_core::config::*;
use display00_core::modes;

fn m(name: &str, desc: &str, x: i32) -> display00_core::Monitor {
    mon(name, desc, 2560, 1440, 144.0, x, &[])
}

#[test]
fn lua_rule_basic() {
    let r = lua_rule(&m("DP-1", "Dell U2720Q ABC", 1920));
    assert!(r.contains("output = \"desc:Dell U2720Q ABC\""), "{r}");
    assert!(r.contains("mode = \"2560x1440@144.00\""));
    assert!(r.contains("position = \"1920x0\""));
    assert!(r.contains("scale = 1.0,"));
    assert!(r.contains("vrr = 0"));
    assert!(!r.contains("transform"));
    assert!(!r.contains("mirror"));
}

#[test]
fn lua_rule_falls_back_to_name_without_description() {
    assert!(lua_rule(&m("DP-2", "", 0)).contains("output = \"DP-2\""));
}

#[test]
fn lua_rule_scale_transform_vrr_mirror() {
    let mut x = m("eDP-1", "Panel", 0);
    x.scale = 1.25;
    x.transform = 3;
    x.vrr = true;
    x.mirror = Some("DP-1".into());
    let r = lua_rule(&x);
    assert!(r.contains("scale = 1.25,"), "{r}");
    assert!(r.contains("transform = 3,"));
    assert!(r.contains("mirror = \"DP-1\","));
    assert!(r.contains("vrr = 1"));
}

#[test]
fn lua_rule_disabled_is_minimal() {
    let mut x = m("eDP-1", "Panel", 0);
    x.disabled = true;
    let r = lua_rule(&x);
    assert!(r.contains("disabled = true"));
    assert!(!r.contains("mode ="));
    assert!(!r.contains("position"));
}

#[test]
fn lua_rule_escapes_quotes_in_description() {
    let r = lua_rule(&m("DP-1", "Weird \"Quote\" Mon", 0));
    assert!(r.contains("desc:Weird \\\"Quote\\\" Mon"), "{r}");
}

#[test]
fn lua_rule_hdmi_uses_pc_mode_and_modeline() {
    let mut x = mon(
        "HDMI-A-1",
        "TV",
        1920,
        1080,
        120.0,
        0,
        &["1920x1080@119.98Hz"],
    );
    assert!(lua_rule(&x).contains("mode = \"1920x1080@119.98\""));
    x.available_modes.clear();
    // Sin lista de modos, automático: no se inventa un modeline.
    assert!(lua_rule(&x).contains("mode = \"1920x1080@120.00\""));
    x.modeline_ok = true; // elegido en la app
    assert!(lua_rule(&x).contains("mode = \"modeline "));
}

#[test]
fn conf_rule_variants() {
    let mut x = m("DP-1", "Dell", 10);
    assert_eq!(
        conf_rule(&x),
        "monitor=desc:Dell,2560x1440@144.00,10x0,1.0,transform,0,vrr,0\n"
    );
    x.mirror = Some("eDP-1".into());
    x.scale = 1.5;
    assert!(conf_rule(&x).ends_with(",mirror,eDP-1\n"));
    assert!(conf_rule(&x).contains(",1.5,"));
    x.disabled = true;
    assert_eq!(conf_rule(&x), "monitor=desc:Dell,disable\n");
}

#[test]
fn negative_positions_roundtrip() {
    let mut x = m("DP-1", "Left", -2560);
    x.y = -300;
    let r = lua_rule(&x);
    assert!(r.contains("position = \"-2560x-300\""), "{r}");
    let parsed = parse_lua_rules(&r);
    assert_eq!(parsed[0].2, Some((-2560, -300)));
}

#[test]
fn lua_roundtrip_through_parser() {
    let mut a = m("DP-1", "Dell A", 0);
    a.scale = 1.5;
    a.transform = 1;
    a.vrr = true;
    let b = m("DP-2", "Dell B", 2560);
    let lua = to_lua(&[a, b]);
    let rules = parse_lua_rules(&lua);
    assert_eq!(rules.len(), 2);
    let (out, conf, pos) = &rules[0];
    assert_eq!(out, "desc:Dell A");
    assert_eq!((conf.width, conf.height), (2560, 1440));
    assert!((conf.refresh - 144.0).abs() < 1e-9);
    assert!((conf.scale - 1.5).abs() < 1e-9);
    assert_eq!(conf.transform, 1);
    assert!(conf.vrr);
    assert_eq!(*pos, Some((0, 0)));
    assert_eq!(rules[1].0, "desc:Dell B");
    assert_eq!(rules[1].2, Some((2560, 0)));
    assert!(!rules[1].1.vrr);
}

#[test]
fn parse_skips_disabled_and_mode_less_rules() {
    let mut off = m("eDP-1", "Panel", 0);
    off.disabled = true;
    assert!(parse_lua_rules(&to_lua(&[off])).is_empty());
    let src = "hl.monitor({\n    output = \"DP-9\",\n    position = \"0x0\"\n})\n";
    assert!(parse_lua_rules(src).is_empty());
    assert!(parse_lua_rules("").is_empty());
    assert!(parse_lua_rules("-- just a comment\n").is_empty());
}

#[test]
fn parse_mirror_rule_keeps_resolution() {
    let mut x = m("HDMI-A-2", "Proj", 0);
    x.mirror = Some("eDP-1".into());
    let rules = parse_lua_rules(&lua_rule(&x));
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].1.width, 2560);
}

#[test]
fn parse_modeline_mode() {
    let src = "hl.monitor({\n    output = \"desc:TV\",\n    mode = \"modeline 138.50 1920 1968 2000 2080 1080 1083 1088 1111 +hsync -vsync\",\n    position = \"0x0\",\n    scale = 1.0,\n    vrr = 0\n})\n";
    let r = parse_lua_rules(src);
    assert_eq!(r.len(), 1, "{r:?}");
    assert_eq!((r[0].1.width, r[0].1.height), (1920, 1080));
    assert!((r[0].1.refresh - 60.0).abs() < 0.2, "{}", r[0].1.refresh);
}

#[test]
fn modeline_generated_by_rule_is_parsed_back() {
    let mut x = mon(
        "HDMI-A-1",
        "TV",
        1920,
        1080,
        60.0,
        0,
        &["1920x1080@60.00Hz"],
    );
    x.modeline_ok = true;
    assert!(modes::output_mode(&x).starts_with("modeline"));
    let r = parse_lua_rules(&lua_rule(&x));
    assert_eq!(r.len(), 1);
    assert_eq!((r[0].1.width, r[0].1.height), (1920, 1080));
}

#[test]
fn render_file_preserves_disconnected_lua() {
    isolate_env();
    let old = to_lua(&[m("DP-3", "Old Monitor", 0), m("DP-1", "Dell A", 0)]);
    let cur = [m("DP-1", "Dell A", 100)];
    let out = render_file(&cur, &old, true);
    assert!(out.starts_with("-- Generado por Display00"));
    assert!(out.contains("position = \"100x0\""));
    assert!(out.contains("desc:Old Monitor"));
    assert!(out.contains("se conservan"));
    // La regla antigua del conectado no se duplica.
    assert_eq!(out.matches("desc:Dell A").count(), 1, "{out}");
    // Idempotente: re-renderizar con su propia salida no duplica nada.
    let again = render_file(&cur, &out, true);
    assert_eq!(again.matches("desc:Old Monitor").count(), 1);
    assert_eq!(again.matches("desc:Dell A").count(), 1);
}

#[test]
fn render_file_drops_old_rule_matched_by_connector_name() {
    isolate_env();
    let old = "hl.monitor({\n    output = \"DP-1\",\n    mode = \"1920x1080@60.00\",\n    position = \"0x0\",\n    scale = 1.0,\n    vrr = 0\n})\n";
    let out = render_file(&[m("DP-1", "Dell A", 0)], old, true);
    assert!(!out.contains("1920x1080@60.00"), "{out}");
    assert!(!out.contains("se conservan"));
}

#[test]
fn render_file_conf_preserves_and_handles_empty() {
    isolate_env();
    let old = "# comment\nmonitor=desc:Gone,1920x1080@60.00,0x0,1.0,transform,0,vrr,0\nmonitor = desc:Dell A,disable\nbind=SUPER,Q,exec,foo\n";
    let out = render_file(&[m("DP-1", "Dell A", 0)], old, false);
    assert!(out.starts_with("# Generado por Display00"));
    assert!(out.contains("monitor=desc:Gone,"));
    assert!(!out.contains("bind="));
    assert_eq!(out.matches("desc:Dell A").count(), 1);
    assert_eq!(
        render_file(&[], "", false),
        "# Generado por Display00. Se puede editar desde la app.\n\n"
    );
    assert_eq!(
        render_file(&[], "", true),
        "-- Generado por Display00. Se puede editar desde la app.\n\n"
    );
}

#[test]
fn render_file_unterminated_block_does_not_panic() {
    isolate_env();
    let out = render_file(&[m("DP-1", "A", 0)], "hl.monitor({\n output = \"x\"", true);
    assert!(out.contains("desc:A"));
}

#[test]
fn render_file_keeps_disabled_current_but_drops_mirror_to_it() {
    isolate_env();
    let mut a = m("HDMI-A-2", "Proj", 0);
    a.mirror = Some("eDP-1".into());
    let mut b = m("eDP-1", "Panel", 0);
    b.disabled = true;
    let out = render_file(&[a, b], "", true);
    // Un espejo hacia una salida desactivada dejaría el externo sin imagen.
    assert!(!out.contains("mirror ="), "{out}");
    assert!(out.contains("disabled = true"));
}

/// Dos monitores iguales sin nº de serie tal como los devuelve la interfaz: `dup_desc` no se
/// serializa, así que llegan sin la marca que pone `ipc::monitors`.
fn gemelos_desde_la_interfaz() -> Vec<display00_core::Monitor> {
    let mut a = m("DP-1", "AOC 24G2 X", 0);
    let mut b = m("DP-2", "AOC 24G2 X", 2560);
    (a.dup_desc, b.dup_desc) = (true, true);
    serde_json::from_str(&serde_json::to_string(&[a, b]).unwrap()).unwrap()
}

/// Una regla `desc:` casaría con las dos pantallas: la vista previa y el fichero guardado
/// deben identificarlas por conector aunque la lista venga de la interfaz.
#[test]
fn gemelos_llegados_de_la_interfaz_se_configuran_por_conector() {
    let twins = gemelos_desde_la_interfaz();
    let conf = to_conf(&twins);
    assert!(
        conf.contains("monitor=DP-1,") && conf.contains("monitor=DP-2,"),
        "{conf}"
    );
    let lua = to_lua(&twins);
    assert!(
        lua.contains("output = \"DP-1\"") && lua.contains("output = \"DP-2\""),
        "{lua}"
    );
    for lua in [false, true] {
        let file = render_file(&twins, "", lua);
        assert!(!file.contains("desc:AOC"), "{file}");
    }
}
