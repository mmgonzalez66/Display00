//! Invariante "Hyprland nunca se queda sin pantalla": sobre combinaciones generadas de
//! monitores (sin dependencias externas: PRNG propio y determinista) se comprueba que el
//! estado deseado (`plan`), lo que se guardaría en disco (`render_file`) y las decisiones
//! del modo tapa (`decide_timed`, simulado) dejan siempre al menos una salida activa.
//!
//! Definición de "pantalla visible": salida física activa que no duplica a otra.
//! (Con la tapa cerrada y sin externo la interna queda activa con DPMS apagado a propósito:
//! "activa" es el requisito, el DPMS solo se exige con la tapa abierta.)
mod common;
use common::{isolate_env, mon};
use display00_core::Monitor;
use display00_core::clamshell::{Action, Action::*, GRACE, Input, Timing, decide_timed};
use display00_core::config::{render_file, to_conf, to_lua};
use display00_core::lid::Lid;
use display00_core::profiles::*;
use std::collections::BTreeMap;
use std::time::Duration;

// ---------------------------------------------------------------------------
// PRNG y generadores
// ---------------------------------------------------------------------------

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.next() % 100 < pct
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
}

const INTERNALS: &[&str] = &["eDP-1", "LVDS-1", "DSI-1", "eDP-2"];
const EXTERNALS: &[&str] = &["HDMI-A-1", "DP-1", "DP-1-1", "DP-2", "DP-3"];
const DESCS: &[&str] = &[
    "",
    "Dell Inc. DELL U2720Q ABC123",
    "LG Electronics LG TV SSCR2 0x01010101",
    "AU Optronics 0x573D",
    "Same Brand 24 0x0000",
    "Chimei \"Quote\" 15,6",
    "Dock, with comma; semicolon",
    "Ünïcödé Mönitor \\ barra",
];
const MODESETS: &[&[&str]] = &[
    &[],
    &["1920x1080@60.00Hz"],
    &[
        "1920x1080@60.00Hz",
        "2560x1440@144.00Hz",
        "3840x2160@59.94Hz",
    ],
    &["garbage", "0x0@0.00Hz", "1920x1080@60.00Hz"],
    &["1920x1200@165.00Hz", "1920x1200@60.00Hz"],
    &["3840x2160@30.00Hz", "1280x720@60.00Hz", "1280x720@50.00Hz"],
];
const SCALES: &[f64] = &[1.0, 1.25, 1.5, 2.0, 0.5, 3.0, 1.0, 1.0];
const XS: &[i32] = &[0, 0, 1920, -1920, -5, 100_000, 7];

fn gen_set(r: &mut Rng) -> Vec<Monitor> {
    let total = 1 + r.below(4);
    let mut names: Vec<&str> = Vec::new();
    if r.chance(50) {
        names.push(r.pick(INTERNALS));
    }
    while names.len() < total {
        let n = *r.pick(EXTERNALS);
        if !names.contains(&n) {
            names.push(n);
        }
    }
    let mut v: Vec<Monitor> = names
        .iter()
        .map(|n| {
            let desc = r.pick(DESCS);
            let modes = *r.pick(MODESETS);
            let (w, h, hz) = if r.chance(15) {
                (0, 0, 0.0)
            } else {
                *r.pick(&[
                    (1920, 1080, 60.0),
                    (2560, 1440, 144.0),
                    (3840, 2160, 59.94),
                    (1920, 1200, 165.0),
                    (1366, 768, 60.0),
                ])
            };
            let mut m = mon(n, desc, w, h, hz, *r.pick(XS), modes);
            m.y = *r.pick(&[0, 0, -300, 50]);
            m.scale = *r.pick(SCALES);
            m.transform = r.below(8) as u8;
            m.vrr = r.chance(20);
            m.disabled = r.chance(20);
            m
        })
        .collect();
    sanitize(&mut v, r);
    v
}

