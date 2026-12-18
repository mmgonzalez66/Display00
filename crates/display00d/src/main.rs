//! display00d: daemon mínimo de Display00 (sin interfaz, ~2 MB de RAM).
//!
//! Funciones (cada una con su interruptor en `~/.config/display00/settings.json`):
//! - **Autoconfiguración**: al cambiar los monitores conectados, restaura el perfil de
//!   esa combinación o configura los nuevos a máxima resolución y refresco. Con las
//!   pantallas estables aprende los cambios hechos fuera de Display00, y a un monitor que
//!   vuelve le devuelve sus espacios de trabajo.
//! - **Modo tapa**: desactiva la pantalla interna al cerrar la tapa con un externo y
//!   bloquea la acción de tapa de logind para que nunca suspenda el equipo.
//! - **Actualización automática** (`autoUpdate`): en AppImage, Nix con autoactualización e
//!   instalaciones locales de usuario consulta la última versión cada hora (y sondea cada
//!   minuto si se ha publicado otra) y la instala. Las instalaciones de root las actualiza
//!   el temporizador de sistema (`--system-update`).
//!
//! Escucha los eventos de monitores de Hyprland y lee la tapa (ACPI, el interruptor
//! `SW_LID` o logind; ver `lid`) cada segundo, o cada 2 s sin modo tapa o sin tapa. Como
//! red de seguridad lo recalcula todo cada 5 s con la autoconfiguración activa (cada 2 s
//! mientras aprende un cambio) y cada 15 s sin ella. El modo tapa pide despertar al
//! terminar su periodo de gracia o de espera antes de bloquear. Sobrevive a reinicios de
//! Hyprland.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use display00_core::clamshell::{Clamshell, log};
use display00_core::ipc::Hyprland;
use display00_core::lid::{self, Lid};
use display00_core::profiles::AutoConfig;
use display00_core::service;
use display00_core::settings::Settings;
use display00_core::update::{self, InstallKind};

const POLL: Duration = Duration::from_secs(1);
const POLL_IDLE: Duration = Duration::from_secs(2);
const FULL_CHECK: Duration = Duration::from_secs(15);
const AUTO_CHECK: Duration = Duration::from_secs(5);
/// Agrupa ráfagas de eventos: se espera a `DEBOUNCE` sin eventos nuevos, como mucho
/// `DEBOUNCE_MAX` (los docks MST encienden sus monitores uno tras otro: sin esto se
/// aplicaría y guardaría cada combinación parcial).
const DEBOUNCE: Duration = Duration::from_millis(400);
const DEBOUNCE_MAX: Duration = Duration::from_millis(1500);

/// Intervalo de lectura de la tapa: sin modo tapa o sin dispositivo de tapa, el lento.
fn poll_interval(lid_mode: bool, has_lid: bool) -> Duration {
    if lid_mode && has_lid { POLL } else { POLL_IDLE }
}

/// Limita el ruido del log: un mismo error se repite como mucho cada `REPEAT`.
#[derive(Default)]
struct ErrLog {
    last: Option<(String, Instant)>,
    fails: u32,
}

impl ErrLog {
    const REPEAT: Duration = Duration::from_secs(300);

    /// ¿Hay que escribir este resultado en el log? También cuenta los fallos seguidos.
    fn should_log(&mut self, r: &Result<(), String>, now: Instant) -> bool {
        let Err(e) = r else {
            self.fails = 0;
            self.last = None;
            return false;
        };
        self.fails = self.fails.saturating_add(1);
        let fresh = match &self.last {
            Some((m, t)) => m != e || now.saturating_duration_since(*t) >= Self::REPEAT,
            None => true,
        };
        if fresh {
            self.last = Some((e.clone(), now));
        }
        fresh
    }
}

/// Acota los bucles de recarga (`configreloaded` → acción → `configreloaded`): pasado el
/// límite en la ventana, se deja de reaccionar a las recargas (el ciclo normal sigue).
#[derive(Default)]
struct ReloadLimiter {
    seen: Vec<Instant>,
    warned: bool,
}

impl ReloadLimiter {
    const WINDOW: Duration = Duration::from_secs(30);
    const MAX: usize = 6;

    /// Registra una recarga; `true` si hay que reaccionar a ella.
    fn allow(&mut self, now: Instant) -> bool {
        self.seen
            .retain(|t| now.saturating_duration_since(*t) < Self::WINDOW);
        self.seen.push(now);
        let ok = self.seen.len() <= Self::MAX;
        if !ok && !self.warned {
            self.warned = true;
            log("demasiadas recargas de Hyprland seguidas: se ignoran las siguientes un rato");
        }
        if ok {
            self.warned = false;
        }
        ok
    }
}

enum Msg {
    Event,
    /// Se creó o movió un espacio de trabajo: solo se anota dónde vive.
    Workspace,
    Reload,
    Closed,
}

/// Inhibidor de logind para la tapa. `cat` lee de una tubería nuestra: si el daemon muere
/// por cualquier motivo, la tubería se cierra, `cat` termina y el bloqueo se libera solo.
struct Inhibitor {
    child: Option<Child>,
    warned: bool,
    /// Programas a probar, en orden (`INHIBIT_TOOLS`; los tests ponen uno falso).
    tools: Vec<String>,
    /// Cuándo se lanzó el inhibidor actual.
    since: Instant,
    /// Caídas seguidas sin llegar a `INHIBIT_STABLE` (logind o polkit lo rechazan).
    failures: u32,
    /// Tras una caída, no se relanza antes de esto.
    retry_at: Option<Instant>,
}

/// Un inhibidor que dura menos que esto cuenta como rechazado: el siguiente intento espera más.
const INHIBIT_STABLE: Duration = Duration::from_secs(60);

/// Espera antes de relanzar un inhibidor caído: 2, 4, 8... s, como mucho 5 min.
fn inhibit_backoff(failures: u32) -> Duration {
    Duration::from_secs(2u64.saturating_pow(failures.min(9)).min(300))
}

const PR_SET_PDEATHSIG: std::ffi::c_int = 1;
const SIGTERM: std::ffi::c_ulong = 15;

unsafe extern "C" {
    fn prctl(option: std::ffi::c_int, ...) -> std::ffi::c_int;
}

