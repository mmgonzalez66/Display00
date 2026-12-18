mod common;
use common::{isolate_env, mon};
use display00_core::Monitor;
use display00_core::profiles::*;

/// `isolate_env` fija DISPLAY00_ASSUME_CONNECTORS: `is_virtual` no consulta /sys/class/drm.
macro_rules! need_connectors {
    ($($c:expr),*) => {
        isolate_env();
        let _ = [$($c),*];
    };
}

const BIG: &[&str] = &[
    "1920x1080@60.00Hz",
    "2560x1440@144.00Hz",
    "2560x1440@60.00Hz",
    "1280x720@240.00Hz",
];

fn by_name<'a>(p: &'a Plan, n: &str) -> &'a Monitor {
    p.desired.iter().find(|m| m.name == n).unwrap()
}

// ---- best_mode (no depende del hardware) ----

#[test]
fn best_mode_max_resolution_then_refresh() {
    let m = mon("DP-1", "d", 0, 0, 0.0, 0, BIG);
    assert_eq!(best_mode(&m), Some((2560, 1440, 144.0)));
}

#[test]
fn best_mode_resolution_beats_refresh() {
    let m = mon(
        "DP-1",
        "d",
        0,
        0,
        0.0,
        0,
        &["1920x1080@360.00Hz", "3840x2160@30.00Hz"],
    );
    assert_eq!(best_mode(&m), Some((3840, 2160, 30.0)));
}

#[test]
fn best_mode_cinema_4k_does_not_beat_uhd_at_higher_refresh() {
    // Televisores: 4096x2160 (DCI) solo a 24/30 Hz junto a 3840x2160 a 60 Hz.
    let tv = &[
        "3840x2160@60.00Hz",
        "4096x2160@24.00Hz",
        "4096x2160@30.00Hz",
        "3840x2160@30.00Hz",
        "1920x1080@120.00Hz",
    ];
    assert_eq!(
        best_mode(&mon("HDMI-A-1", "tv", 0, 0, 0.0, 0, tv)),
        Some((3840, 2160, 60.0))
    );
    // Con el mismo refresco gana el más ancho (como antes).
    let same = &["3840x2160@60.00Hz", "4096x2160@60.00Hz"];
    assert_eq!(
        best_mode(&mon("HDMI-A-1", "tv", 0, 0, 0.0, 0, same)),
        Some((4096, 2160, 60.0))
    );
    // Un ultrapanorámico no cede su resolución nativa a un 16:9 más rápido.
    let uw = &["3440x1440@100.00Hz", "2560x1440@144.00Hz"];
    assert_eq!(
        best_mode(&mon("DP-1", "uw", 0, 0, 0.0, 0, uw)),
        Some((3440, 1440, 100.0))
    );
}

#[test]
fn best_mode_compares_area_not_width() {
    // 1600x1200 (1.92M) > 1920x1000 (1.92M)? 1.92M == 1.92M -> por refresco.
    let m = mon(
        "DP-1",
        "d",
        0,
        0,
        0.0,
        0,
        &["1920x1080@60.00Hz", "1600x1200@60.00Hz"],
    );
    assert_eq!(best_mode(&m), Some((1920, 1080, 60.0)));
}

#[test]
fn best_mode_edge_cases() {
    assert_eq!(best_mode(&mon("DP-1", "d", 0, 0, 0.0, 0, &[])), None);
    assert_eq!(
        best_mode(&mon(
            "DP-1",
            "d",
            0,
            0,
            0.0,
            0,
            &["junk", "1920x1080", "x@Hz"]
        )),
        None
    );
    // Entradas basura mezcladas con válidas.
    let m = mon("DP-1", "d", 0, 0, 0.0, 0, &["junk", "1280x720@60.00Hz"]);
    assert_eq!(best_mode(&m), Some((1280, 720, 60.0)));
    // Sin sufijo Hz.
    let m = mon("DP-1", "d", 0, 0, 0.0, 0, &["1280x720@60.00"]);
    assert_eq!(best_mode(&m), Some((1280, 720, 60.0)));
}