/// Deja el estado "vivo" en algo que Hyprland podría tener realmente: al menos una pantalla
/// visible y espejos con origen activo que no duplique a su vez.
fn sanitize(v: &mut [Monitor], r: &mut Rng) {
    v[0].disabled = false;
    v[0].mirror = None;
    for i in 1..v.len() {
        if r.chance(15) && !v[i].disabled {
            let j = r.below(v.len());
            v[i].mirror = Some(v[j].name.clone());
        }
    }
    let snapshot: Vec<Monitor> = v.to_vec();
    for m in v.iter_mut() {
        if let Some(src) = m.mirror.clone() {
            let ok = snapshot
                .iter()
                .find(|o| o.name == src)
                .is_some_and(|o| o.name != m.name && !o.disabled && o.mirror.is_none());
            if !ok {
                m.mirror = None;
            }
        }
    }
}

fn visible_count(ms: &[Monitor]) -> usize {
    ms.iter()
        .filter(|m| !m.is_virtual() && !m.disabled && m.mirror.is_none())
        .count()
}

fn mirrors_valid(ms: &[Monitor]) -> Result<(), String> {
    for m in ms.iter().filter(|m| !m.disabled) {
        if let Some(src) = &m.mirror {
            let Some(o) = ms.iter().find(|o| &o.name == src) else {
                return Err(format!("{} duplica a {src}, que no existe", m.name));
            };
            if o.name == m.name {
                return Err(format!("{} se duplica a sí mismo", m.name));
            }
            if o.disabled {
                return Err(format!("{} duplica a {src}, desactivado", m.name));
            }
            if o.mirror.is_some() {
                return Err(format!("{} duplica a {src}, que a su vez duplica", m.name));
            }
        }
    }
    Ok(())
}

/// Reglas activas (no `disable`) del fichero generado, en los dos dialectos.
fn active_rules(ms: &[Monitor]) -> (usize, usize) {
    let lua = render_file(ms, "", true);
    let conf = render_file(ms, "", false);
    let l = lua.matches("hl.monitor(").count() - lua.matches("disabled = true").count();
    let c = conf
        .lines()
        .filter(|l| l.starts_with("monitor=") && !l.ends_with(",disable"))
        .count();
    (l, c)
}

fn check_desired(label: &str, set: &[Monitor], desired: &[Monitor]) {
    assert!(
        visible_count(desired) >= 1,
        "{label}: el estado deseado deja 0 pantallas visibles\nentrada: {set:#?}\ndeseado: {desired:#?}"
    );
    if let Err(e) = mirrors_valid(desired) {
        panic!("{label}: espejo inválido: {e}\nentrada: {set:#?}\ndeseado: {desired:#?}");
    }
    let (l, c) = active_rules(desired);
    assert!(
        l >= 1 && c >= 1,
        "{label}: el fichero generado no activa ninguna salida (lua={l}, conf={c})"
    );
}

// ---------------------------------------------------------------------------
// plan: combinaciones generadas
// ---------------------------------------------------------------------------

#[test]
fn plan_never_leaves_zero_outputs_generated_sets() {
    isolate_env();
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    for case in 0..4000 {
        let live = gen_set(&mut r);
        let other = gen_set_same_names(&mut r, &live);
        let ids: Vec<MonitorId> = physical(&live).into_iter().map(|(i, _)| i).collect();
        let previous_variants: [Option<&[MonitorId]>; 3] = [None, Some(&ids), Some(&[])];
        for (vi, mut db) in dbs(&live, &other).into_iter().enumerate() {
            for prev in previous_variants {
                let p = plan(&mut db, &live, prev);
                check_desired(&format!("caso {case} variante {vi}"), &live, &p.desired);
                assert_eq!(p.desired.len(), physical(&live).len());
            }
        }
    }
}

/// Otro estado "vivo" con los mismos monitores (posiciones/escalas/flags distintos).
fn gen_set_same_names(r: &mut Rng, base: &[Monitor]) -> Vec<Monitor> {
    let mut v: Vec<Monitor> = base.to_vec();
    for m in v.iter_mut() {
        m.x = *r.pick(XS);
        m.y = *r.pick(&[0, -300, 50]);
        m.scale = *r.pick(SCALES);
        m.transform = r.below(8) as u8;
        m.disabled = r.chance(30);
        m.mirror = None;
    }
    sanitize(&mut v, r);
    v
}