/// Programas que piden un inhibidor a logind (systemd) o a elogind.
const INHIBIT_TOOLS: [&str; 2] = ["systemd-inhibit", "elogind-inhibit"];

impl Inhibitor {
    fn new() -> Self {
        Self::with_tools(INHIBIT_TOOLS.iter().map(|t| t.to_string()).collect())
    }

    fn with_tools(tools: Vec<String>) -> Self {
        Inhibitor {
            child: None,
            warned: false,
            tools,
            since: Instant::now(),
            failures: 0,
            retry_at: None,
        }
    }

    fn spawn(&self) -> Option<Child> {
        use std::os::unix::process::CommandExt;
        self.tools.iter().find_map(|tool| {
            let mut cmd = Command::new(tool);
            // SAFETY: solo llama a prctl (async-signal-safe) entre fork y exec.
            unsafe {
                cmd.pre_exec(|| {
                    // Si el daemon muere (SIGTERM al reiniciar), el inhibidor muere con él.
                    prctl(PR_SET_PDEATHSIG, SIGTERM);
                    Ok(())
                });
            }
            cmd.args([
                "--what=handle-lid-switch",
                "--who=Display00",
                "--why=Display00 gestiona la tapa del portátil",
                "--mode=block",
                "cat",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            // El motivo de un rechazo ("Access denied"...) llega al registro del servicio.
            .stderr(Stdio::inherit())
            .spawn()
            .ok()
        })
    }

    fn set(&mut self, on: bool) {
        self.set_at(on, Instant::now());
    }

    fn set_at(&mut self, on: bool, now: Instant) {
        if let Some(c) = self.child.as_mut()
            && let Ok(Some(status)) = c.try_wait()
        {
            // Murió sin que lo pidiéramos: se vuelve a pedir, pero sin hacerlo en bucle.
            self.child = None;
            let lived = now.saturating_duration_since(self.since);
            self.failures = if lived < INHIBIT_STABLE {
                self.failures.saturating_add(1)
            } else {
                1
            };
            let wait = inhibit_backoff(self.failures);
            self.retry_at = Some(now + wait);
            let how = match status.code() {
                Some(c) => format!("con código {c}"),
                None => "por una señal".into(),
            };
            let next = if on {
                format!("; nuevo intento en {} s", wait.as_secs())
            } else {
                String::new()
            };
            log(&format!(
                "el inhibidor de logind terminó {how} a los {} s: la tapa no queda bloqueada \
                 en logind{next}",
                lived.as_secs()
            ));
        }
        match (on, self.child.is_some()) {
            (true, false) if self.retry_at.is_none_or(|t| now >= t) => match self.spawn() {
                Some(c) => {
                    self.child = Some(c);
                    self.since = now;
                }
                None if !self.warned => {
                    self.warned = true;
                    log(
                        "aviso: no hay systemd-inhibit ni elogind-inhibit; la tapa no se bloquea en logind",
                    );
                }
                None => {}
            },
            (false, has_child) => {
                if has_child && let Some(mut c) = self.child.take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
                // Al volver a activarlo se empieza de cero.
                self.failures = 0;
                self.retry_at = None;
            }
            _ => {}
        }
    }
}

struct Daemon {
    hypr: Hyprland,
    clamshell: Clamshell,
    auto: AutoConfig,
    auto_err: ErrLog,
    lid_err: ErrLog,
}

impl Daemon {
    fn step(&mut self, inhibitor: &mut Inhibitor) {
        let settings = Settings::load();
        let lid_closed = lid::state() == Some(Lid::Closed);

        self.auto.note_lid(lid_closed);
        if self.clamshell.in_transition() {
            self.auto.hold(); // periodo de gracia / espera del modo tapa en curso
        }
        if settings.auto_configure {
            // Con la tapa cerrada, la pantalla interna es cosa del modo tapa.
            let skip_internal = settings.lid_mode && lid_closed;
            let r = self.auto.tick(&self.hypr, skip_internal);
            if matches!(r, Ok(true)) {
                thread::sleep(DEBOUNCE); // dejar que Hyprland se asiente
            }
            let r = r.map(|_| ());
            if self.auto_err.should_log(&r, Instant::now())
                && let Err(e) = &r
            {
                log(&format!("error (autoconfiguración): {e}"));
            }
            for name in self.auto.take_unmirrored() {
                self.clamshell.note_unmirrored(&name);
            }
        }

        inhibitor.set(settings.lid_mode);
        let r = if settings.lid_mode {
            self.clamshell.tick()
        } else {
            self.clamshell.release()
        };
        if self.lid_err.should_log(&r, Instant::now())
            && let Err(e) = &r
        {
            log(&format!("error (modo tapa): {e}"));
        }
    }
}

fn event_msg(event: &str) -> Option<Msg> {
    let name = event.split(">>").next().unwrap_or("");
    if name == "configreloaded" {
        Some(Msg::Reload)
    } else if name.starts_with("monitoradded") || name.starts_with("monitorremoved") {
        Some(Msg::Event)
    } else if name == "createworkspace" || name == "moveworkspace" {
        Some(Msg::Workspace)
    } else {
        None
    }
}

fn wait_for_hyprland() -> Hyprland {
    let mut warned = false;
    loop {
        match Hyprland::discover() {
            Ok(h) => return h,
            Err(e) => {
                if !warned {
                    log(&format!("esperando a Hyprland: {e}"));
                    warned = true;
                }
                thread::sleep(Duration::from_secs(2));
            }
        }
    }
}

fn run_session(hypr: Hyprland, inhibitor: &mut Inhibitor) {
    log(&format!("conectado a Hyprland {}", hypr.signature));
    let events = match hypr.events() {
        Ok(ev) => ev,
        Err(e) => {
            log(&e);
            thread::sleep(Duration::from_secs(2));
            return;
        }
    };
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in events {
            if let Some(m) = event_msg(&line)
                && tx.send(m).is_err()
            {
                return;
            }
        }
        let _ = tx.send(Msg::Closed);
    });

