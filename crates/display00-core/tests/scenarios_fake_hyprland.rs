//! Ciclos completos del daemon (`AutoConfig::tick` + `Clamshell::tick`) contra un Hyprland
//! simulado (ver `tests/fakehypr`): desconexión del externo con la tapa cerrada, daemon o
//! Hyprland reiniciados con estado obsoleto, perfiles hostiles... En todos se vigila que no
//! haya ningún instante sin pantalla visible (`Session::black_screen`).
//!
//! La tapa es simulada (`Session::set_lid`, abierta salvo que el test diga otra cosa): los
//! escenarios de tapa se repiten con ella abierta y cerrada, en cualquier equipo. Los
//! ajustes del entorno aislado desactivan el bloqueo de sesión.
mod common;
mod fakehypr;
use common::mon;
use display00_core::Monitor;
use display00_core::clamshell::Clamshell;
use display00_core::lid::{self, Lid};
use display00_core::profiles::{AutoConfig, Db, MonitorId, Placement};
use fakehypr::{Session, hypr, session, write};
use std::time::{Duration, Instant, SystemTime};

const MODES: &[&str] = &["1920x1080@60.00Hz", "2560x1440@144.00Hz"];

fn laptop() -> Monitor {
    mon(
        "eDP-1",
        "Laptop Panel",
        1920,
        1200,
        60.0,
        0,
        &["1920x1200@60.00Hz"],
    )
}
fn ext(name: &str, desc: &str, x: i32) -> Monitor {
    mon(name, desc, 2560, 1440, 144.0, x, MODES)
}
fn dell() -> Monitor {
    ext("DP-1", "Dell External", 1920)
}

fn state_file() -> std::path::PathBuf {
    fakehypr::root().join("state/display00/clamshell.json")
}

fn write_state(disabled_by_us: bool, dpms_off_by_us: bool) {
    write(
        &state_file(),
        &format!(
            r#"{{"disabled_by_us":{disabled_by_us},"dpms_off_by_us":{dpms_off_by_us},"unmirrored":[],"saved":{{"output":"desc:Laptop Panel","mode":"1920x1200@60.00","position":"0x0","scale":1.0,"transform":0,"vrr":false}}}}"#
        ),
    );
}

/// La tapa que ve el daemon (la simulada, ver `Session::set_lid`).
fn lid_now() -> Option<Lid> {
    lid::state()
}

/// Estados de la tapa con los que se repite cada escenario de tapa.
const LIDS: [Lid; 2] = [Lid::Open, Lid::Closed];

struct Daemon {
    auto: AutoConfig,
    cs: Clamshell,
}