fn dbs(live: &[Monitor], other: &[Monitor]) -> Vec<Db> {
    let mut a = Db::default();
    a.remember(live);
    let mut b = Db::default();
    b.remember(other);
    vec![Db::default(), a, b, Db::seed(live)]
}

#[test]
fn plan_is_idempotent_for_generated_sets() {
    isolate_env();
    let mut r = Rng(0xDEAD_BEEF_1234_5678);
    for case in 0..1500 {
        let live = gen_set(&mut r);
        let mut db = Db::default();
        let first = plan(&mut db, &live, None);
        let second = plan(&mut db, &first.desired, None);
        assert!(
            second.from_profile,
            "caso {case}: el segundo plan debe ser del perfil"
        );
        for (a, b) in first.desired.iter().zip(&second.desired) {
            assert!(
                same(a, b),
                "caso {case}: {} cambia entre planes\n{a:?}\n{b:?}",
                a.name
            );
        }
    }
}

// ---------------------------------------------------------------------------
// plan: perfiles guardados hostiles (deterministas, uno por caso)
// ---------------------------------------------------------------------------

fn laptop_plus_ext() -> Vec<Monitor> {
    let modes = &["1920x1080@60.00Hz", "2560x1440@144.00Hz"];
    vec![
        mon(
            "eDP-1",
            "Laptop Panel",
            1920,
            1200,
            60.0,
            0,
            &["1920x1200@60.00Hz"],
        ),
        mon("DP-1", "Dell External", 2560, 1440, 144.0, 1920, modes),
    ]
}

fn hostile(set: &[Monitor], edit: impl FnOnce(&mut BTreeMap<MonitorId, Placement>)) -> Db {
    let mut db = Db::default();
    db.remember(set);
    let k = key(&physical(set));
    edit(db.profiles.get_mut(&k).unwrap());
    db
}

fn assert_safe(label: &str, set: &[Monitor], db: &mut Db) -> Plan {
    let p = plan(db, set, None);
    check_desired(label, set, &p.desired);
    p
}

#[test]
fn saved_profile_disabling_everything_still_has_an_output() {
    isolate_env();
    let set = laptop_plus_ext();
    let mut db = hostile(&set, |p| p.values_mut().for_each(|x| x.enabled = false));
    assert_safe("perfil con todo desactivado", &set, &mut db);
}

#[test]
fn saved_profile_disabling_the_only_monitor_still_has_an_output() {
    isolate_env();
    let set = vec![mon(
        "HDMI-A-1",
        "TV",
        1920,
        1080,
        60.0,
        0,
        &["1920x1080@60.00Hz"],
    )];
    let mut db = hostile(&set, |p| p.values_mut().for_each(|x| x.enabled = false));
    assert_safe("único monitor desactivado en el perfil", &set, &mut db);
}

#[test]
fn saved_profile_with_circular_mirrors_still_has_a_visible_output() {
    isolate_env();
    let set = laptop_plus_ext();
    let mut db = hostile(&set, |p| {
        p.get_mut("Laptop Panel").unwrap().mirror = Some("Dell External".into());
        p.get_mut("Dell External").unwrap().mirror = Some("Laptop Panel".into());
    });
    assert_safe("espejos circulares", &set, &mut db);
}

#[test]
fn saved_profile_with_self_mirror_still_has_a_visible_output() {
    isolate_env();
    let set = laptop_plus_ext();
    let mut db = hostile(&set, |p| {
        p.get_mut("Dell External").unwrap().mirror = Some("Dell External".into());
        p.get_mut("Laptop Panel").unwrap().enabled = false;
    });
    assert_safe("espejo de sí mismo", &set, &mut db);
}