    let mut d = Daemon {
        clamshell: Clamshell::new(hypr.clone()),
        auto: AutoConfig::default(),
        auto_err: ErrLog::default(),
        lid_err: ErrLog::default(),
        hypr,
    };
    let has_lid = lid::available();
    d.step(inhibitor);
    let mut last_full = Instant::now();
    let mut reloads = ReloadLimiter::default();
    // Segunda comprobación poco después de una reanudación (Hyprland reenciende salidas).
    let mut recheck: Option<Instant> = None;

    loop {
        let settings = Settings::load();
        let failing = d.auto_err.fails > 0 || d.lid_err.fails > 0;
        let poll = if failing {
            POLL_IDLE // Hyprland no responde: no insistir cada segundo
        } else {
            poll_interval(settings.lid_mode, has_lid)
        };
        let full_check = if !settings.auto_configure {
            FULL_CHECK
        } else if d.auto.busy() {
            Duration::from_secs(2) // aprendiendo: vigilar de cerca hasta confirmar
        } else {
            AUTO_CHECK
        };
        let wait = [d.clamshell.next_wake(), recheck]
            .into_iter()
            .flatten()
            .min()
            .map_or(poll, |t| {
                t.saturating_duration_since(Instant::now()).min(poll)
            });
        // Reloj de pared: salta al reanudar de una suspensión (el monotónico no avanza).
        let last_wall = SystemTime::now();
        let received = rx.recv_timeout(wait);
        let resumed = last_wall
            .elapsed()
            .is_ok_and(|e| e > wait + Duration::from_secs(10));
        if resumed {
            log("reanudación detectada: se revisan las pantallas");
            recheck = Some(Instant::now() + Duration::from_secs(3));
        }
        let workspace_event = matches!(received, Ok(Msg::Workspace));
        match received {
            Ok(first @ (Msg::Event | Msg::Reload)) => {
                // Los docks y adaptadores generan ráfagas de eventos: agrupar.
                let mut reload = matches!(first, Msg::Reload);
                d.clamshell.note_outputs_event();
                let first_reload = reload;
                let mut react = reload && reloads.allow(Instant::now());
                if react && settings.lid_mode {
                    // Una recarga vuelve a declarar la interna activa: se corrige ya, antes
                    // de esperar al resto de eventos (con Lua el fichero generado ya la
                    // declara apagada y esto no se nota). Es idempotente.
                    let _ = d.clamshell.tick();
                }
                let burst_end = Instant::now() + DEBOUNCE_MAX;
                loop {
                    let left = burst_end.saturating_duration_since(Instant::now());
                    let m = match rx.recv_timeout(DEBOUNCE.min(left)) {
                        Ok(m) => m,
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => Msg::Closed,
                    };
                    match m {
                        Msg::Reload => reload = true,
                        Msg::Event => {}
                        Msg::Workspace => continue, // el `step` del final ya los mira
                        Msg::Closed => {
                            log("Hyprland se ha cerrado");
                            return;
                        }
                    }
                    d.clamshell.note_outputs_event();
                    if left.is_zero() {
                        break;
                    }
                }
                if reload && !first_reload {
                    react = reloads.allow(Instant::now());
                }
                if reload && !react {
                    // Recarga ignorada (demasiadas seguidas): Hyprland ha vuelto a sus
                    // reglas; no aprender ese estado como si lo hubiera elegido el usuario.
                    d.auto.hold();
                }
                if react && Settings::load().auto_configure {
                    // Una recarga resetea las reglas en vivo: reaplicar lo recordado.
                    d.auto.config_reloaded();
                }
                d.step(inhibitor);
                last_full = Instant::now();
            }
            Ok(Msg::Closed) | Err(RecvTimeoutError::Disconnected) => {
                log("Hyprland se ha cerrado");
                return;
            }
            // Un evento de espacio de trabajo no debe retrasar las comprobaciones periódicas
            // (tapa, reloj del modo tapa): sigue el mismo camino que una espera agotada.
            Ok(Msg::Workspace) | Err(RecvTimeoutError::Timeout) => {
                if workspace_event && settings.auto_configure {
                    d.auto.workspaces_changed(&d.hypr);
                }
                let wake_due = d.clamshell.next_wake().is_some_and(|t| t <= Instant::now());
                let recheck_due = recheck.is_some_and(|t| t <= Instant::now());
                if recheck_due {
                    recheck = None;
                }
                if wake_due
                    || resumed
                    || recheck_due
                    || lid::state() != d.clamshell.last_lid()
                    || last_full.elapsed() >= full_check
                {
                    d.step(inhibitor);
                    last_full = Instant::now();
                }
            }
        }
    }
}

/// Identidad del ejecutable en disco: (inodo, mtime, tamaño).
fn exe_stamp(path: &Path) -> Option<(u64, i64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(path).ok()?;
    Some((m.ino(), m.mtime(), m.size()))
}

/// ¿Lo supervisa systemd con su propia unidad? (`INVOCATION_ID` se hereda también de
/// padres que no son nuestra unidad, p. ej. Hyprland lanzado como servicio: salir ahí
/// dejaría al daemon muerto.)
fn under_own_unit() -> bool {
    std::fs::read_to_string("/proc/self/cgroup").is_ok_and(|c| c.contains("display00d.service"))
}

/// Vigila cada minuto si el binario ha sido reemplazado (actualización) y reinicia:
/// saliendo (systemd lo relanza) o, sin systemd, reejecutándose a sí mismo. En Nix con
/// autoactualización la versión nueva no sustituye al binario de la store: se vigila el
/// fichero `version` que escribe el actualizador y se reejecuta el lanzador del paquete.
fn watch_binary_replaced() {
    use std::os::unix::process::CommandExt;
    let Ok(link) = std::fs::read_link("/proc/self/exe") else {
        return;
    };
    let exe = PathBuf::from(link.to_string_lossy().trim_end_matches(" (deleted)"));
    let nix = update::nix_self_active();
    let (watched, target) = match &nix {
        Some(n) => (n.version_file(), n.launcher("display00d")),
        None => (exe.clone(), exe),
    };
    let stamp = exe_stamp(&watched);
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_secs(60));
            let deleted = std::fs::read_link("/proc/self/exe")
                .is_ok_and(|l| l.to_string_lossy().ends_with(" (deleted)"));
            if !deleted && exe_stamp(&watched) == stamp {
                continue;
            }
            thread::sleep(Duration::from_secs(5)); // que termine de instalarse
            if exe_stamp(&watched).is_none() || exe_stamp(&target).is_none() {
                continue;
            }
            log("binario actualizado: reiniciando");
            if under_own_unit() {
                std::process::exit(0);
            }
            let err = Command::new(&target)
                .args(std::env::args_os().skip(1))
                .exec();
            log(&format!("no se pudo reejecutar: {err}"));
            std::process::exit(0);
        }
    });
}

