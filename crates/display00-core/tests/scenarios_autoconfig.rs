//! Escenarios de autoconfiguración: secuencias de `plan` / `remember` como las vería el
//! daemon al conectar, desconectar y mover monitores.
mod common;
use common::{isolate_env, mon};
use display00_core::Monitor;
use display00_core::profiles::*;

const EXT_MODES: &[&str] = &[
    "1920x1080@60.00Hz",
    "1920x1080@119.98Hz",
    "2560x1440@144.00Hz",
    "2560x1440@59.95Hz",
    "1280x720@60.00Hz",
];
const LAP_MODES: &[&str] = &["1920x1200@60.00Hz", "1920x1200@165.00Hz"];

fn laptop() -> Monitor {
    mon("eDP-1", "Laptop Panel", 1920, 1200, 165.0, 0, LAP_MODES)
}
/// Recién conectado: sin modo activo.
fn fresh(name: &str, desc: &str) -> Monitor {
    mon(name, desc, 0, 0, 0.0, 0, EXT_MODES)
}
fn find<'a>(p: &'a Plan, n: &str) -> &'a Monitor {
    p.desired.iter().find(|m| m.name == n).unwrap()
}
fn ids(ms: &[Monitor]) -> Vec<MonitorId> {
    physical(ms).into_iter().map(|(i, _)| i).collect()
}

/// Plan -> aplicar (el "vivo" pasa a ser lo deseado) -> volver a planificar: debe ser estable.
fn assert_stable(db: &mut Db, desired: &[Monitor]) {
    let p = plan(db, desired, None);
    assert!(p.from_profile, "el segundo plan debe salir del perfil");
    for m in desired {
        assert!(
            same(find(&p, &m.name), m),
            "{} cambia en el 2º plan",
            m.name
        );
    }
}

#[test]
fn full_plug_unplug_replug_move_cycle() {
    isolate_env();
    let mut db = Db::default();
    let lap = vec![laptop()];
    db.remember(&lap);

    // 1. Se enchufa un monitor desconocido.
    let connected = vec![laptop(), fresh("DP-1", "Dell Unknown")];
    let prev = ids(&lap);
    let p = plan(&mut db, &connected, Some(&prev));
    assert!(!p.from_profile);
    assert_eq!(p.new_monitors, vec!["Dell Unknown".to_string()]);
    let ext = find(&p, "DP-1");
    assert_eq!((ext.width, ext.height), (2560, 1440));
    assert_eq!(ext.refresh_rate, 144.0, "mejor modo");
    assert_eq!(ext.x, 1920, "a la derecha del portátil");
    assert!(!ext.disabled);
    assert_eq!(find(&p, "eDP-1").x, 0);
    // Recordado: el plan siguiente es del perfil y estable.
    let live = p.desired.clone();
    assert_stable(&mut db, &live);

    // 2. Se desenchufa: vuelve el perfil del portátil solo.
    let prev = ids(&connected);
    let p = plan(&mut db, &lap, Some(&prev));
    assert!(p.from_profile);
    assert_eq!(p.desired.len(), 1);
    assert_eq!(p.desired[0].x, 0);

    // 3. Se vuelve a enchufar: perfil restaurado, sin monitores "nuevos".
    let p = plan(&mut db, &connected, Some(&ids(&lap)));
    assert!(p.from_profile);
    assert!(p.new_monitors.is_empty());
    assert_eq!(find(&p, "DP-1").x, 1920);
    assert_eq!(find(&p, "DP-1").refresh_rate, 144.0);

    // 4. El usuario mueve el monitor a la izquierda y confirma.
    let mut moved = p.desired.clone();
    moved.iter_mut().find(|m| m.name == "DP-1").unwrap().x = -2560;
    db.remember(&moved);

    // 5. Desenchufar y volver a enchufar restaura la posición movida.
    let p = plan(&mut db, &lap, Some(&ids(&connected)));
    assert!(p.from_profile);
    let p = plan(&mut db, &connected, Some(&ids(&lap)));
    assert!(p.from_profile);
    assert_eq!(find(&p, "DP-1").x, -2560);
    assert_eq!(find(&p, "eDP-1").x, 0);
    assert_stable(&mut db, &p.desired.clone());
}

#[test]
fn moved_position_survives_a_new_combination() {
    // La posición recordada de un monitor se reutiliza en una combinación nueva si no solapa.
    isolate_env();
    let mut db = Db::default();
    let mut ext = mon("DP-1", "Dell A", 2560, 1440, 144.0, -2560, EXT_MODES);
    ext.focused = false;
    db.remember(&[laptop(), ext.clone()]);
    // Con un tercer monitor la combinación es nueva.
    let third = fresh("HDMI-A-1", "TV C");
    let live = vec![
        laptop(),
        mon("DP-1", "Dell A", 2560, 1440, 144.0, -2560, EXT_MODES),
        third,
    ];
    let p = plan(&mut db, &live, Some(&ids(&live[..2])));
    assert!(!p.from_profile);
    assert_eq!(find(&p, "DP-1").x, -2560, "no debe perder su sitio");
    assert_eq!(find(&p, "eDP-1").x, 0);
    let tv = find(&p, "HDMI-A-1");
    assert!(
        tv.x >= 1920 || tv.x + tv.width as i32 <= -2560,
        "solapa: {}",
        tv.x
    );
}