// ---- same ----

#[test]
fn same_tolerances() {
    let a = mon("DP-1", "d", 1920, 1080, 60.0, 0, &[]);
    let mut b = a.clone();
    assert!(same(&a, &b));
    b.refresh_rate = 60.3;
    assert!(same(&a, &b));
    b.refresh_rate = 61.0;
    assert!(!same(&a, &b));
    b = a.clone();
    b.x = 1;
    assert!(!same(&a, &b));
    b = a.clone();
    b.mirror = Some("X".into());
    assert!(!same(&a, &b));
    // Ambos desactivados: el resto da igual.
    let (mut c, mut d) = (a.clone(), a.clone());
    c.disabled = true;
    d.disabled = true;
    d.width = 5;
    assert!(same(&c, &d));
    assert!(!same(&a, &c));
}

// ---- physical / key (sin duplicados no necesita hardware si son virtuales) ----

#[test]
fn physical_ignores_virtual_outputs_and_key_is_sorted() {
    isolate_env();
    let v = mon("HEADLESS-1", "virt", 1920, 1080, 60.0, 0, &[]);
    let f = mon("FALLBACK", "fb", 1920, 1080, 60.0, 0, &[]);
    assert!(physical(&[v, f]).is_empty());
    assert_eq!(key(&[]), "");
    let a = (MonitorId::from("B"), mon("DP-1", "B", 1, 1, 1.0, 0, &[]));
    let b = (MonitorId::from("A"), mon("DP-2", "A", 1, 1, 1.0, 0, &[]));
    assert_eq!(key(&[a.clone(), b.clone()]), key(&[b, a]));
}

#[test]
fn physical_disambiguates_identical_monitors() {
    need_connectors!("DP-1", "HDMI-A-1");
    let a = mon("DP-1", "Same Model", 1920, 1080, 60.0, 0, &[]);
    let b = mon("HDMI-A-1", "Same Model", 1920, 1080, 60.0, 0, &[]);
    let p = physical(&[a, b]);
    let ids: Vec<&str> = p.iter().map(|(i, _)| i.as_str()).collect();
    assert_eq!(ids, vec!["Same Model @DP-1", "Same Model @HDMI-A-1"]);
}

#[test]
fn physical_without_description_uses_name() {
    need_connectors!("DP-1");
    let p = physical(&[mon("DP-1", "", 1920, 1080, 60.0, 0, &[])]);
    assert_eq!(p[0].0, "DP-1");
}

// ---- plan ----

#[test]
fn new_monitor_gets_best_mode() {
    need_connectors!("DP-1");
    let mut db = Db::default();
    // Conectado en 1080p60 pero ofrece 1440p144.
    let m = mon("DP-1", "Dell", 1920, 1080, 60.0, 0, BIG);
    let p = plan(&mut db, &[m], None);
    assert!(!p.from_profile);
    assert_eq!(p.new_monitors, vec!["Dell".to_string()]);
    let d = &p.desired[0];
    assert_eq!((d.width, d.height, d.refresh_rate), (2560, 1440, 144.0));
    assert!(!d.disabled);
    // Se ha memorizado.
    assert_eq!(db.monitors["Dell"].width, 2560);
}

#[test]
fn new_monitor_without_modes_keeps_current() {
    need_connectors!("DP-1");
    let mut db = Db::default();
    let m = mon("DP-1", "Dell", 1920, 1080, 60.0, 0, &[]);
    let p = plan(&mut db, &[m], None);
    assert_eq!(
        (p.desired[0].width, p.desired[0].refresh_rate),
        (1920, 60.0)
    );
}

#[test]
fn known_monitor_restores_conf() {
    need_connectors!("DP-1");
    let mut db = Db::default();
    db.monitors.insert(
        "Dell".into(),
        MonitorConf {
            width: 1920,
            height: 1080,
            refresh: 60.0,
            scale: 1.5,
            transform: 1,
            vrr: true,
        },
    );
    let m = mon("DP-1", "Dell", 2560, 1440, 144.0, 0, BIG);
    let p = plan(&mut db, &[m], None);
    assert!(p.new_monitors.is_empty());
    let d = &p.desired[0];
    assert_eq!((d.width, d.height, d.refresh_rate), (1920, 1080, 60.0));
    assert_eq!((d.scale, d.transform, d.vrr), (1.5, 1, true));
}