impl Daemon {
    fn start() -> Self {
        Daemon {
            auto: AutoConfig::default(),
            cs: Clamshell::new(hypr()),
        }
    }
    /// Un ciclo del daemon (mismo orden que `display00d`).
    fn cycle(&mut self, s: &mut Session) {
        let h = hypr();
        let closed = lid_now() == Some(Lid::Closed);
        self.auto.note_lid(closed);
        let _ = self.auto.tick(&h, closed);
        s.sync();
        let _ = self.cs.tick();
        s.sync();
    }
    /// Ciclos cada 250 ms hasta que `done` se cumple o pasa `max`.
    fn run_until(
        &mut self,
        s: &mut Session,
        max: Duration,
        done: impl Fn(&Session) -> bool,
    ) -> bool {
        let end = Instant::now() + max;
        loop {
            self.cycle(s);
            if done(s) {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

fn internal_on(s: &Session) -> bool {
    !s.find("eDP-1").disabled
}

const WAIT: Duration = Duration::from_secs(8);

fn known_db(monitors: &[Monitor]) -> Db {
    let mut db = Db::default();
    db.remember(monitors);
    db
}

// ---------------------------------------------------------------------------

#[test]
fn unplugging_external_with_lid_closed_reenables_internal() {
    for lid in LIDS {
        unplugging_external_reenables_internal(lid);
    }
}

fn unplugging_external_reenables_internal(lid: Lid) {
    let mut s = session();
    s.set_lid(Some(lid));
    let both = vec![laptop(), dell()];
    let mut db = known_db(&both);
    db.remember(&[laptop()]);
    db.save().unwrap();
    s.set(&both);
    let mut d = Daemon::start();
    d.run_until(&mut s, Duration::from_secs(1), |_| false);
    if lid == Lid::Closed {
        assert!(
            !internal_on(&s),
            "con tapa cerrada y externo la interna debe apagarse"
        );
    } else {
        assert!(internal_on(&s));
    }
    // Se desenchufa el externo.
    s.unplug("DP-1");
    let ok = d.run_until(&mut s, WAIT, internal_on);
    assert!(
        ok,
        "la interna no se reactivó tras desenchufar el externo (tapa {lid:?})"
    );
    // La tapa cerrada la deja activa pero con DPMS apagado.
    if lid == Lid::Closed {
        d.run_until(&mut s, Duration::from_secs(1), |_| false);
        assert!(
            !s.find("eDP-1").dpms_status,
            "tapa cerrada sin externo: DPMS apagado"
        );
    }
    // Se vuelve a enchufar: con tapa cerrada la interna se apaga otra vez.
    s.modify(|v| v.push(dell()));
    d.run_until(&mut s, WAIT, |s| lid == Lid::Open || !internal_on(s));
    assert_eq!(internal_on(&s), lid == Lid::Open);
}

#[test]
fn daemon_restarted_with_stale_disabled_by_us_and_no_external_reenables_internal() {
    for lid in LIDS {
        let mut s = session();
        s.set_lid(Some(lid));
        let mut lap = laptop();
        lap.disabled = true;
        s.set(&[lap]);
        // Estado persistido de un daemon anterior: la apagó él y ya no hay externo.
        write_state(true, false);
        known_db(&[laptop()]).save().unwrap();
        let mut d = Daemon::start();
        let ok = d.run_until(&mut s, WAIT, internal_on);
        assert!(
            ok,
            "tapa {lid:?}: la interna sigue apagada: {:?}",
            s.history
        );
    }
}

#[test]
fn daemon_restarted_with_corrupt_state_and_no_output_still_recovers() {
    for lid in LIDS {
        let mut s = session();
        s.set_lid(Some(lid));
        let mut lap = laptop();
        lap.disabled = true;
        s.set(&[lap]);
        write(&state_file(), "{ esto no es json");
        known_db(&[laptop()]).save().unwrap();
        let mut d = Daemon::start();
        let ok = d.run_until(&mut s, WAIT, internal_on);
        assert!(
            ok,
            "tapa {lid:?}: interna apagada y sin externo, estado corrupto: {:?}",
            s.history
        );
    }
}

#[test]
fn hyprland_restarted_with_stale_state_and_external_follows_the_lid() {
    for lid in LIDS {
        let mut s = session();
        s.set_lid(Some(lid));
        // Hyprland recién arrancado: interna activa y encendida, externo conectado; el
        // estado persistido (de la vida anterior) dice que la interna la apagamos nosotros.
        s.set(&[laptop(), dell()]);
        write_state(true, true);
        known_db(&[laptop(), dell()]).save().unwrap();
        let mut d = Daemon::start();
        d.run_until(&mut s, Duration::from_secs(2), |_| false);
        assert_eq!(internal_on(&s), lid == Lid::Open, "tapa {lid:?}");
        assert!(!s.black_screen, "{:?}", s.history);
    }
}

#[test]
fn hyprland_restarted_with_stale_state_without_external_keeps_internal_on() {
    for lid in LIDS {
        let mut s = session();
        s.set_lid(Some(lid));
        s.set(&[laptop()]);
        write_state(true, true);
        known_db(&[laptop()]).save().unwrap();
        let mut d = Daemon::start();
        d.run_until(&mut s, Duration::from_secs(2), |_| false);
        assert!(internal_on(&s), "tapa {lid:?}");
        assert!(!s.black_screen, "tapa {lid:?}: {:?}", s.history);
    }
}

#[test]
fn release_with_internal_disabled_by_us_restores_it() {
    let mut s = session();
    let mut lap = laptop();
    lap.disabled = true;
    s.set(&[lap, dell()]);
    write_state(true, false);
    let mut cs = Clamshell::new(hypr());
    cs.release().unwrap();
    s.sync();
    assert!(internal_on(&s));
    assert!(s.find("eDP-1").dpms_status);
}

#[test]
fn release_when_nothing_was_done_by_us_leaves_user_choice_alone() {
    let mut s = session();
    let mut lap = laptop();
    lap.disabled = true; // la apagó el usuario
    s.set(&[lap, dell()]);
    write_state(false, false);
    let mut cs = Clamshell::new(hypr());
    cs.release().unwrap();
    assert!(s.sync().is_empty(), "no debe tocar nada: {:?}", s.history);
    assert!(!internal_on(&s));
}

#[test]
fn user_disabled_internal_then_last_external_unplugged_never_stays_black() {
    for lid in LIDS {
        let mut s = session();
        s.set_lid(Some(lid));
        // Perfil recordado: con el externo, la interna apagada por el usuario; sola,
        // encendida.
        let mut lap_off = laptop();
        lap_off.disabled = true;
        let mut db = known_db(&[lap_off.clone(), dell()]);
        db.remember(&[laptop()]);
        db.save().unwrap();
        s.set(&[lap_off, dell()]);
        write_state(false, false);
        let mut d = Daemon::start();
        d.run_until(&mut s, Duration::from_secs(1), |_| false);
        s.unplug("DP-1");
        let ok = d.run_until(&mut s, WAIT, internal_on);
        assert!(
            ok,
            "tapa {lid:?}: sin ninguna salida activa y nadie reactiva la interna: {:?}",
            s.history
        );
    }
}

#[test]
fn first_run_with_only_a_disabled_internal_still_recovers() {
    for lid in LIDS {
        // Sin base de datos (primera ejecución) y sin ninguna salida activa.
        let mut s = session();
        s.set_lid(Some(lid));
        let mut lap = laptop();
        lap.disabled = true;
        s.set(&[lap]);
        let mut d = Daemon::start();
        let ok = d.run_until(&mut s, WAIT, internal_on);
        assert!(
            ok,
            "tapa {lid:?}: primera ejecución con la única salida apagada: {:?}",
            s.history
        );
    }
}

/// Si Hyprland rechaza la orden del modo tapa (ocupado, recargando), no queda a medias ni
/// sin imagen: se programa el reintento con espera (no en cada ciclo) y se repite.
#[test]
fn a_rejected_lid_command_is_retried_after_a_pause() {
    let mut s = session();
    s.set_lid(Some(Lid::Closed));
    let both = vec![laptop(), dell()];
    known_db(&both).save().unwrap();
    s.set(&both);
    s.fail("disable", 1);
    let mut d = Daemon::start();
    let before = Instant::now();
    d.cycle(&mut s);
    assert_eq!(s.failed().len(), 1, "{:?}", s.history);
    assert!(internal_on(&s), "la orden rechazada no se aplicó");
    let retry = d.cs.next_wake().expect("reintento programado");
    assert!(
        retry >= before + Duration::from_millis(900),
        "el reintento debe esperar: {:?}",
        retry - before
    );
    let off = d.run_until(&mut s, WAIT, |s| !internal_on(s));
    assert!(off, "no se reintentó: {:?}", s.history);
    assert!(!s.find("DP-1").disabled);
    assert!(!s.black_screen, "{:?}", s.history);
}

/// Mientras la app prueba un cambio (marca de prueba fresca) el daemon ni lo deshace ni lo
/// aprende. Si la marca caduca sin que nadie la quite (la app murió a mitad de la prueba),
/// vuelve a lo recordado y tampoco aprende la prueba.
#[test]
fn the_daemon_respects_the_apps_trial_and_undoes_an_abandoned_one() {
    let mut s = session();
    let both = vec![laptop(), dell()];
    known_db(&both).save().unwrap();
    s.set(&both);
    let h = hypr();
    let mut auto = AutoConfig::default();
    let mut run = |s: &mut Session, secs: f64| {
        let end = Instant::now() + Duration::from_secs_f64(secs);
        while Instant::now() < end {
            let _ = auto.tick(&h, false);
            s.sync();
            std::thread::sleep(Duration::from_millis(250));
        }
    };
    let dell_x = |s: &Session| s.find("DP-1").x;
    let remembered_x = || {
        let db = Db::load().unwrap().unwrap();
        db.profiles["Dell External + Laptop Panel"]["Dell External"].x
    };
    run(&mut s, 4.5); // pasado el margen tras aplicar (4 s): ya aprendería cambios
    let seen = s.history.len();
    // La app pone la marca y aplica su prueba: el externo más a la derecha.
    display00_core::profiles::mark_pending(true).unwrap();
    s.modify(|v| {
        v.iter_mut()
            .filter(|m| m.name == "DP-1")
            .for_each(|m| m.x = 3000)
    });
    run(&mut s, 6.5); // más que el tiempo de aprendizaje (5 s)
    assert_eq!(
        s.history[seen..],
        [] as [String; 0],
        "el daemon tocó la prueba"
    );
    assert_eq!(dell_x(&s), 3000);
    assert_eq!(remembered_x(), 1920, "aprendió la prueba");
    // La app muere sin confirmar ni revertir: la marca caduca (90 s).
    let marker = fakehypr::root().join("run/display00-pending");
    std::fs::File::options()
        .write(true)
        .open(&marker)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(91))
        .unwrap();
    run(&mut s, 1.0);
    assert_eq!(
        dell_x(&s),
        1920,
        "no volvió a lo recordado: {:?}",
        s.history
    );
    assert!(!marker.exists(), "la marca abandonada debe quitarse");
    run(&mut s, 0.5);
    assert_eq!(remembered_x(), 1920);
    assert!(!s.black_screen);
}

// ---- perfiles hostiles guardados, aplicados de verdad por AutoConfig::tick ----

fn tick_once_with_profile(
    live: &[Monitor],
    edit: impl FnOnce(&mut std::collections::BTreeMap<MonitorId, Placement>),
) -> Session {
    let mut s = session();
    let mut db = known_db(live);
    let k = display00_core::profiles::key(&display00_core::profiles::physical(live));
    edit(db.profiles.get_mut(&k).unwrap());
    db.save().unwrap();
    s.set(live);
    let h = hypr();
    let mut auto = AutoConfig::default();
    // Primer tick: planifica y aplica lo que difiera del estado vivo.
    let _ = auto.tick(&h, false);
    s.sync();
    // Segundo: no debe seguir cambiando cosas (sin bucle).
    let _ = auto.tick(&h, false);
    let again = s.sync();
    assert!(
        again.is_empty(),
        "el daemon sigue aplicando cambios: {again:?}"
    );
    s
}

#[test]
fn tick_with_profile_disabling_everything_never_goes_black() {
    let s = tick_once_with_profile(&[laptop(), dell()], |p| {
        p.values_mut().for_each(|x| x.enabled = false)
    });
    assert!(!s.black_screen, "{:?}", s.history);
    assert!(s.get().iter().any(|m| !m.disabled));
}

#[test]
fn tick_with_circular_mirrors_never_goes_black() {
    let s = tick_once_with_profile(&[laptop(), dell()], |p| {
        p.get_mut("Laptop Panel").unwrap().mirror = Some("Dell External".into());
        p.get_mut("Dell External").unwrap().mirror = Some("Laptop Panel".into());
    });
    assert!(!s.black_screen, "{:?}", s.history);
}

#[test]
fn tick_with_mirror_of_disabled_output_never_goes_black() {
    let s = tick_once_with_profile(&[laptop(), dell()], |p| {
        p.get_mut("Laptop Panel").unwrap().enabled = false;
        p.get_mut("Dell External").unwrap().mirror = Some("Laptop Panel".into());
    });
    assert!(!s.black_screen, "{:?}", s.history);
}

#[test]
fn tick_with_negative_overlapping_positions_applies_and_settles() {
    let s = tick_once_with_profile(&[laptop(), dell()], |p| {
        p.values_mut().for_each(|x| (x.x, x.y) = (-100, -100))
    });
    assert!(!s.black_screen);
    assert!(s.get().iter().all(|m| !m.disabled));
}

#[test]
fn tick_dock_mst_and_usb_c_set_of_four_settles() {
    let live = vec![
        laptop(),
        ext("DP-1-1", "Dock Monitor A", 1920),
        ext("DP-1-2", "Dock Monitor B", 4480),
        ext("HDMI-A-1", "TV, with comma", 7040),
    ];
    let s = tick_once_with_profile(&live, |_| {});
    assert!(!s.black_screen);
}

/// Controles positivos: el simulador detecta de verdad una pantalla en negro y registra
/// las órdenes, así que los escenarios anteriores no pasan en vacío.
#[test]
fn control_fake_detects_disabling_the_last_output() {
    let mut s = session();
    s.set(&[laptop()]);
    let cmds = [display00_core::ipc::MonitorCmd {
        lua: String::new(),
        classic: "desc:Laptop Panel,disable".into(),
    }];
    hypr().apply_monitor_cmds(&cmds).unwrap();
    let log = s.sync();
    assert_eq!(log.len(), 1, "{log:?}");
    assert!(s.black_screen);
    assert!(s.find("eDP-1").disabled);
}

#[test]
fn control_fake_detects_circular_mirror_as_black() {
    let mut s = session();
    s.set(&[laptop(), dell()]);
    let cmds = [
        display00_core::ipc::MonitorCmd {
            lua: String::new(),
            classic: "desc:Laptop Panel,1920x1200@60.00,0x0,1,transform,0,vrr,0,mirror,DP-1".into(),
        },
        display00_core::ipc::MonitorCmd {
            lua: String::new(),
            classic: "desc:Dell External,2560x1440@144.00,0x0,1,transform,0,vrr,0,mirror,eDP-1"
                .into(),
        },
    ];
    hypr().apply_monitor_cmds(&cmds).unwrap();
    s.sync();
    assert!(s.black_screen);
}

/// Regresión: la app aplica la lista que devuelve la interfaz, sin `dup_desc` (no se
/// serializa). Con dos monitores iguales sin nº de serie, `desc:` movía los dos a la vez.
#[test]
fn twins_applied_from_the_ui_are_addressed_by_connector() {
    let mut s = session();
    let (a, b) = (
        ext("DP-1", "AOC 24G2 X", 0),
        ext("DP-2", "AOC 24G2 X", 2560),
    );
    s.set(&[a.clone(), b.clone()]);
    let mut moved = b;
    moved.x = 3000;
    let from_ui: Vec<Monitor> =
        serde_json::from_str(&serde_json::to_string(&[a, moved]).unwrap()).unwrap();
    display00_core::config::apply(&hypr(), &from_ui).unwrap();
    let log = s.sync();
    assert!(log.iter().all(|c| !c.contains("desc:AOC")), "{log:?}");
    assert_eq!(s.find("DP-1").x, 0, "{log:?}");
    assert_eq!(s.find("DP-2").x, 3000, "{log:?}");
}

/// Regresión: los intentos de aplicar se acumulaban entre conexiones del mismo monitor
/// (Hyprland lo enciende siempre igual, así que la huella se repite) y a la tercera el
/// daemon lo daba por "no aceptado" y sustituía el perfil por el estado por defecto.
#[test]
fn reconnecting_the_same_monitor_keeps_restoring_its_profile() {
    let mut s = session(); // tapa abierta
    // Perfil del dock: externo a la izquierda y el portátil a su derecha (al desconectar,
    // el portátil vuelve a 0: también hay algo que aplicar en cada desconexión).
    let mut left = dell();
    left.x = 0;
    let mut lap = laptop();
    lap.x = 2560;
    let mut db = known_db(&[lap, left]);
    db.remember(&[laptop()]);
    db.save().unwrap();
    s.set(&[laptop()]);
    let mut d = Daemon::start();
    d.run_until(&mut s, Duration::from_secs(1), |_| false);
    for round in 1..=3 {
        // Estado por defecto de Hyprland al conectarlo: 1080p a la derecha del portátil.
        s.modify(|v| v.push(mon("DP-1", "Dell External", 1920, 1080, 60.0, 1920, MODES)));
        let restored = d.run_until(&mut s, WAIT, |s| {
            let m = s.find("DP-1");
            m.x == 0 && m.width == 2560 && m.refresh_rate > 143.0 && s.find("eDP-1").x == 2560
        });
        assert!(
            restored,
            "conexión {round}: perfil no restaurado: {:?}",
            s.find("DP-1")
        );
        // Que el daemon dé el estado por asentado (aprendizaje) antes de desconectar.
        d.run_until(&mut s, Duration::from_secs(5), |_| false);
        s.unplug("DP-1");
        d.run_until(&mut s, Duration::from_millis(500), |_| false);
    }
    let db = Db::load().unwrap().unwrap();
    let p = &db.profiles["Dell External + Laptop Panel"]["Dell External"];
    assert_eq!((p.x, p.conf.width), (0, 2560), "perfil sobrescrito: {p:?}");
    assert!(!s.black_screen);
}

#[test]
fn bandwidth_limited_combination_does_not_lower_the_monitor_memory() {
    let mut s = session(); // tapa abierta
    // El Dell se usó solo (con el portátil) a 2560x1440@144.
    let mut db = known_db(&[laptop(), dell()]);
    db.remember(&[laptop()]);
    db.save().unwrap();
    s.set(&[laptop()]);
    let mut d = Daemon::start();
    d.run_until(&mut s, Duration::from_secs(1), |_| false);
    // Hub MST: con dos externos a 1440p@144 no hay ancho de banda y Hyprland deja el
    // Dell a 60 Hz.
    let clamp = |s: &Session| {
        s.modify(|v| {
            let both_fast = ["DP-1", "DP-2"].iter().all(|n| {
                v.iter()
                    .any(|m| m.name == *n && m.width == 2560 && m.refresh_rate > 100.0)
            });
            if both_fast && let Some(m) = v.iter_mut().find(|m| m.name == "DP-1") {
                m.refresh_rate = 60.0;
            }
        })
    };
    s.modify(|v| {
        v.push(mon("DP-1", "Dell External", 1920, 1080, 60.0, 1920, MODES));
        v.push(mon("DP-2", "Asus External", 1920, 1080, 60.0, 3840, MODES));
    });
    let end = Instant::now() + Duration::from_secs(14);
    while Instant::now() < end {
        d.cycle(&mut s);
        clamp(&s);
        std::thread::sleep(Duration::from_millis(250));
    }
    let db = Db::load().unwrap().unwrap();
    let k = "Asus External + Dell External + Laptop Panel";
    assert!(
        (db.profiles[k]["Dell External"].conf.refresh - 60.0).abs() < 1.0,
        "la combinación recuerda lo que el hub permite: {:?}",
        db.profiles[k]["Dell External"]
    );
    assert!(
        db.monitors["Dell External"].refresh > 143.0,
        "la memoria del monitor no debe bajar por el límite del hub: {:?}",
        db.monitors["Dell External"]
    );
    assert!(!s.black_screen);
}

#[test]
fn reconnected_monitor_gets_its_workspaces_back() {
    let mut s = session(); // tapa abierta
    let both = vec![laptop(), dell()];
    let mut db = known_db(&both);
    db.remember(&[laptop()]);
    db.save().unwrap();
    s.set(&both);
    s.set_workspaces(&[(1, "eDP-1"), (2, "DP-1"), (3, "DP-1")]);
    let mut d = Daemon::start();
    d.run_until(&mut s, Duration::from_secs(2), |_| false);
    s.unplug("DP-1");
    assert_eq!(s.workspace_monitor(2), "eDP-1");
    d.run_until(&mut s, Duration::from_secs(2), |_| false);
    // Mientras está desconectado, el 3 se queda en el portátil y el 4 nace allí.
    s.set_workspaces(&[(1, "eDP-1"), (2, "eDP-1"), (3, "eDP-1"), (4, "eDP-1")]);
    d.run_until(&mut s, Duration::from_secs(1), |_| false);
    s.modify(|v| v.push(dell()));
    let back = d.run_until(&mut s, WAIT, |s| {
        s.workspace_monitor(2) == "DP-1" && s.workspace_monitor(3) == "DP-1"
    });
    assert!(back, "espacios no devueltos: {:?}", s.history);
    assert_eq!(s.workspace_monitor(1), "eDP-1");
    assert_eq!(s.workspace_monitor(4), "eDP-1");
    let moves = s
        .history
        .iter()
        .filter(|c| c.contains("moveworkspacetomonitor"))
        .count();
    assert_eq!(moves, 2, "{:?}", s.history);
    assert!(!s.black_screen);
}

/// Regresión: «Olvidar» un monitor conectado se deshacía solo, porque a los 5 s el daemon
/// lo volvía a aprender tal como estaba. La interfaz promete que la próxima vez que se
/// conecte se tratará como un monitor nuevo.
#[test]
fn forgetting_a_connected_monitor_lasts_until_it_is_reconnected() {
    let mut s = session();
    let both = vec![laptop(), dell()];
    known_db(&both).save().unwrap();
    s.set(&both);
    let h = hypr();
    let mut auto = AutoConfig::default();
    let mut run = |s: &mut Session, secs: f64| {
        let end = Instant::now() + Duration::from_secs_f64(secs);
        while Instant::now() < end {
            auto.tick(&h, false).unwrap();
            s.sync();
            std::thread::sleep(Duration::from_millis(250));
        }
    };
    run(&mut s, 4.5); // pasado el margen tras aplicar (4 s): ya aprende
    let mut db = Db::load().unwrap().unwrap();
    db.forget("Dell External");
    db.save().unwrap();
    run(&mut s, 6.5); // más que el tiempo de aprendizaje (5 s)
    let db = Db::load().unwrap().unwrap();
    assert!(
        !db.monitors.contains_key("Dell External"),
        "se volvió a aprender: {:?}",
        db.monitors.keys()
    );
    // Al reconectarlo se trata como nuevo y se recuerda.
    s.unplug("DP-1");
    run(&mut s, 0.5);
    s.modify(|v| v.push(dell()));
    run(&mut s, 0.5);
    let db = Db::load().unwrap().unwrap();
    assert!(
        db.monitors.contains_key("Dell External"),
        "{:?}",
        db.monitors.keys()
    );
    assert!(db.forgotten.is_empty(), "{:?}", db.forgotten);
    assert!(!s.black_screen);
}

/// Un monitor olvidado que sigue conectado tampoco se trata como nuevo cuando el daemon
/// replanifica sin estado previo (recarga de Hyprland, daemon reiniciado): no se mueve ni
/// se aprende hasta que se reconecte.
#[test]
fn a_forgotten_monitor_stays_put_when_hyprland_reloads() {
    let mut s = session();
    // A la izquierda del portátil: como monitor nuevo iría a la derecha.
    let mut left = dell();
    left.x = 0;
    let mut lap = laptop();
    lap.x = 2560;
    let both = vec![lap, left];
    known_db(&both).save().unwrap();
    s.set(&both);
    let h = hypr();
    let mut auto = AutoConfig::default();
    auto.tick(&h, false).unwrap();
    s.sync();
    let mut db = Db::load().unwrap().unwrap();
    db.forget("Dell External");
    db.save().unwrap();
    auto.config_reloaded();
    for _ in 0..3 {
        auto.tick(&h, false).unwrap();
        s.sync();
    }
    assert_eq!(s.find("DP-1").x, 0, "{:?}", s.history);
    let db = Db::load().unwrap().unwrap();
    assert!(
        !db.monitors.contains_key("Dell External"),
        "{:?}",
        db.monitors.keys()
    );
    assert!(db.forgotten.contains("Dell External"), "{:?}", db.forgotten);
}

/// Regresión: la pantalla del portátil nunca se desconecta, así que olvidada esperaba una
/// reconexión imposible y ninguna combinación con ella se volvía a aprender. Al cambiar las
/// pantallas conectadas se recuerda tal como está (sin moverla) y deja de estar olvidada.
#[test]
fn a_forgotten_internal_is_learned_again_when_the_monitors_change() {
    let mut s = session();
    let solo = vec![laptop()];
    known_db(&solo).save().unwrap();
    s.set(&solo);
    let h = hypr();
    let mut auto = AutoConfig::default();
    let mut cycles = |s: &mut Session| {
        for _ in 0..3 {
            auto.tick(&h, false).unwrap();
            s.sync();
        }
    };
    cycles(&mut s);
    let mut db = Db::load().unwrap().unwrap();
    db.forget("Laptop Panel");
    db.save().unwrap();
    cycles(&mut s);
    let before = s.find("eDP-1").clone();
    s.modify(|v| v.push(dell()));
    cycles(&mut s);
    let db = Db::load().unwrap().unwrap();
    assert!(db.forgotten.is_empty(), "{:?}", db.forgotten);
    assert!(
        db.monitors.contains_key("Laptop Panel"),
        "{:?}",
        db.monitors.keys()
    );
    // Solo la combinación nueva: la del portátil solo se olvidó con él.
    let keys: Vec<&String> = db.profiles.keys().collect();
    assert_eq!(keys, ["Dell External + Laptop Panel"]);
    let after = s.find("eDP-1");
    assert_eq!(
        (after.x, after.y, after.width),
        (before.x, before.y, before.width)
    );
    assert!(!s.black_screen);
}

/// Regresión: con la tapa cerrada, el modo tapa retiene la interna (desactivada, pero
/// `physical` la da por activa con su configuración guardada). Sus espacios, que Hyprland
/// pasa al externo, se anotaban como del externo y al abrir la tapa no volvían. La tapa
/// real no se puede simular: se reproduce el estado que deja el modo tapa.
#[test]
fn opening_the_lid_gives_the_internal_its_workspaces_back() {
    let mut s = session();
    let both = vec![laptop(), dell()];
    known_db(&both).save().unwrap();
    s.set(&both);
    s.set_workspaces(&[(1, "eDP-1"), (2, "DP-1")]);
    let h = hypr();
    let mut auto = AutoConfig::default();
    let mut cycles = |s: &mut Session, lid_closed: bool| {
        for _ in 0..3 {
            let _ = auto.tick(&h, lid_closed);
            s.sync();
        }
    };
    cycles(&mut s, false);
    // Tapa cerrada: el modo tapa apaga la interna y Hyprland pasa sus espacios al externo.
    write_state(true, false);
    s.modify(|v| {
        v.iter_mut()
            .filter(|m| m.name == "eDP-1")
            .for_each(|m| m.disabled = true)
    });
    s.set_workspaces(&[(1, "DP-1"), (2, "DP-1")]);
    cycles(&mut s, true);
    // Tapa abierta: el modo tapa la reactiva.
    write_state(false, false);
    s.modify(|v| {
        v.iter_mut()
            .filter(|m| m.name == "eDP-1")
            .for_each(|m| m.disabled = false)
    });
    cycles(&mut s, false);
    assert_eq!(s.workspace_monitor(1), "eDP-1", "{:?}", s.history);
    assert_eq!(s.workspace_monitor(2), "DP-1", "{:?}", s.history);
}