#[test]
fn new_monitor_never_overlaps_existing() {
    isolate_env();
    let mut db = Db::default();
    let lap = vec![laptop()];
    db.remember(&lap);
    let connected = vec![laptop(), fresh("DP-1", "A"), fresh("DP-2", "B")];
    let p = plan(&mut db, &connected, Some(&ids(&lap)));
    let xs: Vec<(i32, i32)> = p.desired.iter().map(|m| (m.x, m.width as i32)).collect();
    for (i, a) in p.desired.iter().enumerate() {
        for b in &p.desired[i + 1..] {
            let (aw, bw) = (a.width as i32, b.width as i32);
            assert!(a.x + aw <= b.x || b.x + bw <= a.x, "solape: {xs:?}");
        }
    }
}

#[test]
fn two_identical_monitors_without_serial_are_told_apart_by_port() {
    isolate_env();
    let a = mon("DP-1", "Dell Same", 2560, 1440, 144.0, 0, EXT_MODES);
    let b = mon("DP-2", "Dell Same", 2560, 1440, 144.0, 2560, EXT_MODES);
    let both = vec![a.clone(), b.clone()];
    let phys = ids(&both);
    assert_eq!(phys.len(), 2);
    assert_ne!(phys[0], phys[1]);
    assert!(phys[0].as_str().contains("DP-1") && phys[1].as_str().contains("DP-2"));

    let mut db = Db::default();
    db.remember(&both);
    // Cada uno recuerda su configuración propia.
    let mut a2 = a.clone();
    a2.scale = 1.5;
    let both2 = vec![a2, b.clone()];
    db.remember(&both2);
    let live = vec![
        mon("DP-1", "Dell Same", 2560, 1440, 144.0, 0, EXT_MODES),
        mon("DP-2", "Dell Same", 2560, 1440, 144.0, 2560, EXT_MODES),
    ];
    let p = plan(&mut db, &live, None);
    assert!(p.from_profile);
    assert_eq!(find(&p, "DP-1").scale, 1.5);
    assert_eq!(find(&p, "DP-2").scale, 1.0);
    assert_eq!(find(&p, "DP-1").x, 0);
    assert_eq!(find(&p, "DP-2").x, 2560);
}

#[test]
fn refresh_119_98_vs_remembered_120_causes_no_reapply() {
    isolate_env();
    let mut db = Db::default();
    let remembered = mon("HDMI-A-1", "AOC TV", 1920, 1080, 120.0, 0, EXT_MODES);
    db.remember(&[remembered]);
    let live = vec![mon("HDMI-A-1", "AOC TV", 1920, 1080, 119.98, 0, EXT_MODES)];
    let p = plan(&mut db, &live, None);
    assert!(p.from_profile);
    assert!(
        same(&p.desired[0], &live[0]),
        "no debe reaplicar por 0,02 Hz"
    );
    // Y la inversa.
    let mut db = Db::default();
    db.remember(&live);
    let p = plan(
        &mut db,
        &[mon("HDMI-A-1", "AOC TV", 1920, 1080, 120.0, 0, EXT_MODES)],
        None,
    );
    assert!(same(
        &p.desired[0],
        &mon("HDMI-A-1", "AOC TV", 1920, 1080, 120.0, 0, EXT_MODES)
    ));
}

#[test]
fn vrr_mismatch_is_applied_once_then_converges() {
    isolate_env();
    let mut db = Db::default();
    let mut want = mon("DP-1", "Dell A", 2560, 1440, 144.0, 0, EXT_MODES);
    want.vrr = true;
    db.remember(&[want]);
    let live = vec![mon("DP-1", "Dell A", 2560, 1440, 144.0, 0, EXT_MODES)]; // vrr false
    let p = plan(&mut db, &live, None);
    assert!(p.desired[0].vrr);
    assert!(!same(&p.desired[0], &live[0]), "hay que reaplicar");
    // Tras aplicar, el estado vivo coincide: sin más cambios (sin bucle).
    let applied = p.desired.clone();
    let p2 = plan(&mut db, &applied, None);
    assert!(same(&p2.desired[0], &applied[0]));
    assert!(p2.desired[0].vrr);
}

#[test]
fn disabled_monitor_in_profile_stays_disabled_and_keeps_conf() {
    isolate_env();
    let mut db = Db::default();
    let a = mon("DP-1", "Dell A", 2560, 1440, 144.0, 0, EXT_MODES);
    let b = mon("DP-2", "Dell B", 1920, 1080, 60.0, 2560, EXT_MODES);
    db.remember(&[a.clone(), b.clone()]);
    let mut b_off = b.clone();
    b_off.disabled = true;
    db.remember(&[a.clone(), b_off.clone()]);

    let live = vec![a.clone(), b.clone()];
    let p = plan(&mut db, &live, None);
    assert!(p.from_profile);
    assert!(find(&p, "DP-2").disabled);
    assert!(!find(&p, "DP-1").disabled);
    // Desactivado: `same` ignora el resto de campos.
    assert!(same(find(&p, "DP-2"), &b_off));
    // Su conf (1080p@60) sigue recordada para cuando se reactive.
    assert_eq!(db.monitors["Dell B"].width, 1920);
    // Ni un disabled sin modo borra su configuración previa.
    let mut off_nomode = b_off.clone();
    (off_nomode.width, off_nomode.height) = (0, 0);
    db.remember(&[a, off_nomode]);
    assert_eq!(db.monitors["Dell B"].width, 1920);
}