#[test]
fn second_plan_same_set_restores_profile() {
    need_connectors!("DP-1", "HDMI-A-1");
    let mut db = Db::default();
    let a = mon("DP-1", "A", 1920, 1080, 60.0, 0, BIG);
    let b = mon("HDMI-A-1", "B", 1920, 1080, 60.0, 0, BIG);
    let first = plan(&mut db, &[a.clone(), b.clone()], Some(&[]));
    assert!(!first.from_profile);
    // Posición de B a la derecha de A.
    assert!(by_name(&first, "HDMI-A-1").x > 0);
    // El usuario cambia algo y confirma.
    let mut edited = first.desired.clone();
    edited[1].x = 5000;
    edited[1].scale = 2.0;
    db.remember(&edited);
    // Hyprland reporta otra cosa al reconectar: se restaura el perfil guardado.
    let second = plan(&mut db, &[a, b], None);
    assert!(second.from_profile);
    assert!(second.new_monitors.is_empty());
    let b2 = by_name(&second, "HDMI-A-1");
    assert_eq!((b2.x, b2.scale), (5000, 2.0));
}

#[test]
fn profile_restores_mirror_and_disabled_by_name() {
    need_connectors!("DP-1", "HDMI-A-1");
    let mut db = Db::default();
    let a = mon("DP-1", "A", 1920, 1080, 60.0, 0, &[]);
    let mut b = mon("HDMI-A-1", "B", 1920, 1080, 60.0, 0, &[]);
    b.mirror = Some("DP-1".into());
    db.remember(&[a.clone(), b.clone()]);
    // Reconecta con otro conector para B? Aquí solo se verifica el espejo.
    let p = plan(
        &mut db,
        &[a, mon("HDMI-A-1", "B", 1920, 1080, 60.0, 0, &[])],
        None,
    );
    assert!(p.from_profile);
    assert_eq!(by_name(&p, "HDMI-A-1").mirror.as_deref(), Some("DP-1"));
    assert_eq!(by_name(&p, "DP-1").mirror, None);
}

#[test]
fn profile_keeps_disabled_monitor_disabled() {
    need_connectors!("eDP-1", "DP-1");
    let mut db = Db::default();
    let mut i = mon("eDP-1", "Panel", 1920, 1200, 60.0, 0, &[]);
    let e = mon("DP-1", "Ext", 2560, 1440, 60.0, 0, &[]);
    i.disabled = true;
    db.remember(&[i.clone(), e.clone()]);
    i.disabled = false;
    let p = plan(&mut db, &[i, e], None);
    assert!(p.from_profile);
    assert!(by_name(&p, "eDP-1").disabled);
    assert!(!by_name(&p, "DP-1").disabled);
}

#[test]
fn new_monitor_placed_to_the_right_without_overlap() {
    need_connectors!("eDP-1", "DP-1", "HDMI-A-1");
    let mut db = Db::default();
    let a = mon("eDP-1", "Panel", 1920, 1080, 60.0, 0, &[]);
    let prev = plan(&mut db, std::slice::from_ref(&a), None);
    let prev_ids = vec![MonitorId::from("Panel")];
    assert_eq!(prev.desired[0].x, 0);
    let b = mon("DP-1", "Ext", 2560, 1440, 60.0, 0, &["2560x1440@60.00Hz"]);
    let p = plan(&mut db, &[a.clone(), b.clone()], Some(&prev_ids));
    assert_eq!(by_name(&p, "eDP-1").x, 0);
    assert_eq!(by_name(&p, "DP-1").x, 1920);
    // Tercer monitor: a la derecha de ambos.
    let c = mon("HDMI-A-1", "Third", 1280, 720, 60.0, 0, &[]);
    let ids = vec![MonitorId::from("Panel"), MonitorId::from("Ext")];
    let mut cur = p.desired.clone();
    cur.push(c);
    let p = plan(&mut db, &cur, Some(&ids));
    assert_eq!(by_name(&p, "HDMI-A-1").x, 1920 + 2560);
}