#[test]
fn saved_profile_mirroring_a_disabled_output_still_has_a_visible_output() {
    isolate_env();
    let set = laptop_plus_ext();
    let mut db = hostile(&set, |p| {
        p.get_mut("Laptop Panel").unwrap().enabled = false;
        p.get_mut("Dell External").unwrap().mirror = Some("Laptop Panel".into());
    });
    assert_safe("espejo de una salida desactivada", &set, &mut db);
}

#[test]
fn saved_profile_mirroring_an_unknown_source_is_a_normal_output() {
    isolate_env();
    let set = laptop_plus_ext();
    let mut db = hostile(&set, |p| {
        p.get_mut("Dell External").unwrap().mirror = Some("Monitor Que No Existe".into());
    });
    let p = assert_safe("origen del espejo desconocido", &set, &mut db);
    assert!(p.desired.iter().all(|m| m.mirror.is_none()));
}

#[test]
fn saved_profile_with_negative_and_overlapping_positions_keeps_everything_active() {
    isolate_env();
    let set = laptop_plus_ext();
    let mut db = hostile(&set, |p| {
        let a = p.get_mut("Laptop Panel").unwrap();
        (a.x, a.y) = (-5000, -3000);
        let b = p.get_mut("Dell External").unwrap();
        (b.x, b.y) = (-5000, -3000);
    });
    let p = assert_safe("posiciones negativas solapadas", &set, &mut db);
    assert!(p.desired.iter().all(|m| !m.disabled));
    assert_eq!((p.desired[0].x, p.desired[0].y), (-5000, -3000));
    let lua = render_file(&p.desired, "", true);
    assert!(lua.contains("position = \"-5000x-3000\""), "{lua}");
    let conf = render_file(&p.desired, "", false);
    assert!(conf.contains(",-5000x-3000,"), "{conf}");
}

#[test]
fn saved_profile_with_weird_scales_does_not_panic_and_renders_sane_numbers() {
    isolate_env();
    for scale in [0.0, -1.0, 0.01, 1e9, f64::NAN, 1.3333333] {
        let set = laptop_plus_ext();
        let mut db = hostile(&set, |p| {
            p.values_mut().for_each(|x| x.conf.scale = scale);
        });
        let p = assert_safe(&format!("escala {scale}"), &set, &mut db);
        let lua = to_lua(&p.desired);
        let conf = to_conf(&p.desired);
        for out in [&lua, &conf] {
            assert!(
                !out.contains("NaN") && !out.contains("inf"),
                "escala {scale}: {out}"
            );
        }
    }
}

#[test]
fn saved_profile_with_infinite_scale_renders_sane_number() {
    isolate_env();
    let set = laptop_plus_ext();
    let mut db = hostile(&set, |p| {
        p.values_mut().for_each(|x| x.conf.scale = f64::INFINITY)
    });
    let p = assert_safe("escala inf", &set, &mut db);
    let lua = to_lua(&p.desired);
    assert!(!lua.contains("inf"), "{lua}");
}

#[test]
fn saved_profile_with_nonexistent_mode_keeps_output_active() {
    isolate_env();
    let set = laptop_plus_ext();
    let mut db = hostile(&set, |p| {
        let c = &mut p.get_mut("Dell External").unwrap().conf;
        (c.width, c.height, c.refresh) = (12345, 1, 9999.0);
    });
    let p = assert_safe("modo inexistente", &set, &mut db);
    // Un modo guardado que el monitor ya no ofrece no debe llegar tal cual a Hyprland.
    let ext = p.desired.iter().find(|m| m.name == "DP-1").unwrap();
    let offered = ext
        .available_modes
        .iter()
        .any(|s| s.starts_with("12345x1@"));
    assert!(
        offered || (ext.width, ext.height) != (12345, 1),
        "se pediría el modo inexistente 12345x1@9999 a Hyprland"
    );
}

