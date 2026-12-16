//! Modo tapa ("clamshell"), al estilo Windows.
//!
//! El estado deseado se recalcula entero en cada `tick` a partir de dos datos — la tapa
//! y qué monitores externos hay activos — de modo que un evento perdido nunca deja el
//! sistema en un estado incorrecto:
//!
//! | Tapa    | Externo activo | Pantalla interna                       |
//! |---------|----------------|----------------------------------------|
//! | cerrada | sí             | desactivada (el externo queda único)   |
//! | cerrada | no             | activa con DPMS apagado (nunca 0 salidas) |
//! | abierta | —              | activa y encendida                      |
//!
//! Solo se reactiva la pantalla interna con la tapa abierta si la desactivamos nosotros
//! (o si la tapa acaba de abrirse), para respetar a quien la apague a propósito.
//! El DPMS solo se enciende si lo apagamos nosotros, para no pelear con hypridle.
//!
//! Anti-parpadeo (cable que se desconecta y vuelve en un segundo):
//! - con la tapa cerrada, si el externo desaparece se espera `GRACE` antes de reactivar la
//!   interna (si vuelve antes, no se toca nada);
//! - el bloqueo solo se lanza cuando las salidas llevan `SETTLE` sin cambios, y nunca si
//!   ya hay un bloqueador en marcha (hyprlock aborta si las salidas cambian al arrancar).

use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::config;
use crate::ipc::{Hyprland, MonitorCmd};
use crate::lid::{self, Lid};
use crate::monitor::Monitor;
use crate::settings::Settings;

/// Configuración de la pantalla interna para poder restaurarla tal cual.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SavedOutput {
    output: String,
    mode: String,
    position: String,
    scale: f64,
    transform: u8,
    vrr: bool,
}

impl SavedOutput {
    fn from_monitor(m: &Monitor) -> Self {
        Self {
            output: m.output_id(),
            mode: crate::modes::output_mode(m),
            position: format!("{}x{}", m.x, m.y),
            scale: m.scale,
            transform: m.transform,
            vrr: m.vrr,
        }
    }

    fn fallback(m: &Monitor) -> Self {
        Self {
            output: m.output_id(),
            mode: "preferred".into(),
            position: "auto".into(),
            scale: 1.0,
            transform: 0,
            vrr: false,
        }
    }

    /// Corrige valores imposibles (estado corrupto u obsoleto) que dejarían la pantalla
    /// sin imagen: modo vacío, posición mal formada, escala no válida.
    fn sanitized(mut self) -> Self {
        let pos_ok = self.position == "auto"
            || self
                .position
                .split_once('x')
                .is_some_and(|(x, y)| x.parse::<i32>().is_ok() && y.parse::<i32>().is_ok());
        if !pos_ok {
            self.position = "auto".into();
        }
        if self.mode.trim().is_empty() {
            self.mode = "preferred".into();
        }
        if !self.scale.is_finite() || self.scale <= 0.0 {
            self.scale = 1.0;
        }
        if self.transform > 7 {
            self.transform = 0;
        }
        self
    }

    fn cmd(&self) -> MonitorCmd {
        MonitorCmd {
            lua: self.to_lua(),
            classic: format!(
                "{},{},{},{},transform,{},vrr,{}",
                self.output,
                self.mode,
                self.position,
                self.scale,
                self.transform,
                u8::from(self.vrr)
            ),
        }
    }

    fn to_lua(&self) -> String {
        format!(
            "hl.monitor({{ output = {}, mode = {}, position = {}, scale = {}, transform = {}, vrr = {}, disabled = false }})",
            crate::ipc::lua_quote(&self.output),
            crate::ipc::lua_quote(&self.mode),
            crate::ipc::lua_quote(&self.position),
            self.scale,
            self.transform,
            u8::from(self.vrr)
        )
    }
}

/// Estado persistente (sobrevive a reinicios del daemon).
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct State {
    disabled_by_us: bool,
    dpms_off_by_us: bool,
    /// Pantallas que duplicaban la interna y dejamos de duplicar al cerrar la tapa.
    unmirrored: Vec<String>,
    saved: Option<SavedOutput>,
}

fn state_path() -> PathBuf {
    // Vacía cuenta como no definida, igual que en el preludio Lua de la tapa (config.rs).
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    base.join("display00").join("clamshell.json")
}