#[test]
fn scale_affects_placement_offset() {
    need_connectors!("eDP-1", "DP-1");
    let mut db = Db::default();
    let mut a = mon("eDP-1", "Panel", 2880, 1800, 60.0, 0, &[]);
    a.scale = 2.0;
    let ids = vec![MonitorId::from("Panel")];
    let b = mon("DP-1", "Ext", 1920, 1080, 60.0, 0, &[]);
    let p = plan(&mut db, &[a, b], Some(&ids));
    assert_eq!(by_name(&p, "DP-1").x, 1440);
}

#[test]
fn rotated_monitor_uses_swapped_size() {
    need_connectors!("eDP-1", "DP-1");
    let mut db = Db::default();
    let mut a = mon("eDP-1", "Panel", 1920, 1080, 60.0, 0, &[]);
    a.transform = 1;
    let ids = vec![MonitorId::from("Panel")];
    let b = mon("DP-1", "Ext", 1920, 1080, 60.0, 0, &[]);
    let p = plan(&mut db, &[a, b], Some(&ids));
    assert_eq!(by_name(&p, "DP-1").x, 1080);
}

#[test]
fn returning_monitor_recovers_last_position_if_free() {
    need_connectors!("eDP-1", "DP-1");
    let mut db = Db::default();
    let a = mon("eDP-1", "Panel", 1920, 1080, 60.0, 0, &[]);
    let mut b = mon("DP-1", "Ext", 2560, 1440, 60.0, 0, &[]);
    b.x = 1920;
    // Memoriza el layout con B a la izquierda (x=-2560), luego solo A.
    let mut left = b.clone();
    left.x = -2560;
    db.remember(&[a.clone(), left]);
    db.remember(std::slice::from_ref(&a));
    let ids = vec![MonitorId::from("Panel")];
    let p = plan(&mut db, &[a.clone(), b.clone()], Some(&ids));
    // Hay perfil de la combinación (A+B) guardado, así que se restaura.
    assert!(p.from_profile);
    assert_eq!(by_name(&p, "DP-1").x, -2560);
    // Sin perfil de combinación pero con posición recordada: se prueba con forget.
    let mut db2 = Db::default();
    db2.positions
        .insert("Ext".into(), Position { x: -2560, y: 0 });
    db2.monitors.insert(
        "Ext".into(),
        MonitorConf {
            width: 2560,
            height: 1440,
            refresh: 60.0,
            scale: 1.0,
            transform: 0,
            vrr: false,
        },
    );
    let p = plan(&mut db2, &[a, b], Some(&ids));
    assert!(!p.from_profile);
    assert_eq!(by_name(&p, "DP-1").x, -2560);
}

#[test]
fn remembered_position_overlapping_falls_back_to_right() {
    need_connectors!("eDP-1", "DP-1");
    let mut db = Db::default();
    db.positions.insert("Ext".into(), Position { x: 100, y: 0 });
    let a = mon("eDP-1", "Panel", 1920, 1080, 60.0, 0, &[]);
    let b = mon("DP-1", "Ext", 2560, 1440, 60.0, 0, &[]);
    let ids = vec![MonitorId::from("Panel")];
    let p = plan(&mut db, &[a, b], Some(&ids));
    assert_eq!(by_name(&p, "DP-1").x, 1920);
}

#[test]
fn identical_monitors_get_distinct_identities() {
    need_connectors!("DP-1", "HDMI-A-1");
    let mut db = Db::default();
    let a = mon("DP-1", "Twin", 1920, 1080, 60.0, 0, BIG);
    let b = mon("HDMI-A-1", "Twin", 1920, 1080, 60.0, 0, BIG);
    let p = plan(&mut db, &[a, b], Some(&[]));
    assert_eq!(p.new_monitors.len(), 2);
    assert_ne!(p.new_monitors[0], p.new_monitors[1]);
    assert_ne!(by_name(&p, "DP-1").x, by_name(&p, "HDMI-A-1").x);
    assert!(db.monitors.contains_key("Twin @DP-1"));
    assert!(db.monitors.contains_key("Twin @HDMI-A-1"));
}