/// Margen para distinguir una suspensión (el reloj salta más de dos márgenes de golpe).
const UPDATE_TICK: u64 = 300;
/// Cada cuánto despierta el vigilante y sondea si hay versión nueva (petición HEAD barata
/// a la web de GitHub, sin gastar el cupo de la API): una versión publicada se instala en
/// cuestión de un minuto.
const PROBE_EVERY: u64 = 60;
const UPDATE_FIRST: u64 = 120;
const UPDATE_RESUME: u64 = 60;
const UPDATE_EVERY: u64 = 3600;
const UPDATE_RETRY: u64 = 600;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CheckOutcome {
    Ok,
    Failed,
}

/// Planificador de comprobaciones basado en el reloj de pared: la suspensión y los
/// reinicios del servicio no retrasan la próxima consulta.
#[derive(Debug)]
struct UpdateSchedule {
    next_at: u64,
    last_tick: u64,
    errors: u32,
}

impl UpdateSchedule {
    fn new(now: u64, last_check: Option<u64>) -> Self {
        let by_state = last_check
            .filter(|&t| t <= now)
            .map_or(0, |t| t + UPDATE_EVERY);
        Self {
            next_at: (now + UPDATE_FIRST).max(by_state),
            last_tick: now,
            errors: 0,
        }
    }

    /// ¿Toca consultar ahora? Si el reloj saltó mucho más de lo dormido (suspensión),
    /// se adelanta la consulta para tras la reconexión.
    fn due(&mut self, now: u64) -> bool {
        let resumed = now > self.last_tick + 2 * UPDATE_TICK;
        self.last_tick = now;
        if resumed {
            self.next_at = self.next_at.min(now + UPDATE_RESUME);
        }
        // Reloj retrasado más de una hora respecto a lo previsto: replanificar.
        if self.next_at > now + 2 * UPDATE_EVERY {
            self.next_at = now + UPDATE_EVERY;
        }
        now >= self.next_at
    }

    /// Registra el resultado: 1 h si fue bien; si falló, 10 min con retroceso hasta 1 h.
    fn done(&mut self, now: u64, outcome: CheckOutcome) {
        let wait = match outcome {
            CheckOutcome::Ok => {
                self.errors = 0;
                UPDATE_EVERY
            }
            CheckOutcome::Failed => {
                self.errors = self.errors.saturating_add(1);
                (UPDATE_RETRY << (self.errors - 1).min(3)).min(UPDATE_EVERY)
            }
        };
        self.next_at = now + wait;
        // Lo que durara la consulta (descarga) no es una suspensión.
        self.last_tick = now;
    }
}

fn wall_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Sondeo rápido de versiones nuevas entre las consultas completas de cada hora.
#[derive(Debug, Default)]
struct Probe {
    /// No sondear antes de este instante (retroceso tras fallos de red).
    skip_until: u64,
    errors: u32,
    /// Última versión que el sondeo mandó instalar y cuándo: si la instalación falla o la
    /// API aún no la ve, no se reintenta cada minuto (cada intento gasta cupo de la API).
    tried: Option<(String, u64)>,
}

impl Probe {
    fn due(&self, now: u64) -> bool {
        now >= self.skip_until
    }

    /// Sin red: 2, 4, 8 y como mucho 10 min hasta el siguiente sondeo.
    fn failed(&mut self, now: u64) {
        self.errors = self.errors.saturating_add(1);
        self.skip_until = now + (PROBE_EVERY << self.errors.min(4)).min(UPDATE_RETRY);
    }

    /// ¿Hay que instalar `latest` ya? `installed`: versión ya instalada por este proceso.
    fn found(&mut self, now: u64, latest: &str, installed: Option<&str>) -> bool {
        self.errors = 0;
        self.skip_until = 0;
        if !update::is_newer(latest, update::CURRENT) || installed == Some(latest) {
            return false;
        }
        if let Some((v, t)) = &self.tried
            && v == latest
            && *t <= now
            && now - t < UPDATE_RETRY
        {
            return false;
        }
        self.tried = Some((latest.to_string(), now));
        true
    }
}

/// ¿Esta instalación se actualiza sola sin pedir permisos (AppImage, local de usuario o
/// Nix)? Las de root (deb, rpm, pacman, /usr/local) las actualiza el temporizador de sistema.
fn silent_kind() -> bool {
    let kind = update::detect_install_kind();
    matches!(kind, InstallKind::AppImage | InstallKind::NixSelf)
        || (kind == InstallKind::Local && !update::local_is_system())
}

/// Comprueba actualizaciones del AppImage / instalación local (en silencio): sondea cada
/// minuto y, además, hace la consulta completa a la API cada hora.
fn watch_updates() {
    thread::spawn(|| {
        let mut sched =
            UpdateSchedule::new(wall_now(), update::cached().and_then(|c| c.last_check));
        let mut probe = Probe::default();
        let mut last_msg: Option<String> = None;
        let mut installed: Option<String> = None;
        loop {
            thread::sleep(Duration::from_secs(PROBE_EVERY));
            let now = wall_now();
            let auto = Settings::load().auto_update;
            if sched.due(now) {
                let outcome = if auto {
                    auto_update_once(&mut last_msg, &mut installed)
                } else {
                    CheckOutcome::Ok
                };
                sched.done(wall_now(), outcome);
                continue;
            }
            if !auto || !probe.due(now) || !silent_kind() {
                continue;
            }
            // Los fallos de red no se registran aquí: ya los anota la consulta de cada hora.
            match update::latest_version_quick() {
                Ok(v) if probe.found(now, &v, installed.as_deref()) => {
                    log(&format!("[Display00] publicada la versión {v}"));
                    let outcome = auto_update_once(&mut last_msg, &mut installed);
                    sched.done(wall_now(), outcome);
                }
                Ok(_) => {}
                Err(_) => probe.failed(now),
            }
        }
    });
}