/// Espera antes de reactivar la interna (tapa cerrada) cuando desaparece el externo.
pub const GRACE: Duration = Duration::from_secs(3);
/// Tiempo sin altas/bajas de salidas antes de lanzar el bloqueo.
pub const SETTLE: Duration = Duration::from_millis(1500);
/// Espera máxima entre reintentos cuando Hyprland rechaza una acción del modo tapa.
const RETRY_MAX: Duration = Duration::from_secs(5);

/// Espera antes de reintentar tras `failures` ticks seguidos con error (1 s, 2 s, 4 s, 5 s…).
fn retry_backoff(failures: u32) -> Duration {
    Duration::from_secs(1 << failures.saturating_sub(1).min(4)).min(RETRY_MAX)
}

pub struct Clamshell {
    hypr: Hyprland,
    state: State,
    /// Último contenido escrito en disco (para no reescribir el estado sin cambios).
    last_saved: Option<String>,
    last_lid: Option<Lid>,
    /// Último conjunto de salidas visto (nombre, desactivada) y cuándo cambió.
    outputs: Vec<(String, bool)>,
    changed_at: Instant,
    /// Desde cuándo no hay externo activo (None si lo hay).
    absent_since: Option<Instant>,
    /// Hay un bloqueo por lanzar cuando las salidas se asienten.
    lock_pending: bool,
    /// Cuándo hace falta volver a evaluar sin esperar a otro evento.
    wake: Option<Instant>,
    /// Ticks seguidos con error (para espaciar los reintentos).
    failures: u32,
}

impl Clamshell {
    pub fn new(hypr: Hyprland) -> Self {
        let state = std::fs::read_to_string(state_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self {
            hypr,
            state,
            last_saved: None,
            last_lid: None,
            outputs: Vec::new(),
            changed_at: Instant::now(),
            absent_since: None,
            lock_pending: false,
            wake: None,
            failures: 0,
        }
    }

    /// Hyprland ha anunciado un alta/baja de salida: reinicia el reloj de estabilidad.
    pub fn note_outputs_event(&mut self) {
        self.changed_at = Instant::now();
    }

    /// Instante en que hay que volver a llamar a `tick` (fin de gracia o de asentamiento).
    pub fn next_wake(&self) -> Option<Instant> {
        self.wake
    }

    /// Último estado de tapa visto (para detectar cambios con lecturas baratas).
    pub fn last_lid(&self) -> Option<Lid> {
        self.last_lid
    }

    fn save(&mut self) {
        let Ok(json) = serde_json::to_string_pretty(&self.state) else {
            return;
        };
        if self.last_saved.as_deref() == Some(json.as_str()) {
            return;
        }
        let p = state_path();
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = p.with_extension("json.new");
        match crate::config::write_synced(&tmp, json.as_bytes())
            .and_then(|()| std::fs::rename(&tmp, &p))
        {
            Ok(()) => self.last_saved = Some(json),
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                log(&format!("no se pudo guardar el estado del modo tapa: {e}"));
            }
        }
    }

    fn dpms(&self, m: &Monitor, on: bool) -> Result<(), String> {
        self.hypr.dpms(&m.name, on)
    }

    fn enable_internal(&mut self, m: &Monitor) -> Result<(), String> {
        let saved = self.state.saved.clone().map(SavedOutput::sanitized);
        let fallback = SavedOutput::fallback(m);
        let cfg = saved.clone().unwrap_or_else(|| fallback.clone());
        log(&format!(
            "activando {} ({} en {})",
            m.name, cfg.mode, cfg.position
        ));
        let mut applied = self.hypr.apply_monitor_cmds(&[cfg.cmd()]);
        // Hyprland necesita un instante para recrear la salida antes de aceptar DPMS.
        sleep(Duration::from_millis(500));
        // Si el modo guardado ya no es válido, la salida puede seguir apagada: se reintenta
        // con el modo preferido (nunca quedarse sin imagen por una configuración vieja).
        let still_off = applied.is_ok()
            && self
                .hypr
                .monitors()
                .is_ok_and(|ms| ms.iter().any(|x| x.name == m.name && x.disabled));
        if (applied.is_err() || still_off) && saved.is_some() {
            log(&format!(
                "la configuración guardada de {} no se aplicó: se usa el modo preferido",
                m.name
            ));
            applied = self.hypr.apply_monitor_cmds(&[fallback.cmd()]);
            self.state.saved = None;
            sleep(Duration::from_millis(500));
        }
        applied?;
        self.state.disabled_by_us = false;
        Ok(())
    }