#[test]
fn virtual_outputs_are_ignored() {
    need_connectors!("DP-1");
    let mut db = Db::default();
    let v = mon(
        "HEADLESS-2",
        "virt",
        1920,
        1080,
        60.0,
        0,
        &["3840x2160@60.00Hz"],
    );
    let m = mon("DP-1", "Dell", 1920, 1080, 60.0, 0, &[]);
    let p = plan(&mut db, &[v, m], None);
    assert_eq!(p.desired.len(), 1);
    assert_eq!(p.desired[0].name, "DP-1");
    assert!(db.profiles.keys().all(|k| !k.contains("virt")));
}

#[test]
fn only_virtual_outputs_yields_empty_plan() {
    isolate_env();
    let mut db = Db::default();
    let v = mon("HEADLESS-2", "virt", 1920, 1080, 60.0, 0, &[]);
    let p = plan(&mut db, &[v], None);
    assert!(p.desired.is_empty());
}

#[test]
fn never_zero_active_outputs_for_new_combination() {
    need_connectors!("eDP-1", "DP-1");
    let mut db = Db::default();
    // Entradas con la interna reportada como desactivada y un externo nuevo.
    let mut i = mon("eDP-1", "Panel", 1920, 1080, 60.0, 0, &[]);
    i.disabled = true;
    let e = mon("DP-1", "Ext", 2560, 1440, 60.0, 0, &[]);
    let p = plan(&mut db, &[i.clone(), e.clone()], None);
    assert!(p.desired.iter().any(|m| !m.disabled));
    // Cuando se recolocan todos (conjunto previo vacío), ninguno queda desactivado.
    let mut db = Db::default();
    let p = plan(&mut db, &[i, e], Some(&[]));
    assert!(p.desired.iter().all(|m| !m.disabled));
}

#[test]
fn forget_removes_monitor_and_profiles() {
    need_connectors!("eDP-1", "DP-1");
    let mut db = Db::default();
    let a = mon("eDP-1", "Panel", 1920, 1080, 60.0, 0, &[]);
    let b = mon("DP-1", "Ext", 2560, 1440, 60.0, 0, &[]);
    db.remember(std::slice::from_ref(&a));
    db.remember(&[a, b]);
    assert_eq!(db.profiles.len(), 2);
    db.forget("Ext");
    assert!(!db.monitors.contains_key("Ext"));
    assert!(!db.positions.contains_key("Ext"));
    assert_eq!(db.profiles.len(), 1);
    assert!(db.monitors.contains_key("Panel"));
    db.forget("nonexistent");
}

#[test]
fn remember_disabled_monitor_keeps_previous_conf() {
    need_connectors!("DP-1");
    let mut db = Db::default();
    let mut m = mon("DP-1", "Ext", 2560, 1440, 144.0, 0, &[]);
    db.remember(&[m.clone()]);
    m.disabled = true;
    m.width = 0;
    m.height = 0;
    db.remember(&[m]);
    // La conf válida no se sobreescribe con la de un monitor desactivado.
    assert_eq!(db.monitors["Ext"].width, 2560);
    assert!(!db.profiles["Ext"]["Ext"].enabled);
}

#[test]
fn db_json_roundtrip() {
    let mut db = Db::default();
    db.monitors.insert(
        "A".into(),
        MonitorConf {
            width: 1,
            height: 2,
            refresh: 3.5,
            scale: 1.0,
            transform: 0,
            vrr: true,
        },
    );
    db.positions.insert("A".into(), Position { x: -5, y: 7 });
    let mut prof = std::collections::BTreeMap::new();
    prof.insert(
        MonitorId::from("A"),
        Placement {
            x: 1,
            y: 2,
            enabled: true,
            mirror: Some("B".into()),
            conf: db.monitors["A"].clone(),
        },
    );
    db.profiles.insert("A".into(), prof);
    let s = serde_roundtrip(&db);
    assert_eq!(s.monitors, db.monitors);
    assert_eq!(s.positions, db.positions);
    assert_eq!(s.profiles, db.profiles);
}