/// Registra `msg` solo si cambia respecto a la última vez.
fn log_changed(last: &mut Option<String>, msg: String) {
    if last.as_deref() != Some(&msg) {
        log(&msg);
        *last = Some(msg);
    }
}

/// `installed`: versión ya instalada por este proceso; si el reinicio no llegó a
/// producirse, no se vuelve a descargar cada hora.
fn auto_update_once(last_msg: &mut Option<String>, installed: &mut Option<String>) -> CheckOutcome {
    if !silent_kind() {
        return CheckOutcome::Ok;
    }
    match update::check_now() {
        Ok(st) if st.error.is_some() => {
            let e = st.error.unwrap_or_default();
            log_changed(last_msg, format!("error al buscar actualizaciones: {e}"));
            CheckOutcome::Failed
        }
        Ok(st) if st.available => {
            let v = st.latest.clone().unwrap_or_default();
            if installed.as_deref() == Some(&v) {
                return CheckOutcome::Ok;
            }
            log(&format!(
                "[Display00] nueva versión {v} disponible, instalando…"
            ));
            *last_msg = None;
            match update::install(&st, false) {
                Ok(()) => {
                    log(&format!("[Display00] actualizado a v{v}"));
                    *installed = Some(v);
                    CheckOutcome::Ok
                }
                Err(e) if e == update::UP_TO_DATE => CheckOutcome::Ok,
                Err(e) => {
                    log(&format!("error al actualizar: {e}"));
                    CheckOutcome::Failed
                }
            }
        }
        Ok(st) => {
            log_changed(
                last_msg,
                format!(
                    "buscando actualizaciones: al día ({})",
                    st.latest.unwrap_or_else(|| update::CURRENT.into())
                ),
            );
            CheckOutcome::Ok
        }
        Err(e) => {
            log_changed(last_msg, format!("error al buscar actualizaciones: {e}"));
            CheckOutcome::Failed
        }
    }
}

/// Homes de `/etc/passwd` (uid 0 o >= 1000, shell de inicio de sesión y home existente).
fn passwd_homes(passwd: &str) -> Vec<PathBuf> {
    passwd
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split(':').collect();
            let (home, shell) = (f.get(5)?, f.get(6)?.trim());
            let uid: u32 = f.get(2)?.parse().ok()?;
            let login = !shell.is_empty()
                && !["nologin", "false", "sync", "halt", "shutdown"]
                    .iter()
                    .any(|s| shell.ends_with(s));
            (login && (uid == 0 || uid >= 1000) && home.starts_with('/'))
                .then(|| PathBuf::from(home))
        })
        .filter(|h| h.is_dir())
        .collect()
}

/// Ajustes de usuario que el temporizador de root debe respetar: usuarios de
/// `/etc/passwd` (también `/var/home`, LDAP con home fuera de `/home`...), `/root` y `/home/*`.
fn user_settings_files() -> Vec<PathBuf> {
    let mut homes = vec![PathBuf::from("/root")];
    homes.extend(passwd_homes(
        &std::fs::read_to_string("/etc/passwd").unwrap_or_default(),
    ));
    if let Ok(rd) = std::fs::read_dir("/home") {
        homes.extend(rd.flatten().map(|e| e.path()));
    }
    homes.sort();
    homes.dedup();
    homes
        .into_iter()
        .map(|h| h.join(".config/display00/settings.json"))
        .collect()
}

/// Lee un fichero de un usuario siendo root: sin seguir enlaces, solo ficheros normales y
/// como mucho 64 KiB (un enlace a /dev/zero o un FIFO no deben colgar ni agotar memoria).
fn read_small(path: &Path) -> Option<String> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    if !f.metadata().ok()?.is_file() {
        return None;
    }
    let mut s = String::new();
    f.take(64 * 1024).read_to_string(&mut s).ok()?;
    Some(s)
}

/// `true` si algún ajuste de usuario tiene `"autoUpdate": false`.
fn auto_update_disabled<I: IntoIterator<Item = String>>(settings_json: I) -> bool {
    settings_json.into_iter().any(|s| {
        serde_json::from_str::<serde_json::Value>(&s)
            .ok()
            .and_then(|v| v.get("autoUpdate").and_then(|b| b.as_bool()))
            == Some(false)
    })
}

/// ¿La instala root? (la actualiza el temporizador de sistema, no el daemon de usuario).
fn system_kind(kind: InstallKind) -> bool {
    matches!(
        kind,
        InstallKind::Deb | InstallKind::Rpm | InstallKind::Pacman
    ) || (kind == InstallKind::Local && update::local_is_system())
}

/// `--system-update`: lo ejecuta el temporizador de systemd (o cron) como root: paquetes
/// deb/rpm/pacman e instalaciones de `install.sh --system` en /usr/local.
fn system_update() -> i32 {
    let kind = update::detect_install_kind();
    if !system_kind(kind) {
        println!("Display00: instalación {kind:?}, nada que hacer");
        return 0;
    }
    let files = user_settings_files();
    if auto_update_disabled(files.iter().filter_map(|p| read_small(p))) {
        println!("Display00: autoUpdate desactivado por algún usuario, se omite la actualización");
        return 0;
    }
    update_now(false)
}

/// Busca e instala la última versión ahora. `prompt`: puede pedir permisos con pkexec
/// (`--update-now` desde una terminal).
fn update_now(prompt: bool) -> i32 {
    match update::check_now() {
        Ok(st) if st.error.is_some() => {
            println!("Display00: {}", st.error.unwrap_or_default());
            1
        }
        Ok(st) if st.available => {
            println!(
                "Display00: actualizando de {} a {}",
                st.current,
                st.latest.as_deref().unwrap_or("?")
            );
            match update::install(&st, prompt) {
                Ok(()) => {
                    println!("Display00: actualizado");
                    0
                }
                Err(e) => {
                    println!("Display00: error: {e}");
                    1
                }
            }
        }
        Ok(st) => {
            println!("Display00: al día ({})", st.current);
            0
        }
        Err(e) => {
            println!("Display00: error: {e}");
            1
        }
    }
}