#[test]
fn saved_profile_with_zero_size_conf_is_ignored_not_applied() {
    isolate_env();
    let set = laptop_plus_ext();
    let mut db = hostile(&set, |p| {
        p.values_mut()
            .for_each(|x| (x.conf.width, x.conf.height) = (0, 0));
    });
    let p = assert_safe("conf 0x0", &set, &mut db);
    assert!(p.desired.iter().all(|m| m.width > 0 && m.height > 0));
}

#[test]
fn only_virtual_outputs_yield_empty_plan_without_panic() {
    isolate_env();
    let set = vec![
        mon("HEADLESS-1", "", 1920, 1080, 60.0, 0, &[]),
        mon("FALLBACK", "", 1920, 1080, 60.0, 0, &[]),
    ];
    let mut db = Db::default();
    let p = plan(&mut db, &set, None);
    assert!(p.desired.is_empty());
    assert!(render_file(&p.desired, "", true).starts_with("-- Generado"));
}

// ---------------------------------------------------------------------------
// Modo tapa: simulación con eventos aleatorios (decide_timed)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct W {
    lid: Lid,
    ext: bool,
    idis: bool,
    dpms_on: bool,
    by_us: bool,
    dpms_by_us: bool,
    lid_changed: bool,
    absent: Duration,
    stable: Duration,
    lock_pending: bool,
    /// Tiempo seguido sin ninguna salida activa.
    zero_for: Duration,
    worst_zero: Duration,
}

impl W {
    fn new(lid: Lid, ext: bool) -> Self {
        W {
            lid,
            ext,
            idis: false,
            dpms_on: true,
            by_us: false,
            dpms_by_us: false,
            lid_changed: false,
            absent: Duration::ZERO,
            stable: Duration::from_secs(60),
            lock_pending: false,
            zero_for: Duration::ZERO,
            worst_zero: Duration::ZERO,
        }
    }
    fn active_outputs(&self) -> usize {
        usize::from(self.ext) + usize::from(!self.idis)
    }
    fn tick(&mut self, dt: Duration) -> Vec<Action> {
        if self.ext {
            self.absent = Duration::ZERO;
        } else {
            self.absent += dt;
        }
        self.stable += dt;
        let i = Input {
            lid: self.lid,
            lid_changed: self.lid_changed,
            external_active: self.ext,
            internal_disabled: self.idis,
            internal_dpms_on: self.dpms_on,
            disabled_by_us: self.by_us,
            dpms_off_by_us: self.dpms_by_us,
        };
        let t = Timing {
            external_absent: self.absent,
            stable_for: self.stable,
            lock_pending: self.lock_pending,
        };
        let acts = decide_timed(&i, &t);
        self.lid_changed = false;
        for a in &acts {
            match a {
                Disable => {
                    assert!(
                        self.ext && self.lid == Lid::Closed,
                        "Disable sin externo/con tapa abierta: {self:?}"
                    );
                    self.idis = true;
                    self.by_us = true;
                    self.stable = Duration::ZERO;
                }
                Enable => {
                    self.idis = false;
                    self.dpms_on = true; // salida recién creada
                    self.stable = Duration::ZERO;
                }
                DpmsOff => {
                    self.dpms_on = false;
                    self.dpms_by_us = true;
                }
                DpmsOn => {
                    self.dpms_on = true;
                    self.dpms_by_us = false;
                }
                Lock => self.lock_pending = false,
            }
        }
        if self.active_outputs() == 0 {
            self.zero_for += dt;
            self.worst_zero = self.worst_zero.max(self.zero_for);
        } else {
            self.zero_for = Duration::ZERO;
        }
        acts
    }
    fn settle(&mut self) {
        for _ in 0..8 {
            self.tick(Duration::from_secs(1));
        }
    }
    fn close(&mut self) {
        self.lid = Lid::Closed;
        self.lid_changed = true;
    }
    fn open(&mut self) {
        self.lid = Lid::Open;
        self.lid_changed = true;
    }
    /// Hyprland reiniciado: todas las salidas vuelven con la config del fichero (la interna
    /// activa y encendida), pero el estado persistido del daemon (`by_us`) sigue como estaba.
    fn hyprland_restart(&mut self) {
        self.idis = false;
        self.dpms_on = true;
        self.stable = Duration::ZERO;
    }
    /// Daemon reiniciado: pierde lo que solo tenía en memoria.
    fn daemon_restart(&mut self) {
        self.absent = Duration::ZERO;
        self.stable = Duration::ZERO;
        self.lock_pending = false;
        self.lid_changed = false;
        // El periodo de gracia es por ejecución del daemon: la cuenta de "sin salidas" empieza de nuevo.
        self.zero_for = Duration::ZERO;
    }
}

