mod common;
use common::{isolate_env, mon};
use display00_core::Monitor;
use display00_core::profiles::*;

const MODES: &[&str] = &[
    "1920x1080@60.00Hz",
    "2560x1440@144.00Hz",
    "2560x1440@119.98Hz",
    "2560x1440@60.00Hz",
];

fn live(name: &str, desc: &str, hz: f64, x: i32, vrr: bool) -> Monitor {
    let mut m = mon(name, desc, 2560, 1440, hz, x, MODES);
    m.vrr = vrr;
    m
}

fn by_name<'a>(p: &'a Plan, n: &str) -> &'a Monitor {
    p.desired.iter().find(|m| m.name == n).unwrap()
}

// ---- 1. tolerancias y vrr ----

#[test]
fn refresh_60_vs_60_001_is_same() {
    let a = live("DP-1", "Dell A", 60.0, 0, false);
    let b = live("DP-1", "Dell A", 60.001, 0, false);
    assert!(same(&a, &b));
    assert!(same(&b, &a));
}

#[test]
fn vrr_difference_is_real_difference() {
    let a = live("DP-1", "Dell A", 60.0, 0, false);
    let b = live("DP-1", "Dell A", 60.001, 0, true);
    assert!(!same(&a, &b));
}

#[test]
fn conf_close_tolerates_refresh_but_not_vrr() {
    let a = MonitorConf::of(&live("DP-1", "Dell A", 60.0, 0, false));
    let b = MonitorConf::of(&live("DP-1", "Dell A", 60.001, 0, false));
    let c = MonitorConf::of(&live("DP-1", "Dell A", 60.001, 0, true));
    assert!(conf_close(&a, &b));
    assert!(!conf_close(&a, &c));
}

#[test]
fn profile_close_refresh_noise_vs_vrr() {
    isolate_env();
    let remembered = vec![live("DP-1", "Dell A", 60.0, 0, false)];
    let noisy = vec![live("DP-1", "Dell A", 60.001, 0, false)];
    let vrr_on = vec![live("DP-1", "Dell A", 60.001, 0, true)];

    let mut db_a = Db::default();
    db_a.remember(&remembered);
    let mut db_b = Db::default();
    db_b.remember(&noisy);
    let mut db_c = Db::default();
    db_c.remember(&vrr_on);

    let k = key(&physical(&remembered));
    assert!(profile_close(&db_a.profiles[&k], &db_b.profiles[&k]));
    assert!(!profile_close(&db_a.profiles[&k], &db_c.profiles[&k]));
}

// ---- 2. remember -> plan no produce cambios (sin bucle) ----

#[test]
fn plan_after_remember_matches_live() {
    isolate_env();
    let monitors = vec![
        live("DP-1", "Dell A", 59.951, 0, true),
        live("HDMI-A-1", "LG B", 143.98, 2560, false),
    ];
    let mut db = Db::default();
    db.remember(&monitors);
    let p = plan(&mut db, &monitors, None);
    assert!(p.from_profile);
    assert!(p.new_monitors.is_empty());
    for m in &monitors {
        assert!(same(by_name(&p, &m.name), m), "{} cambia", m.name);
    }
}

#[test]
fn plan_is_idempotent_with_refresh_noise() {
    isolate_env();
    let remembered = vec![live("DP-1", "Dell A", 60.0, 0, false)];
    let mut db = Db::default();
    db.remember(&remembered);
    let noisy = vec![live("DP-1", "Dell A", 60.001, 0, false)];
    let p = plan(&mut db, &noisy, None);
    assert!(p.from_profile);
    assert!(same(&p.desired[0], &noisy[0]));
}

#[test]
fn plan_restores_vrr_false_when_live_has_vrr_true() {
    isolate_env();
    let mut db = Db::default();
    db.remember(&[live("DP-1", "Dell A", 60.0, 0, false)]);
    let now = vec![live("DP-1", "Dell A", 60.001, 0, true)];
    let p = plan(&mut db, &now, None);
    assert!(p.from_profile);
    assert!(!p.desired[0].vrr);
    assert!(!same(&p.desired[0], &now[0]));
}

// ---- 3. monitor nuevo ----

fn unknown(name: &str, desc: &str) -> Monitor {
    // Recién conectado: sin modo activo, solo modos disponibles.
    mon(name, desc, 0, 0, 0.0, 0, MODES)
}