/// Sin serde_json disponible en los tests: se verifica a través de la API pública de Db
/// (`save`/`load`) con HOME/XDG aislados.
fn serde_roundtrip(db: &Db) -> Db {
    isolate_env();
    db.save().unwrap();
    Db::load().expect("load tras save").expect("db existe")
}

/// Regresión: al arrancar (sin estado previo) dos monitores conocidos de escritorios
/// distintos, recordados en la misma posición, quedaban superpuestos (y así se guardaba).
#[test]
fn startup_with_known_monitors_from_different_desks_does_not_overlap() {
    need_connectors!("eDP-1", "DP-1", "DP-2");
    let lap = mon("eDP-1", "Lap", 1920, 1080, 60.0, 0, &["1920x1080@60.00Hz"]);
    let a = mon("DP-1", "A", 2560, 1440, 60.0, 1920, &["2560x1440@60.00Hz"]);
    let b = mon("DP-2", "B", 2560, 1440, 60.0, 1920, &["2560x1440@60.00Hz"]);
    // B además apagado por la regla de otro escritorio.
    let mut b_off = b.clone();
    b_off.disabled = true;
    for live in [
        vec![lap.clone(), a.clone(), b.clone()],
        vec![lap.clone(), a.clone(), b_off],
    ] {
        let mut db = Db::default();
        db.remember(&[lap.clone(), a.clone()]);
        db.remember(&[lap.clone(), b.clone()]);
        let p = plan(&mut db, &live, None);
        let (pa, pb) = (by_name(&p, "DP-1"), by_name(&p, "DP-2"));
        assert!(!pb.disabled, "B debe encenderse en una combinación nueva");
        assert_eq!(by_name(&p, "eDP-1").x, 0);
        assert_eq!(pa.x, 1920, "A conserva su sitio");
        assert_eq!(pb.x, 1920 + 2560, "B a la derecha, sin solapar: {:?}", pb);
    }
}

/// Al desconectar el monitor del medio, el de la derecha se acerca (sin hueco que el
/// cursor no pueda cruzar); una pila vertical no se toca.
#[test]
fn unplugging_middle_monitor_closes_the_gap() {
    need_connectors!("eDP-1", "DP-1", "DP-3");
    let lap = mon("eDP-1", "Lap", 1920, 1080, 60.0, 0, &["1920x1080@60.00Hz"]);
    let a = mon("DP-1", "A", 2560, 1440, 60.0, 1920, &["2560x1440@60.00Hz"]);
    let c = mon("DP-3", "C", 1920, 1080, 60.0, 4480, &["1920x1080@60.00Hz"]);
    let mut db = Db::default();
    db.remember(&[lap.clone(), a.clone(), c.clone()]);
    let prev: Vec<MonitorId> = ["A", "C", "Lap"].map(MonitorId::from).to_vec();
    let p = plan(&mut db, &[lap.clone(), c.clone()], Some(&prev));
    assert_eq!(by_name(&p, "eDP-1").x, 0);
    assert_eq!(by_name(&p, "DP-3").x, 1920);

    // Pila vertical: el de arriba comparte columna, no hay hueco en X.
    let mut top = mon("DP-1", "Top", 1920, 1080, 60.0, 0, &["1920x1080@60.00Hz"]);
    top.y = -1080;
    let mut db = Db::default();
    db.remember(&[lap.clone(), top.clone()]);
    let p = plan(
        &mut db,
        &[lap.clone(), top.clone()],
        Some(&["Lap".into(), "Top".into()]),
    );
    assert_eq!((by_name(&p, "DP-1").x, by_name(&p, "DP-1").y), (0, -1080));
}