    fn disable_internal(&mut self, m: &Monitor, monitors: &[Monitor]) -> Result<(), String> {
        // Las pantallas que duplican la interna se quedarían sin imagen: pasan a ser
        // pantallas normales en su lugar, y se recuerdan para volver a duplicar al abrir.
        for ext in monitors
            .iter()
            .filter(|e| !e.disabled && e.mirror.as_deref() == Some(m.name.as_str()))
        {
            log(&format!(
                "{} deja de duplicar {} mientras la tapa esté cerrada",
                ext.name, m.name
            ));
            let mut e = ext.clone();
            e.mirror = None;
            (e.x, e.y) = (m.x, m.y);
            config::apply_partial(&self.hypr, &[e])?;
            self.note_unmirrored(&ext.name);
        }
        log(&format!(
            "desactivando {} (tapa cerrada con monitor externo)",
            m.name
        ));
        self.hypr.apply_monitor_cmds(&[MonitorCmd {
            lua: format!(
                "hl.monitor({{ output = {}, disabled = true }})",
                crate::ipc::lua_quote(&m.output_id())
            ),
            classic: format!("{},disable", m.output_id()),
        }])?;
        self.state.disabled_by_us = true;
        self.state.dpms_off_by_us = false;
        Ok(())
    }

    /// Anota una pantalla que duplicaba la interna, para volver a duplicarla al abrir.
    pub fn note_unmirrored(&mut self, name: &str) {
        if !self.state.unmirrored.iter().any(|n| n == name) {
            self.state.unmirrored.push(name.to_string());
            self.save();
        }
    }

    /// Tapa abierta y pantalla interna activa: restaurar los espejos pendientes.
    fn remirror(&mut self) -> Result<(), String> {
        if self.state.unmirrored.is_empty() {
            return Ok(());
        }
        let monitors = self.hypr.monitors()?;
        let Some(internal) = monitors.iter().find(|m| m.is_internal() && !m.disabled) else {
            return Ok(());
        };
        // Las que no se pudieron aplicar (Hyprland ocupado, recargando...) siguen
        // pendientes para el próximo intento; las no conectadas se olvidan.
        let mut result = Ok(());
        let mut left = Vec::new();
        for name in std::mem::take(&mut self.state.unmirrored) {
            if result.is_err() {
                left.push(name);
                continue;
            }
            if let Some(ext) = monitors.iter().find(|m| m.name == name && !m.disabled) {
                log(&format!("{} vuelve a duplicar {}", ext.name, internal.name));
                let mut e = ext.clone();
                e.mirror = Some(internal.name.clone());
                if let Err(err) = config::apply_partial(&self.hypr, &[e]) {
                    result = Err(err);
                    left.push(name);
                }
            }
        }
        self.state.unmirrored = left;
        self.save();
        result
    }

    /// Se ha desactivado el modo tapa: deshacer lo que hubiéramos hecho.
    pub fn release(&mut self) -> Result<(), String> {
        self.last_lid = lid::state();
        self.lock_pending = false;
        self.wake = None;
        if !self.state.disabled_by_us && !self.state.dpms_off_by_us {
            return self.remirror();
        }
        let monitors = self.hypr.monitors()?;
        let Some(internal) = monitors.iter().find(|m| m.is_internal()).cloned() else {
            // Sin pantalla interna no hay nada que restaurar: no dejar marcas huérfanas.
            self.state.dpms_off_by_us = false;
            self.state.disabled_by_us = false;
            self.save();
            return Ok(());
        };
        log("modo tapa desactivado: restaurando la pantalla interna");
        let mut active = !internal.disabled;
        if internal.disabled && self.state.disabled_by_us {
            self.enable_internal(&internal)?;
            active = true;
        }
        // DPMS solo sobre una salida activa (sobre una desactivada Hyprland da error).
        if active {
            self.dpms(&internal, true)?;
        }
        self.state.dpms_off_by_us = false;
        self.state.disabled_by_us = false;
        self.save();
        self.remirror()
    }