/// Una sola copia activa por usuario: el servicio de systemd, un `exec-once` antiguo de
/// Hyprland y el autoarranque XDG podrían lanzar varias, y dos daemons a la vez se pisan
/// (aplican la misma configuración dos veces, bloquean la sesión dos veces...). La copia
/// que llega tarde espera dormida (sin consumir CPU) a que termine la activa y la releva;
/// así una actualización o un reinicio del servicio nunca deja la sesión sin daemon.
/// El cerrojo (flock) se libera solo al morir el proceso y no lo heredan los hijos
/// (`O_CLOEXEC`), tampoco al reejecutarse tras una actualización. Vive en la carpeta de
/// estado y no en `$XDG_RUNTIME_DIR`: con elogind esa carpeta se borra al cerrar la
/// sesión aunque el daemon siga vivo, y la copia del siguiente inicio crearía otro
/// fichero y no lo vería.
fn single_instance() -> Option<std::fs::File> {
    use std::os::fd::AsRawFd;
    let dir = state_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("display00d.lock");
    let file = match std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
    {
        Ok(f) => f,
        Err(e) => {
            // Sin cerrojo se funciona igual que antes (mejor eso que no arrancar).
            log(&format!("no se pudo abrir {}: {e}", path.display()));
            return None;
        }
    };
    let fd = file.as_raw_fd();
    // SAFETY: flock sobre un descriptor válido que vive tanto como `file`.
    if unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        return Some(file);
    }
    log("ya hay otro display00d en marcha: esta copia espera a que termine");
    loop {
        // SAFETY: igual que arriba; bloquea hasta que la otra copia libere el cerrojo.
        if unsafe { libc::flock(fd, libc::LOCK_EX) } == 0 {
            log("la otra copia terminó: esta toma el relevo");
            return Some(file);
        }
        if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            return None;
        }
    }
}

/// Carpeta de estado del daemon (`$XDG_STATE_HOME/display00`).
fn state_dir() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .map_or_else(service::runtime_dir, |d| d.join("display00"))
}

/// Arranques en esta ventana que delatan un bucle de caídas (systemd reinicia a los 2 s).
const CRASH_WINDOW: u64 = 600;
const CRASH_STARTS: usize = 4;

/// Registro de arranques recientes (`s <t>`) y de la última consulta de rescate (`c <t>`).
/// Devuelve el registro nuevo y si toca consultar ya: el daemon arrancó `CRASH_STARTS`
/// veces en `CRASH_WINDOW` y no se ha consultado en esa ventana.
fn crash_loop_check(log: &str, now: u64) -> (String, bool) {
    let recent = |t: &u64| *t <= now && now - t < CRASH_WINDOW;
    let field = |tag: &'static str| {
        log.lines()
            .filter_map(move |l| l.strip_prefix(tag)?.trim().parse::<u64>().ok())
            .filter(recent)
    };
    let mut starts: Vec<u64> = field("s ").collect();
    starts.push(now);
    let checked = field("c ").max();
    let due = starts.len() >= CRASH_STARTS && checked.is_none();
    let skip = starts.len().saturating_sub(CRASH_STARTS);
    let mut out: String = starts[skip..].iter().map(|t| format!("s {t}\n")).collect();
    if let Some(c) = if due { Some(now) } else { checked } {
        out.push_str(&format!("c {c}\n"));
    }
    (out, due)
}

/// Una versión que cae al poco de arrancar no llegaría a la primera consulta de
/// actualizaciones (a los 2 min) y no se corregiría sola: si el daemon se reinicia en
/// bucle, se busca ya una versión corregida (como mucho una vez cada 10 min).
fn rescue_crash_loop() {
    let path = state_dir().join("daemon-starts");
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let (new, due) = crash_loop_check(&old, wall_now());
    let _ = std::fs::create_dir_all(state_dir());
    let _ = std::fs::write(&path, new);
    if due && Settings::load().auto_update && silent_kind() {
        log("el daemon se ha reiniciado varias veces seguidas: buscando una versión corregida");
        auto_update_once(&mut None, &mut None);
    }
}

/// Variables que `sudo -E` conserva del usuario y que, como root, no hay que usar: lo que
/// se escribiera ahí (caché y estado de las actualizaciones) quedaría de root y bloquearía
/// después las del usuario. `owner`: uid del dueño de la ruta de cada variable.
fn foreign_user_env(uid: u32, owner: impl Fn(&str) -> Option<u32>) -> Vec<&'static str> {
    if uid != 0 {
        return Vec::new();
    }
    [
        "HOME",
        "XDG_CACHE_HOME",
        "XDG_STATE_HOME",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
    ]
    .into_iter()
    .filter(|v| owner(v).is_some_and(|u| u != 0))
    .collect()
}