#[test]
fn clamshell_random_event_sequences_never_leave_no_output() {
    let mut r = Rng(0x0123_4567_89AB_CDEF);
    for seq in 0..3000 {
        let mut w = W::new(
            if r.chance(50) { Lid::Open } else { Lid::Closed },
            r.chance(50),
        );
        // Daemon arrancando con estado persistido arbitrario (incluso obsoleto).
        w.by_us = r.chance(40);
        w.dpms_by_us = r.chance(30);
        let mut log = vec![format!("inicio {w:?}")];
        for _ in 0..30 {
            let ev = r.below(8);
            log.push(format!("ev {ev}"));
            match ev {
                0 => w.close(),
                1 => w.open(),
                2 if !w.ext => {
                    w.ext = true;
                }
                3 if w.ext => {
                    w.ext = false;
                }
                4 => w.hyprland_restart(),
                5 => w.daemon_restart(),
                _ => {}
            }
            let dt = Duration::from_millis(100 + r.below(2500) as u64);
            w.tick(dt);
            // Con la tapa cerrada y sin externo, `Enable` ocurre tras GRACE; nunca más.
            assert!(
                w.worst_zero <= GRACE + Duration::from_millis(2600),
                "secuencia {seq}: {:?} sin ninguna salida activa\n{log:#?}\n{w:?}",
                w.worst_zero
            );
        }
        // Reposo: el estado final cumple la tabla del modo tapa.
        w.settle();
        assert!(
            w.active_outputs() >= 1,
            "secuencia {seq}: estado final sin salidas\n{log:#?}\n{w:?}"
        );
        match (w.lid, w.ext) {
            (Lid::Open, _) => {
                assert!(
                    !w.idis,
                    "secuencia {seq}: tapa abierta y interna desactivada\n{log:#?}\n{w:?}"
                );
                assert!(
                    w.dpms_on || !w.dpms_by_us,
                    "secuencia {seq}: DPMS apagado por nosotros con tapa abierta\n{log:#?}\n{w:?}"
                );
            }
            (Lid::Closed, true) => assert!(
                w.idis,
                "secuencia {seq}: tapa cerrada con externo y interna activa\n{log:#?}\n{w:?}"
            ),
            (Lid::Closed, false) => assert!(
                !w.idis,
                "secuencia {seq}: tapa cerrada sin externo y interna desactivada\n{log:#?}\n{w:?}"
            ),
        }
    }
}

#[test]
fn unplugging_external_with_lid_closed_reenables_internal_after_grace() {
    let mut w = W::new(Lid::Open, true);
    w.close();
    assert_eq!(w.tick(Duration::from_secs(1)), vec![Disable]);
    assert!(w.idis);
    w.ext = false;
    // Dentro del periodo de gracia no se toca nada (anti-parpadeo)...
    assert!(w.tick(Duration::from_secs(1)).is_empty());
    assert!(w.idis);
    // ...y al vencer se reactiva (apagada por DPMS: la tapa sigue cerrada).
    let acts = w.tick(GRACE);
    assert_eq!(acts, vec![Enable, DpmsOff]);
    assert!(!w.idis && !w.dpms_on);
    assert!(w.worst_zero <= GRACE + Duration::from_secs(2));
}