    /// Recalcula y aplica el estado deseado.
    pub fn tick(&mut self) -> Result<(), String> {
        // Si algo falla no se queda un despertar vencido (bucle activo): se reintenta en 1 s.
        let retry = self
            .wake
            .take()
            .map(|_| Instant::now() + Duration::from_secs(1));
        let Some(lid) = lid::state() else {
            // Sin tapa legible: si teníamos la interna desactivada o con DPMS apagado, no se
            // puede saber si sigue cerrada, así que se devuelve a su estado normal.
            if self.state.disabled_by_us || self.state.dpms_off_by_us {
                log("no se puede leer la tapa: se restaura la pantalla interna");
                return self.release();
            }
            return Ok(());
        };
        let lid_changed = self.last_lid.is_some_and(|l| l != lid);
        self.last_lid = Some(lid);
        if lid_changed {
            log(&format!(
                "tapa {}",
                if lid == Lid::Closed {
                    "cerrada"
                } else {
                    "abierta"
                }
            ));
        }

        let monitors = match self.hypr.monitors() {
            Ok(m) => m,
            Err(e) => {
                self.wake = retry; // no perder el despertar pendiente por un fallo puntual
                return Err(e);
            }
        };
        let Some(internal) = monitors.iter().find(|m| m.is_internal()).cloned() else {
            return Ok(());
        };
        // Un externo sin resolución (aún sin modo) no cuenta: no hay imagen en él.
        let external_active = monitors.iter().any(|m| {
            !m.is_internal() && !m.is_virtual() && !m.disabled && m.width > 0 && m.height > 0
        });
        // Si la interna está activa, ya no la tenemos desactivada nosotros (reinicio de
        // Hyprland, recarga o estado obsoleto en disco).
        if !internal.disabled && self.state.disabled_by_us {
            self.state.disabled_by_us = false;
            self.save();
        }

        let now = Instant::now();
        let mut outputs: Vec<(String, bool)> = monitors
            .iter()
            .map(|m| (m.name.clone(), m.disabled))
            .collect();
        outputs.sort_unstable();
        if outputs != self.outputs {
            self.outputs = outputs;
            self.changed_at = now;
        }
        if external_active {
            self.absent_since = None;
        } else {
            self.absent_since.get_or_insert(now);
        }
        if lid == Lid::Closed && !external_active {
            // Bloquear al cerrar sin externo, o si el externo desaparece con la tapa cerrada.
            self.lock_pending |= lid_changed || internal.disabled;
        } else {
            self.lock_pending = false;
        }

        // Recordar la configuración de la interna mientras está activa.
        if !internal.disabled {
            let current = SavedOutput::from_monitor(&internal);
            if self.state.saved.as_ref() != Some(&current) {
                self.state.saved = Some(current);
                self.save();
            }
        }

        let actions = decide_timed(
            &Input {
                lid,
                lid_changed,
                external_active,
                internal_disabled: internal.disabled,
                internal_dpms_on: internal.dpms_status,
                disabled_by_us: self.state.disabled_by_us,
                dpms_off_by_us: self.state.dpms_off_by_us,
            },
            &Timing {
                external_absent: self
                    .absent_since
                    .map_or(Duration::ZERO, |t| now.saturating_duration_since(t)),
                stable_for: now.saturating_duration_since(self.changed_at),
                lock_pending: self.lock_pending,
            },
        );
        let mut internal_off = internal.disabled;
        let mut result = Ok(());
        for action in actions {
            let r = match action {
                Action::Lock => {
                    self.lock_pending = false;
                    lock_session(&self.hypr);
                    Ok(())
                }
                Action::Disable => self.disable_internal(&internal, &monitors),
                Action::Enable => {
                    if lid == Lid::Closed {
                        log("no queda ningún monitor externo: restaurando la pantalla interna");
                    }
                    self.enable_internal(&internal).map(|_| {
                        internal_off = false;
                        self.changed_at = Instant::now();
                    })
                }
                Action::DpmsOff => self.dpms(&internal, false).map(|_| {
                    self.state.dpms_off_by_us = true;
                }),
                Action::DpmsOn => self.dpms(&internal, true).map(|_| {
                    self.state.dpms_off_by_us = false;
                }),
            };
            if r.is_err() {
                result = r;
                break;
            }
        }
        // ¿Cuándo hay que volver a mirar sin que llegue ningún evento?
        let after = Instant::now();
        self.wake = if !external_active && (lid == Lid::Closed || internal_off) {
            if internal_off {
                let absent = self
                    .absent_since
                    .map_or(Duration::ZERO, |t| after.saturating_duration_since(t));
                Some(GRACE.saturating_sub(absent))
            } else if self.lock_pending {
                Some(SETTLE.saturating_sub(after.saturating_duration_since(self.changed_at)))
            } else {
                None
            }
            .map(|d| after + d.max(Duration::from_millis(250)))
        } else {
            None
        };
        if result.is_ok() && lid == Lid::Open {
            result = self.remirror();
        }
        // Si Hyprland rechaza la acción, reintentarla cada 250 ms lanzaría hyprctl sin
        // descanso mientras dure el fallo: se espacia (1, 2, 4 s, máximo 5 s).
        if result.is_err() {
            self.failures = self.failures.saturating_add(1);
            self.wake = self
                .wake
                .map(|w| w.max(after + retry_backoff(self.failures)));
        } else {
            self.failures = 0;
        }
        self.save();
        result
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Lock,
    Disable,
    Enable,
    DpmsOff,
    DpmsOn,
}

#[derive(Debug, Clone, Copy)]
pub struct Input {
    pub lid: Lid,
    pub lid_changed: bool,
    pub external_active: bool,
    pub internal_disabled: bool,
    pub internal_dpms_on: bool,
    pub disabled_by_us: bool,
    pub dpms_off_by_us: bool,
}

/// Decisión pura (sin efectos): qué hacer con la pantalla interna.
pub fn decide(i: &Input) -> Vec<Action> {
    use Action::*;
    match i.lid {
        Lid::Closed if i.external_active => {
            if i.internal_disabled {
                vec![]
            } else {
                vec![Disable]
            }
        }
        // Sin externo: la interna debe existir (nunca dejar Hyprland sin salidas),
        // pero apagada porque la tapa está cerrada.
        // Se bloquea al cerrar la tapa o si el externo desaparece con la tapa cerrada.
        Lid::Closed => {
            let mut a = Vec::new();
            if i.lid_changed || i.internal_disabled {
                a.push(Lock);
            }
            if i.internal_disabled {
                a.extend([Enable, DpmsOff]);
            } else if i.internal_dpms_on {
                a.push(DpmsOff);
            }
            a
        }
        Lid::Open => {
            if i.internal_disabled && (i.disabled_by_us || i.lid_changed) {
                vec![Enable, DpmsOn]
            } else if !i.internal_disabled
                && !i.internal_dpms_on
                && (i.dpms_off_by_us || i.lid_changed)
            {
                vec![DpmsOn]
            } else {
                vec![]
            }
        }
    }
}

/// Datos de tiempo para `decide_timed` (inyectables en los tests).
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// Cuánto lleva sin haber ningún externo activo.
    pub external_absent: Duration,
    /// Cuánto llevan las salidas sin altas/bajas.
    pub stable_for: Duration,
    /// Hay un bloqueo pendiente de lanzar.
    pub lock_pending: bool,
}