#[test]
fn mirror_in_profile_is_restored_by_edid_even_if_connector_changes() {
    isolate_env();
    let mut db = Db::default();
    let a = mon("DP-1", "Dell A", 2560, 1440, 144.0, 0, EXT_MODES);
    let mut b = mon("HDMI-A-1", "TV B", 1920, 1080, 60.0, 0, EXT_MODES);
    b.mirror = Some("DP-1".into());
    db.remember(&[a, b]);

    // El origen vuelve en otro conector.
    let a2 = mon("DP-3", "Dell A", 2560, 1440, 144.0, 0, EXT_MODES);
    let b2 = mon("HDMI-A-1", "TV B", 1920, 1080, 60.0, 0, EXT_MODES);
    let p = plan(&mut db, &[a2, b2], None);
    assert!(p.from_profile);
    assert_eq!(find(&p, "HDMI-A-1").mirror.as_deref(), Some("DP-3"));
    assert_eq!(find(&p, "DP-3").mirror, None);
}

#[test]
fn mirror_with_missing_target_degrades_to_no_mirror() {
    isolate_env();
    let json = serde_json::json!({
        "monitors": {},
        "positions": {},
        "profiles": {
            "Dell A + TV B": {
                "Dell A": {"x":0,"y":0,"enabled":true,"width":2560,"height":1440,"refresh":144.0,"scale":1.0,"transform":0,"vrr":false},
                "TV B": {"x":0,"y":0,"enabled":true,"mirror":"Ghost Monitor","width":1920,"height":1080,"refresh":60.0,"scale":1.0,"transform":0,"vrr":false}
            }
        }
    });
    let mut db: Db = serde_json::from_value(json).unwrap();
    let live = vec![
        mon("DP-1", "Dell A", 2560, 1440, 144.0, 0, EXT_MODES),
        mon("HDMI-A-1", "TV B", 1920, 1080, 60.0, 0, EXT_MODES),
    ];
    let p = plan(&mut db, &live, None);
    assert!(p.from_profile);
    assert_eq!(
        find(&p, "HDMI-A-1").mirror,
        None,
        "espejo de un monitor ausente"
    );
}

#[test]
fn mirror_roundtrip_is_stable() {
    isolate_env();
    let mut db = Db::default();
    let a = mon("DP-1", "Dell A", 2560, 1440, 144.0, 0, EXT_MODES);
    let mut b = mon("HDMI-A-1", "TV B", 1920, 1080, 60.0, 0, EXT_MODES);
    b.mirror = Some("DP-1".into());
    let live = vec![a, b];
    db.remember(&live);
    assert_stable(&mut db, &live);
}

#[test]
fn transform_and_fractional_scale_roundtrip_through_profile() {
    isolate_env();
    for scale in [1.25, 1.5, 1.0 + 1.0 / 3.0] {
        let mut db = Db::default();
        let mut m = mon("DP-1", "Dell A", 2560, 1440, 144.0, -1440, EXT_MODES);
        m.scale = scale;
        m.transform = 1;
        let live = vec![m];
        db.remember(&live);
        assert_stable(&mut db, &live);
    }
}

#[test]
fn unknown_monitor_with_empty_mode_list_does_not_panic() {
    isolate_env();
    let mut db = Db::default();
    let live = vec![laptop(), mon("DP-1", "Odd", 0, 0, 0.0, 0, &[])];
    let p = plan(&mut db, &live, Some(&ids(&live[..1])));
    assert_eq!(p.desired.len(), 2);
    // Un monitor sin modo no debe memorizarse con 0x0 como configuración válida.
    assert!(!db.monitors.contains_key("Odd"));
}

#[test]
fn virtual_outputs_are_ignored_by_plan() {
    isolate_env();
    let mut db = Db::default();
    let live = vec![laptop(), mon("HEADLESS-1", "", 1920, 1080, 60.0, 0, &[])];
    let p = plan(&mut db, &live, None);
    assert_eq!(p.desired.len(), 1);
}

#[test]
fn forget_removes_monitor_everywhere() {
    isolate_env();
    let mut db = Db::default();
    let live = vec![
        laptop(),
        mon("DP-1", "Dell A", 2560, 1440, 144.0, 1920, EXT_MODES),
    ];
    db.remember(&live);
    db.remember(&live[..1]);
    db.forget("Dell A");
    assert!(!db.monitors.contains_key("Dell A"));
    assert!(!db.positions.contains_key("Dell A"));
    assert!(db.profiles.keys().all(|k| !k.contains("Dell A")));
    assert!(db.profiles.contains_key("Laptop Panel"));
}