/// Como root con el entorno de otro usuario (`sudo -E`): se usa el de root.
fn use_root_env() {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: getuid no tiene precondiciones.
    let uid = unsafe { libc::getuid() };
    let owner = |v: &str| {
        let p = std::env::var_os(v).filter(|p| !p.is_empty())?;
        std::fs::metadata(p).ok().map(|m| m.uid())
    };
    for v in foreign_user_env(uid, owner) {
        // SAFETY: al principio de `main`, antes de crear ningún hilo.
        unsafe {
            if v == "HOME" {
                std::env::set_var("HOME", "/root");
            } else {
                std::env::remove_var(v);
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    if has("--version") {
        println!("display00d {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if has("--check-update") || has("--system-update") || has("--update-now") {
        use_root_env();
    }
    if has("--check-update") {
        match update::check_now() {
            Ok(st) => println!("{}", serde_json::to_string(&st).unwrap_or_default()),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if has("--system-update") {
        std::process::exit(system_update());
    }
    if has("--update-now") {
        std::process::exit(update_now(true));
    }
    let _instance = single_instance();
    service::write_pid_file();
    watch_binary_replaced();
    watch_updates();
    rescue_crash_loop();
    let mut inhibitor = Inhibitor::new();
    loop {
        let started = Instant::now();
        run_session(wait_for_hyprland(), &mut inhibitor);
        // Si el socket de eventos se cierra nada más abrirse, no reconectar en bucle.
        if started.elapsed() < Duration::from_secs(5) {
            thread::sleep(Duration::from_secs(2));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regresión: si logind o polkit rechazan el inhibidor, `systemd-inhibit` sale al
    /// instante; se relanzaba en cada ciclo, en bucle y sin dejar rastro, y la tapa
    /// seguía sin bloquearse. Ahora se espera antes de reintentar.
    #[test]
    fn un_inhibidor_rechazado_no_se_relanza_en_bucle() {
        let dir = std::env::temp_dir().join(format!("d00-inhibit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let count = dir.join("count");
        let tool = dir.join("fake-inhibit");
        std::fs::write(
            &tool,
            format!("#!/bin/sh\necho x >> '{}'\nexit 1\n", count.display()),
        )
        .unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let spawns = || {
            std::fs::read_to_string(&count)
                .unwrap_or_default()
                .lines()
                .count()
        };
        let mut inh = Inhibitor::with_tools(vec![tool.display().to_string()]);
        let t0 = Instant::now();
        let mut seen = vec![];
        for secs in [0.0, 1.0, 1.5, 4.0] {
            inh.set_at(true, t0 + Duration::from_secs_f64(secs));
            // Que el falso termine (y se anote) antes del siguiente ciclo.
            if let Some(c) = inh.child.as_mut() {
                let _ = c.wait();
            }
            seen.push(spawns());
        }
        let _ = std::fs::remove_dir_all(&dir);
        // Primer intento, su caída a 1 s (sin relanzar), aún en espera a 1,5 s y
        // reintento pasada la espera.
        assert_eq!(seen, [1, 1, 1, 2]);
    }

    #[test]
    fn sudo_e_no_escribe_en_el_home_del_usuario() {
        let owner = |v: &str| match v {
            "HOME" | "XDG_CACHE_HOME" => Some(1000),
            "XDG_STATE_HOME" => Some(0),
            _ => None,
        };
        assert_eq!(foreign_user_env(0, owner), ["HOME", "XDG_CACHE_HOME"]);
        // Como usuario normal no se toca nada.
        assert!(foreign_user_env(1000, owner).is_empty());
        // Root con su propio entorno (temporizador de sistema, sudo sin -E): nada.
        assert!(foreign_user_env(0, |_| Some(0)).is_empty());
    }

    #[test]
    fn bucle_de_caidas() {
        // Arranques normales: no se consulta.
        let (log, due) = crash_loop_check("", 10_000);
        assert!(!due);
        let (log, due) = crash_loop_check(&log, 10_002);
        let (log, due2) = crash_loop_check(&log, 10_004);
        assert!(!due && !due2);
        // Cuarto arranque en 10 min: se consulta una vez...
        let (log, due) = crash_loop_check(&log, 10_006);
        assert!(due, "{log}");
        // ...y no en cada reinicio siguiente de la ventana.
        let (log, due) = crash_loop_check(&log, 10_008);
        assert!(!due, "{log}");
        assert_eq!(
            log.lines().filter(|l| l.starts_with("s ")).count(),
            CRASH_STARTS
        );
        // Pasada la ventana, si sigue cayendo, se vuelve a consultar.
        let (log, due) = crash_loop_check(&log, 10_006 + CRASH_WINDOW);
        assert!(!due, "{log}"); // los arranques viejos ya no cuentan
        let (log, _) = crash_loop_check(&log, 10_006 + CRASH_WINDOW + 2);
        let (log, _) = crash_loop_check(&log, 10_006 + CRASH_WINDOW + 4);
        let (_, due) = crash_loop_check(&log, 10_006 + CRASH_WINDOW + 6);
        assert!(due);
        // Basura o marcas del futuro (reloj atrasado) no cuentan.
        let (_, due) = crash_loop_check("s x\ns 99999\nc 99999\nfoo\n", 50_000);
        assert!(!due);
    }

    #[test]
    fn eventos_que_interesan() {
        assert!(matches!(event_msg("monitoradded>>DP-1"), Some(Msg::Event)));
        assert!(matches!(
            event_msg("monitorremovedv2>>1,DP-1,x"),
            Some(Msg::Event)
        ));
        assert!(matches!(event_msg("configreloaded>>"), Some(Msg::Reload)));
        assert!(matches!(
            event_msg("createworkspace>>4"),
            Some(Msg::Workspace)
        ));
        assert!(matches!(
            event_msg("moveworkspace>>4,DP-1"),
            Some(Msg::Workspace)
        ));
        // Las v2 duplican a las anteriores: un solo aviso por cambio.
        assert!(event_msg("createworkspacev2>>4,4").is_none());
        assert!(event_msg("workspace>>4").is_none());
    }

    #[test]
    fn planificador_primera_consulta_y_estado() {
        assert_eq!(UpdateSchedule::new(1000, None).next_at, 1000 + UPDATE_FIRST);
        // Consulta reciente guardada: espera a que cumpla la hora.
        assert_eq!(
            UpdateSchedule::new(1000, Some(900)).next_at,
            900 + UPDATE_EVERY
        );
        // Marca en el futuro o antigua: primera consulta normal.
        assert_eq!(
            UpdateSchedule::new(1000, Some(5000)).next_at,
            1000 + UPDATE_FIRST
        );
        assert_eq!(
            UpdateSchedule::new(100_000, Some(10)).next_at,
            100_000 + UPDATE_FIRST
        );
    }

    #[test]
    fn planificador_intervalos_y_retroceso() {
        let mut s = UpdateSchedule::new(0, None);
        assert!(!s.due(UPDATE_TICK - 200));
        assert!(s.due(UPDATE_TICK));
        s.done(UPDATE_TICK, CheckOutcome::Ok);
        assert_eq!(s.next_at, UPDATE_TICK + UPDATE_EVERY);
        let t = 10_000;
        let waits: Vec<u64> = (0..6)
            .map(|_| {
                s.done(t, CheckOutcome::Failed);
                s.next_at - t
            })
            .collect();
        assert_eq!(waits, [600, 1200, 2400, 3600, 3600, 3600]);
        s.done(t, CheckOutcome::Ok);
        s.done(t, CheckOutcome::Failed);
        assert_eq!(s.next_at - t, UPDATE_RETRY);
    }

    #[test]
    fn planificador_detecta_reanudacion() {
        let mut s = UpdateSchedule::new(0, None);
        s.done(0, CheckOutcome::Ok);
        assert!(!s.due(UPDATE_TICK));
        // Suspensión de 40 min: el reloj salta; consulta en ~1 min, no en 20.
        let wake = UPDATE_TICK + 2400;
        assert!(!s.due(wake));
        assert_eq!(s.next_at, wake + UPDATE_RESUME);
        assert!(s.due(wake + UPDATE_RESUME));
    }

    #[test]
    fn consulta_larga_no_cuenta_como_suspension() {
        let mut s = UpdateSchedule::new(0, None);
        assert!(s.due(UPDATE_TICK));
        // La consulta tardó 900 s; al terminar, el siguiente despertar no es una reanudación.
        s.done(UPDATE_TICK + 900, CheckOutcome::Failed);
        let next = s.next_at;
        assert!(!s.due(UPDATE_TICK + 900 + UPDATE_TICK));
        assert_eq!(s.next_at, next);
    }

    #[test]
    fn planificador_reloj_atrasado() {
        let mut s = UpdateSchedule::new(1_000_000, None);
        s.next_at = 1_000_000 + 10 * UPDATE_EVERY;
        assert!(!s.due(1_000_000 + UPDATE_TICK));
        assert_eq!(s.next_at, 1_000_000 + UPDATE_TICK + UPDATE_EVERY);
    }

    #[test]
    fn sondeo_instala_una_vez_por_version() {
        let mut p = Probe::default();
        let newer = "999.0.0";
        assert!(
            !p.found(1000, update::CURRENT, None),
            "la versión actual no se instala"
        );
        assert!(p.found(1000, newer, None));
        // Fallo o API aún sin la versión: no se reintenta cada minuto...
        assert!(!p.found(1000 + PROBE_EVERY, newer, None));
        // ...sino pasado el margen.
        assert!(p.found(1000 + UPDATE_RETRY, newer, None));
        // Ya instalada por este proceso (falta el reinicio): nada.
        assert!(!p.found(1_000_000, newer, Some(newer)));
        // Otra versión aún más nueva: enseguida.
        assert!(p.found(1000 + UPDATE_RETRY + 1, "999.0.1", None));
    }

    #[test]
    fn sondeo_retrocede_sin_red() {
        let mut p = Probe::default();
        assert!(p.due(0));
        let waits: Vec<u64> = (0..6)
            .map(|_| {
                p.failed(1000);
                p.skip_until - 1000
            })
            .collect();
        assert_eq!(waits, [120, 240, 480, 600, 600, 600]);
        assert!(!p.due(1000 + 599));
        p.found(2000, update::CURRENT, None);
        assert!(p.due(2000));
    }

    #[test]
    fn root_lee_ajustes_de_usuario_sin_seguir_enlaces_ni_colgarse() {
        let d = std::env::temp_dir().join(format!("d00-small-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ok = d.join("settings.json");
        std::fs::write(&ok, r#"{"autoUpdate":false}"#).unwrap();
        assert!(read_small(&ok).is_some_and(|s| s.contains("autoUpdate")));
        let link = d.join("zero.json");
        std::os::unix::fs::symlink("/dev/zero", &link).unwrap();
        assert_eq!(read_small(&link), None);
        let fifo = d.join("fifo.json");
        assert!(
            Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        assert_eq!(read_small(&fifo), None);
        assert_eq!(read_small(&d.join("no-existe")), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn el_temporizador_de_root_solo_actualiza_instalaciones_de_root() {
        for k in [InstallKind::Deb, InstallKind::Rpm, InstallKind::Pacman] {
            assert!(system_kind(k), "{k:?}");
        }
        for k in [
            InstallKind::AppImage,
            InstallKind::Nix,
            InstallKind::NixSelf,
            InstallKind::Dev,
        ] {
            assert!(!system_kind(k), "{k:?}");
        }
    }

    #[test]
    fn auto_update_desactivado_por_cualquier_usuario() {
        let on = r#"{"autoUpdate": true}"#.to_string();
        let off = r#"{"lidMode":true,"autoUpdate": false}"#.to_string();
        let none = "{}".to_string();
        assert!(!auto_update_disabled(Vec::<String>::new()));
        assert!(!auto_update_disabled(vec![
            on.clone(),
            none.clone(),
            "basura".into()
        ]));
        assert!(auto_update_disabled(vec![on, off]));
    }

    #[test]
    fn las_recargas_en_bucle_se_acotan() {
        let mut l = ReloadLimiter::default();
        let t = Instant::now();
        for i in 0..ReloadLimiter::MAX {
            assert!(l.allow(t + Duration::from_millis(i as u64)), "{i}");
        }
        assert!(!l.allow(t + Duration::from_secs(1)));
        // Pasada la ventana vuelve a reaccionar.
        assert!(l.allow(t + ReloadLimiter::WINDOW + Duration::from_secs(5)));
    }

    #[test]
    fn sin_tapa_o_sin_modo_tapa_se_sondea_despacio() {
        assert_eq!(poll_interval(true, true), POLL);
        assert_eq!(poll_interval(true, false), POLL_IDLE);
        assert_eq!(poll_interval(false, true), POLL_IDLE);
    }

    #[test]
    fn el_mismo_error_no_se_repite_en_el_log() {
        let mut l = ErrLog::default();
        let t = Instant::now();
        let e: Result<(), String> = Err("x".into());
        assert!(l.should_log(&e, t));
        assert!(!l.should_log(&e, t + Duration::from_secs(10)));
        assert!(l.should_log(&Err("y".into()), t + Duration::from_secs(11)));
        assert!(l.should_log(&Err("y".into()), t + Duration::from_secs(400)));
        assert_eq!(l.fails, 4);
        assert!(!l.should_log(&Ok(()), t));
        assert_eq!(l.fails, 0);
        assert!(l.should_log(&e, t));
    }
}