/// `decide` más el anti-parpadeo: con la tapa cerrada y sin externo, la interna no se
/// reactiva hasta pasado `GRACE`, y el bloqueo (`Lock`) solo sale cuando está pendiente,
/// la interna ya está activa y las salidas llevan `SETTLE` quietas. El `Lock` de `decide`
/// se sustituye por esta lógica.
pub fn decide_timed(i: &Input, t: &Timing) -> Vec<Action> {
    if i.lid == Lid::Closed && !i.external_active && i.internal_disabled {
        // El externo ha desaparecido (quizá solo un segundo): esperar antes de tocar nada.
        return if t.external_absent >= GRACE {
            vec![Action::Enable, Action::DpmsOff]
        } else {
            vec![]
        };
    }
    // Tapa abierta, interna desactivada a mano y sin ningún externo: Hyprland se quedaría
    // sin salidas reales (pantalla en negro). Pasada la gracia, se reactiva la interna.
    if i.lid == Lid::Open
        && !i.external_active
        && i.internal_disabled
        && !i.disabled_by_us
        && !i.lid_changed
    {
        return if t.external_absent >= GRACE {
            vec![Action::Enable, Action::DpmsOn]
        } else {
            vec![]
        };
    }
    let mut a: Vec<Action> = decide(i)
        .into_iter()
        .filter(|a| *a != Action::Lock)
        .collect();
    if i.lid == Lid::Closed && !i.external_active && t.lock_pending && t.stable_for >= SETTLE {
        a.push(Action::Lock);
    }
    a
}