#[test]
fn new_monitor_best_mode_placed_right_and_remembered() {
    isolate_env();
    let known = live("DP-1", "Known A", 60.0, 0, false);
    let mut db = Db::default();
    db.remember(std::slice::from_ref(&known));

    let set = vec![known.clone(), unknown("HDMI-A-1", "Unknown EDID Z")];
    let prev = vec![MonitorId::from("Known A")];
    let p = plan(&mut db, &set, Some(&prev));
    assert!(!p.from_profile);
    assert_eq!(p.new_monitors, vec!["Unknown EDID Z".to_string()]);

    let n = by_name(&p, "HDMI-A-1");
    assert_eq!((n.width, n.height, n.refresh_rate), (2560, 1440, 144.0));
    assert!(!n.disabled);
    // A la derecha del conocido, sin solape.
    let k = by_name(&p, "DP-1");
    assert_eq!(n.x, k.x + k.width as i32);
    assert_eq!(n.y, k.y);

    // La base de datos lo recuerda.
    assert_eq!(db.monitors["Unknown EDID Z"].width, 2560);
    assert_eq!(db.monitors["Unknown EDID Z"].refresh, 144.0);
    assert_eq!(db.positions["Unknown EDID Z"].x, n.x);
    let pk = key(&physical(&set));
    assert!(db.profiles.contains_key(&pk));
    assert_eq!(db.profiles[&pk]["Unknown EDID Z"].x, n.x);
}

#[test]
fn new_monitor_without_previous_does_not_overlap() {
    isolate_env();
    let known = live("DP-1", "Known A", 60.0, 0, false);
    let mut db = Db::default();
    db.remember(std::slice::from_ref(&known));
    let set = vec![known, unknown("HDMI-A-1", "Unknown EDID Z")];
    let p = plan(&mut db, &set, None);
    let n = by_name(&p, "HDMI-A-1");
    let k = by_name(&p, "DP-1");
    assert!(n.x >= k.x + k.width as i32, "solapa: n.x={}", n.x);
}

#[test]
fn second_plan_of_same_set_is_from_profile_and_identical() {
    isolate_env();
    let set = vec![
        live("DP-1", "Known A", 60.0, 0, false),
        unknown("HDMI-A-1", "Unknown EDID Z"),
    ];
    let mut db = Db::default();
    let first = plan(&mut db, &set, None);
    assert!(!first.from_profile);

    let second = plan(&mut db, &set, None);
    assert!(second.from_profile);
    assert!(second.new_monitors.is_empty());
    assert_eq!(first.desired.len(), second.desired.len());
    for (a, b) in first.desired.iter().zip(&second.desired) {
        assert!(same(a, b), "{} difiere entre planes", a.name);
    }
}

#[test]
fn plan_of_new_monitor_then_live_applied_state_is_stable() {
    isolate_env();
    let set = vec![unknown("DP-1", "Unknown EDID Y")];
    let mut db = Db::default();
    let first = plan(&mut db, &set, None);
    // Hyprland aplica lo deseado; ahora el estado vivo coincide.
    let applied = first.desired.clone();
    let second = plan(&mut db, &applied, None);
    assert!(second.from_profile);
    assert!(same(&second.desired[0], &applied[0]));
}

// ---- 4. HDMI TV timing ----

#[test]
fn hdmi_120_vs_119_98_is_same() {
    let want = live("HDMI-A-1", "TV", 120.0, 0, false);
    let got = live("HDMI-A-1", "TV", 119.98, 0, false);
    assert!(same(&want, &got));
    assert!(conf_close(&MonitorConf::of(&want), &MonitorConf::of(&got)));
}

#[test]
fn refresh_beyond_tolerance_is_different() {
    let a = live("HDMI-A-1", "TV", 120.0, 0, false);
    let b = live("HDMI-A-1", "TV", 119.4, 0, false);
    assert!(!same(&a, &b));
}

#[test]
fn plan_hdmi_tv_timing_is_stable() {
    isolate_env();
    let mut db = Db::default();
    db.remember(&[live("HDMI-A-1", "TV", 120.0, 0, false)]);
    let now = vec![live("HDMI-A-1", "TV", 119.98, 0, false)];
    let p = plan(&mut db, &now, None);
    assert!(p.from_profile);
    assert!(same(&p.desired[0], &now[0]));
}