#[test]
fn quick_replug_inside_grace_does_not_touch_internal() {
    let mut w = W::new(Lid::Open, true);
    w.close();
    w.tick(Duration::from_secs(1));
    w.ext = false;
    assert!(w.tick(Duration::from_secs(1)).is_empty());
    w.ext = true;
    for _ in 0..10 {
        assert!(w.tick(Duration::from_secs(1)).is_empty());
    }
    assert!(w.idis);
}

#[test]
fn stale_disabled_by_us_after_daemon_restart_reenables_internal() {
    // El daemon murió con la interna desactivada por él y, al volver, ya no hay externo.
    for lid in [Lid::Open, Lid::Closed] {
        let mut w = W::new(lid, false);
        w.idis = true;
        w.by_us = true;
        w.daemon_restart();
        w.settle();
        assert!(!w.idis, "{lid:?}: la interna debe volver");
    }
}

#[test]
fn stale_disabled_by_us_after_hyprland_restart_with_lid_open_is_harmless() {
    // Hyprland reiniciado (interna activa otra vez) con el flag persistido obsoleto.
    let mut w = W::new(Lid::Open, true);
    w.by_us = true;
    w.hyprland_restart();
    assert!(w.tick(Duration::from_secs(1)).is_empty());
    w.settle();
    assert!(!w.idis && w.dpms_on);
}

#[test]
fn hyprland_restart_with_lid_closed_and_external_disables_internal_again() {
    let mut w = W::new(Lid::Closed, true);
    w.tick(Duration::from_secs(1));
    assert!(w.idis);
    w.hyprland_restart(); // vuelve la interna activa
    let acts = w.tick(Duration::from_secs(1));
    assert_eq!(acts, vec![Disable]);
}

#[test]
fn lid_open_internal_disabled_by_user_and_last_external_gone_must_not_stay_black() {
    // El usuario apagó la interna a propósito (no la apagó el modo tapa: by_us = false) con
    // la tapa abierta y un externo; se desenchufa el externo. Sin ninguna salida activa
    // Hyprland pasa a una virtual: debe reactivarse la interna (AutoConfig también puede
    // hacerlo; aquí se comprueba la capa del modo tapa).
    let mut w = W::new(Lid::Open, false);
    w.idis = true;
    w.by_us = false;
    w.settle();
    assert!(
        !w.idis,
        "BUG: tapa abierta, interna desactivada por el usuario y sin externo: nadie la reactiva \
         (clamshell::decide, rama Lid::Open exige disabled_by_us o lid_changed)"
    );
}

#[test]
fn decide_timed_exhaustive_never_disables_without_external() {
    // Todas las combinaciones de entradas: `Disable` solo con externo activo y tapa cerrada,
    // y nunca a la vez `Disable` y `Enable`.
    let lids = [Lid::Open, Lid::Closed];
    for lid in lids {
        for bits in 0u32..128 {
            let b = |n: u32| bits & (1 << n) != 0;
            let i = Input {
                lid,
                lid_changed: b(0),
                external_active: b(1),
                internal_disabled: b(2),
                internal_dpms_on: b(3),
                disabled_by_us: b(4),
                dpms_off_by_us: b(5),
            };
            for absent in [0, 2, 3, 10] {
                for stable in [0, 2] {
                    let t = Timing {
                        external_absent: Duration::from_secs(absent),
                        stable_for: Duration::from_secs(stable),
                        lock_pending: b(6),
                    };
                    let a = decide_timed(&i, &t);
                    if a.contains(&Disable) {
                        assert!(
                            i.external_active && lid == Lid::Closed && !i.internal_disabled,
                            "{i:?} -> {a:?}"
                        );
                        assert!(!a.contains(&Enable));
                    }
                    assert!(
                        !(a.contains(&DpmsOn) && a.contains(&DpmsOff)),
                        "{i:?} -> {a:?}"
                    );
                    // Tras `Enable` nunca se enciende el DPMS con la tapa cerrada.
                    if lid == Lid::Closed && a.contains(&Enable) {
                        assert!(!a.contains(&DpmsOn), "{i:?} -> {a:?}");
                    }
                }
            }
        }
    }
}