/// ¿Hay un proceso con este nombre (`comm`)? Lee /proc, sin lanzar procesos.
fn process_running(name: &str) -> bool {
    let name: String = name.chars().take(15).collect(); // `comm` se trunca a 15
    std::fs::read_dir("/proc").is_ok_and(|d| {
        d.flatten().any(|e| {
            e.file_name()
                .to_string_lossy()
                .bytes()
                .all(|b| b.is_ascii_digit())
                && std::fs::read_to_string(e.path().join("comm"))
                    .is_ok_and(|c| c.trim_end() == name)
        })
    })
}

/// Línea a ejecutar para bloquear: el comando del usuario y, si falla (sin manejador de
/// bloqueo, `loginctl` ausente...) y `hyprlock` existe, `hyprlock` como alternativa.
fn lock_command_line(command: &str, program: &str, has_hyprlock: impl Fn() -> bool) -> String {
    if program != "hyprlock" && has_hyprlock() {
        format!("{command} || exec hyprlock")
    } else {
        command.to_string()
    }
}

/// Bloquea la sesión según los ajustes. `setsid -f` desacopla el bloqueador para que
/// el daemon no espere por él ni lo arrastre si se reinicia.
fn lock_session(hypr: &Hyprland) {
    let settings = Settings::load();
    if !settings.lock_on_lid_close || settings.lock_command.trim().is_empty() {
        return;
    }
    let program = settings
        .lock_command
        .split_whitespace()
        .next()
        .and_then(|p| p.rsplit('/').next())
        .unwrap_or("");
    if process_running("hyprlock") || (!program.is_empty() && process_running(program)) {
        log("ya hay un bloqueo en marcha: no se lanza otro");
        return;
    }
    let command = lock_command_line(&settings.lock_command, program, || {
        crate::service::which("hyprlock").is_some()
    });
    log(&format!("bloqueando sesión: {command}"));
    if let Err(e) = spawn_lock(&command, &hypr.session_env()) {
        log(&format!("error al bloquear: {e}"));
    }
}

/// Lanza la línea de bloqueo con el entorno de la sesión de Hyprland, desligada del
/// daemon (sesión propia y en segundo plano: un reinicio del daemon no la mata). Sin el
/// programa `setsid`: el de BusyBox (Alpine) no admite `-f`.
fn spawn_lock(command: &str, env: &[(&str, String)]) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    let mut cmd = std::process::Command::new("sh");
    cmd.args(["-c", r#"sh -c "$1" &"#, "sh", command])
        .envs(env.iter().map(|(k, v)| (*k, v)))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // SAFETY: entre fork y exec solo se llama a setsid (async-signal-safe).
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let status = cmd.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("sh terminó con {status}")))
    }
}

fn load_state() -> Option<State> {
    serde_json::from_str(&std::fs::read_to_string(state_path()).ok()?).ok()
}

fn held_saved(m: &Monitor) -> Option<SavedOutput> {
    if !(m.is_internal() && m.disabled) {
        return None;
    }
    let state = load_state()?;
    let saved = state.saved?;
    (state.disabled_by_us && saved.output == m.output_id()).then_some(saved)
}

/// ¿Está esta salida desactivada por el modo tapa (y no por decisión del usuario)?
pub fn is_held(m: &Monitor) -> bool {
    held_saved(m).is_some()
}

/// El monitor "como debería estar": si el modo tapa lo tiene desactivado, devuelve su
/// configuración real (la de antes de cerrar la tapa) y activo. Si no, tal cual.
pub fn effective(m: &Monitor) -> Monitor {
    let Some(saved) = held_saved(m) else {
        return m.clone();
    };
    let mut e = m.clone();
    e.disabled = false;
    e.scale = saved.scale;
    e.transform = saved.transform;
    e.vrr = saved.vrr;
    if let Some((x, y)) = saved.position.split_once('x')
        && let (Ok(x), Ok(y)) = (x.parse(), y.parse())
    {
        (e.x, e.y) = (x, y);
    }
    if let Some((res, hz)) = saved.mode.split_once('@')
        && let Some((w, h)) = res.split_once('x')
        && let (Ok(w), Ok(h), Ok(hz)) = (w.parse(), h.parse(), hz.parse())
    {
        (e.width, e.height, e.refresh_rate) = (w, h, hz);
    }
    e
}

/// Escribe en el registro (stderr → journal). Nunca falla: `eprintln!` entra en pánico
/// si stderr da error (terminal cerrada al salir de la sesión, journald caído...).
pub fn log(msg: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "[Display00] {msg}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;

    #[test]
    fn los_reintentos_tras_un_error_se_espacian() {
        let w: Vec<u64> = (1..=7).map(|n| retry_backoff(n).as_secs()).collect();
        assert_eq!(w, [1, 2, 4, 5, 5, 5, 5]);
        assert_eq!(retry_backoff(u32::MAX), RETRY_MAX);
    }

    fn base() -> Input {
        Input {
            lid: Lid::Open,
            lid_changed: false,
            external_active: false,
            internal_disabled: false,
            internal_dpms_on: true,
            disabled_by_us: false,
            dpms_off_by_us: false,
        }
    }

    #[test]
    fn bloqueo_con_alternativa() {
        assert_eq!(
            lock_command_line("loginctl lock-session", "loginctl", || true),
            "loginctl lock-session || exec hyprlock"
        );
        assert_eq!(
            lock_command_line("loginctl lock-session", "loginctl", || false),
            "loginctl lock-session"
        );
        assert_eq!(
            lock_command_line("hyprlock", "hyprlock", || true),
            "hyprlock"
        );
    }

    /// Regresión: el servicio arranca sin `WAYLAND_DISPLAY` y el bloqueador la necesita.
    #[test]
    fn el_bloqueador_recibe_el_entorno_de_la_sesion() {
        let out = std::env::temp_dir().join(format!("d00-lockenv-{}", std::process::id()));
        let _ = std::fs::remove_file(&out);
        let cmd = format!(
            "printf '%s|%s' \"$WAYLAND_DISPLAY\" \"$HYPRLAND_INSTANCE_SIGNATURE\" > '{}'",
            out.display()
        );
        let env = [
            ("WAYLAND_DISPLAY", "wayland-9".to_string()),
            ("HYPRLAND_INSTANCE_SIGNATURE", "sig".to_string()),
        ];
        spawn_lock(&cmd, &env).unwrap();
        // `setsid -f` no espera al hijo.
        let mut got = String::new();
        for _ in 0..100 {
            got = std::fs::read_to_string(&out).unwrap_or_default();
            if !got.is_empty() {
                break;
            }
            sleep(Duration::from_millis(20));
        }
        let _ = std::fs::remove_file(&out);
        assert_eq!(got, "wayland-9|sig");
    }

    #[test]
    fn abierta_y_normal_no_hace_nada() {
        assert_eq!(decide(&base()), vec![]);
    }

    #[test]
    fn cerrar_con_externo_desactiva_interna() {
        let i = Input {
            lid: Lid::Closed,
            lid_changed: true,
            external_active: true,
            ..base()
        };
        assert_eq!(decide(&i), vec![Disable]);
    }

    #[test]
    fn cerrada_con_externo_e_interna_ya_desactivada_es_estable() {
        let i = Input {
            lid: Lid::Closed,
            external_active: true,
            internal_disabled: true,
            disabled_by_us: true,
            ..base()
        };
        assert_eq!(decide(&i), vec![]);
    }

    #[test]
    fn cerrada_y_se_apaga_el_externo_restaura_interna_apagada() {
        // El caso crítico: nunca dejar Hyprland sin salidas.
        let i = Input {
            lid: Lid::Closed,
            external_active: false,
            internal_disabled: true,
            disabled_by_us: true,
            ..base()
        };
        assert_eq!(decide(&i), vec![Lock, Enable, DpmsOff]);
    }

    #[test]
    fn cerrada_sin_externo_y_vuelve_el_externo() {
        let i = Input {
            lid: Lid::Closed,
            external_active: true,
            internal_dpms_on: false,
            dpms_off_by_us: true,
            ..base()
        };
        assert_eq!(decide(&i), vec![Disable]);
    }

    #[test]
    fn cerrar_sin_externo_bloquea_y_apaga_el_panel() {
        let i = Input {
            lid: Lid::Closed,
            lid_changed: true,
            ..base()
        };
        assert_eq!(decide(&i), vec![Lock, DpmsOff]);
    }

    #[test]
    fn cerrada_sin_externo_ya_apagada_es_estable() {
        let i = Input {
            lid: Lid::Closed,
            internal_dpms_on: false,
            dpms_off_by_us: true,
            ..base()
        };
        assert_eq!(decide(&i), vec![]);
    }

    #[test]
    fn abrir_tras_modo_externo_restaura_interna() {
        let i = Input {
            lid: Lid::Open,
            lid_changed: true,
            external_active: true,
            internal_disabled: true,
            disabled_by_us: true,
            ..base()
        };
        assert_eq!(decide(&i), vec![Enable, DpmsOn]);
    }

    #[test]
    fn abrir_tras_cerrar_sin_externo_enciende_panel() {
        let i = Input {
            lid: Lid::Open,
            lid_changed: true,
            internal_dpms_on: false,
            dpms_off_by_us: true,
            ..base()
        };
        assert_eq!(decide(&i), vec![DpmsOn]);
    }

    #[test]
    fn respeta_interna_desactivada_a_mano_con_tapa_abierta() {
        let i = Input {
            internal_disabled: true,
            disabled_by_us: false,
            external_active: true,
            ..base()
        };
        assert_eq!(decide(&i), vec![]);
    }

    #[test]
    fn cerrar_con_externo_no_bloquea() {
        let i = Input {
            lid: Lid::Closed,
            lid_changed: true,
            external_active: true,
            ..base()
        };
        assert!(!decide(&i).contains(&Lock));
    }

    #[test]
    fn panel_reencendido_con_tapa_cerrada_se_apaga_sin_rebloquear() {
        let i = Input {
            lid: Lid::Closed,
            internal_dpms_on: true,
            ..base()
        };
        assert_eq!(decide(&i), vec![DpmsOff]);
    }

    #[test]
    fn no_pelea_con_hypridle() {
        // Panel apagado por inactividad (no por nosotros) con la tapa abierta: no tocar.
        let i = Input {
            internal_dpms_on: false,
            dpms_off_by_us: false,
            ..base()
        };
        assert_eq!(decide(&i), vec![]);
    }

    fn closed_no_ext() -> Input {
        Input {
            lid: Lid::Closed,
            ..base()
        }
    }

    const fn t(absent_ms: u64, stable_ms: u64, pending: bool) -> Timing {
        Timing {
            external_absent: Duration::from_millis(absent_ms),
            stable_for: Duration::from_millis(stable_ms),
            lock_pending: pending,
        }
    }

    #[test]
    fn gracia_antes_de_reactivar_la_interna() {
        let i = Input {
            internal_disabled: true,
            disabled_by_us: true,
            ..closed_no_ext()
        };
        assert_eq!(decide_timed(&i, &t(1000, 0, true)), vec![]);
        assert_eq!(decide_timed(&i, &t(2999, 5000, true)), vec![]);
        assert_eq!(decide_timed(&i, &t(3000, 0, true)), vec![Enable, DpmsOff]);
    }

    #[test]
    fn el_bloqueo_espera_a_que_las_salidas_se_asienten() {
        let i = Input {
            lid_changed: true,
            ..closed_no_ext()
        };
        assert_eq!(decide_timed(&i, &t(0, 200, true)), vec![DpmsOff]);
        assert_eq!(decide_timed(&i, &t(0, 1500, true)), vec![DpmsOff, Lock]);
        // Sin bloqueo pendiente no se bloquea nunca.
        assert_eq!(decide_timed(&i, &t(0, 9000, false)), vec![DpmsOff]);
    }

    #[test]
    fn no_bloquea_con_externo_ni_con_tapa_abierta() {
        let ext = Input {
            external_active: true,
            ..closed_no_ext()
        };
        assert!(!decide_timed(&ext, &t(0, 9000, true)).contains(&Lock));
        assert!(!decide_timed(&base(), &t(0, 9000, true)).contains(&Lock));
    }

    #[test]
    fn el_externo_vuelve_dentro_de_la_gracia_no_hace_nada_raro() {
        // Interna ya desactivada y externo de vuelta: estable, sin acciones ni bloqueo.
        let i = Input {
            external_active: true,
            internal_disabled: true,
            disabled_by_us: true,
            ..closed_no_ext()
        };
        assert_eq!(decide_timed(&i, &t(0, 100, false)), vec![]);
    }

    #[test]
    fn tras_reactivar_la_interna_el_bloqueo_espera_el_asentamiento() {
        // Tras `Enable` la interna está activa y el reloj de estabilidad se reinicia.
        let i = closed_no_ext();
        assert_eq!(decide_timed(&i, &t(5000, 0, true)), vec![DpmsOff]);
        assert_eq!(decide_timed(&i, &t(5000, 1500, true)), vec![DpmsOff, Lock]);
    }
}
