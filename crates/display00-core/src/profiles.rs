//! Memoria de monitores y perfiles (`~/.config/display00/monitors.json`).
//!
//! - **Por monitor** (identificado por su EDID: fabricante + modelo + nº de serie) se
//!   recuerdan resolución, refresco, escala, rotación y VRR.
//! - **Por combinación de monitores conectados** se recuerda la disposición completa
//!   (posiciones y cuáles están activos), porque una posición solo tiene sentido respecto
//!   a los demás monitores.
//!
//! Al cambiar el conjunto de monitores conectados:
//! 1. Si esa combinación ya tiene perfil, se restaura tal cual.
//! 2. Si no, cada monitor conocido recupera su configuración y cada monitor nuevo recibe
//!    la máxima resolución con la máxima tasa de refresco. Los que no estaban antes
//!    vuelven a su última posición si está libre y, si no, se colocan a la derecha; al
//!    final se cierran los huecos horizontales (ver `close_gaps`). El resultado se guarda
//!    como perfil de esa combinación.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::clamshell;
use crate::config;
use crate::monitor::Monitor;

/// Identificador estable de un monitor, sacado de su EDID: la descripción (fabricante,
/// modelo y nº de serie) o, en gemelos sin nº de serie, la descripción con el nº de serie
/// del EDID o el puerto (ver [`physical`]). No es el conector (`DP-1`, que cambia al
/// enchufarlo en otro puerto): los dos son texto y confundirlos no debe compilar. En el
/// JSON es una cadena sin más.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MonitorId(String);

impl MonitorId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for MonitorId {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl From<&str> for MonitorId {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

/// Para buscar en los mapas de [`Db`] con un `&str`.
impl std::borrow::Borrow<str> for MonitorId {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for MonitorId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl PartialEq<str> for MonitorId {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for MonitorId {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl PartialEq<String> for MonitorId {
    fn eq(&self, other: &String) -> bool {
        &self.0 == other
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorConf {
    pub width: u32,
    pub height: u32,
    pub refresh: f64,
    pub scale: f64,
    pub transform: u8,
    pub vrr: bool,
}

impl MonitorConf {
    pub fn of(m: &Monitor) -> Self {
        // Modeline elegido en la app: se recuerda su refresco real (~59,93), que no está en
        // la lista de modos, para que al reaplicarlo se regenere el mismo modeline.
        let refresh = m
            .modeline_ok
            .then(|| crate::modes::parse_modeline(&crate::modes::output_mode(m)))
            .flatten()
            .map_or(m.refresh_rate, |(_, _, hz)| hz);
        Self {
            width: m.width,
            height: m.height,
            refresh,
            scale: m.scale,
            transform: m.transform,
            vrr: m.vrr,
        }
    }

    fn apply_to(&self, m: &mut Monitor) {
        // Valores imposibles (fichero editado o corrupto): se conserva lo que hay en vivo.
        let refresh_ok = Monitor::refresh_ok(self.refresh);
        // Modeline HDMI ya en uso (~59,93 Hz, ver `modes`): si lo recordado es el mismo modo
        // (incluido el nominal, 60, que guardaban las versiones anteriores), se conserva.
        let live = (m.width, m.height, m.refresh_rate);
        let live_modeline = crate::modes::output_mode(m).starts_with("modeline ");
        // Un modo que el monitor ya no ofrece (con la tolerancia de 119,98 ≈ 120 y de los
        // modelines propios de HDMI) se sustituye por el mejor disponible.
        let offered = m.available_modes.is_empty()
            || m.available_modes.iter().any(|s| {
                crate::modes::parse_mode(s).is_some_and(|(w, h, hz)| {
                    w == self.width
                        && h == self.height
                        && (!refresh_ok || (hz - self.refresh).abs() < 0.6)
                })
            });
        if offered {
            m.width = self.width;
            m.height = self.height;
            if refresh_ok {
                m.refresh_rate = self.refresh;
            }
        } else if let Some((w, h, hz)) = best_mode(m) {
            (m.width, m.height, m.refresh_rate) = (w, h, hz);
        }
        if live_modeline
            && (m.width, m.height) == (live.0, live.1)
            && (m.refresh_rate - live.2).abs() < 0.6
        {
            m.refresh_rate = live.2;
        }
        if Monitor::scale_ok(self.scale) {
            m.scale = self.scale;
        }
        if Monitor::transform_ok(self.transform) {
            m.transform = self.transform;
        }
        m.vrr = self.vrr;
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub enabled: bool,
    /// Pantalla que duplica (identificador EDID del origen, no su conector), si es un
    /// espejo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mirror: Option<MonitorId>,
    #[serde(flatten)]
    pub conf: MonitorConf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Db {
    /// Configuración por monitor.
    pub monitors: BTreeMap<MonitorId, MonitorConf>,
    /// Última posición de cada monitor, para combinaciones que aún no tienen disposición.
    pub positions: BTreeMap<MonitorId, Position>,
    /// Disposición por combinación (clave: identificadores ordenados, unidos por " + ").
    pub profiles: BTreeMap<String, BTreeMap<MonitorId, Placement>>,
    /// Monitores olvidados que el daemon no debe volver a aprender tal como están: se
    /// tratan como nuevos la próxima vez que se conecten (ver [`Db::forget`]).
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub forgotten: BTreeSet<MonitorId>,
}

fn tmp_path(p: &std::path::Path) -> PathBuf {
    p.with_extension(format!("json.{}.new", std::process::id()))
}

fn path() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_default()
        .join("display00")
        .join("monitors.json")
}

impl Db {
    /// `None` si todavía no existe (primera ejecución).
    pub fn load() -> Result<Option<Self>, String> {
        let p = path();
        let text = match std::fs::read_to_string(&p) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            // Permisos, E/S...: no es una primera ejecución; no se debe sobrescribir nada.
            Err(e) => return Err(format!("No se pudo leer {}: {e}", p.display())),
        };
        let Ok(mut db) = serde_json::from_str::<Self>(&text) else {
            // Corrupto: se aparta (no se pierde) y se empieza de cero.
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            // Si es un enlace (dotfiles), se copia el destino y el enlace se conserva: `save`
            // escribirá a través de él (moverlo dejaría el enlace roto y `save` lo
            // sustituiría por un fichero normal).
            let target = std::fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
            let dest = target.with_extension(format!("json.corrupt-{ts}"));
            eprintln!(
                "display00: {} está corrupto; se guarda como {} y se empieza de cero",
                p.display(),
                dest.display()
            );
            let moved = if target == p {
                std::fs::rename(&p, &dest)
            } else {
                std::fs::copy(&target, &dest).map(drop)
            };
            return match moved {
                Ok(()) => Ok(None),
                Err(e) => Err(format!("No se pudo apartar el fichero corrupto: {e}")),
            };
        };
        // Ficheros anteriores sin posiciones por monitor: tomarlas de las disposiciones.
        for profile in db.profiles.values() {
            for (id, p) in profile.iter().filter(|(_, p)| p.enabled) {
                db.positions
                    .entry(id.clone())
                    .or_insert(Position { x: p.x, y: p.y });
            }
        }
        Ok(Some(db))
    }

    pub fn save(&self) -> Result<(), String> {
        let p = path();
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        // Si es un enlace (dotfiles), se escribe el destino: `rename` sustituiría el enlace.
        let p = std::fs::canonicalize(&p).unwrap_or(p);
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        // Nombre propio por proceso: la app y el daemon pueden guardar a la vez.
        let tmp = tmp_path(&p);
        crate::config::write_synced(&tmp, json.as_bytes())
            .and_then(|()| std::fs::rename(&tmp, p))
            .map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                e.to_string()
            })
    }

    /// Primera ejecución: se importa lo que ya hay (monitores conectados tal como están y
    /// reglas de `monitors.lua`) para no cambiar nada de golpe.
    pub fn seed(monitors: &[Monitor]) -> Self {
        let mut db = Db::default();
        if let Ok(src) = std::fs::read_to_string(config::target_file()) {
            for (output, conf, pos) in config::parse_lua_rules(&src) {
                // Regla por descripción: es el id; por conector, se recuerda con él.
                let id = MonitorId::from(output.strip_prefix("desc:").unwrap_or(&output));
                if let Some((x, y)) = pos {
                    db.positions.insert(id.clone(), Position { x, y });
                }
                db.monitors.insert(id, conf);
            }
        }
        db.remember(monitors);
        db
    }

    /// Guarda la disposición actual: configuración de cada monitor y perfil de la
    /// combinación. Se usa al confirmar cambios en la app.
    pub fn remember(&mut self, monitors: &[Monitor]) {
        let physical = physical(monitors);
        let mut profile = BTreeMap::new();
        for (id, m) in &physical {
            // Un monitor recién conectado puede listarse sin modo (0x0): no memorizarlo.
            if !m.disabled && m.width > 0 && m.height > 0 {
                self.monitors.insert(id.clone(), MonitorConf::of(m));
                self.positions
                    .insert(id.clone(), Position { x: m.x, y: m.y });
            }
            let conf = self
                .monitors
                .get(id)
                .cloned()
                .unwrap_or_else(|| MonitorConf::of(m));
            profile.insert(
                id.clone(),
                Placement {
                    x: m.x,
                    y: m.y,
                    enabled: !m.disabled,
                    // Se guarda el origen por EDID: el conector puede cambiar.
                    mirror: m.mirror.as_ref().and_then(|src| {
                        physical
                            .iter()
                            .find(|(_, o)| &o.name == src)
                            .map(|(id, _)| id.clone())
                    }),
                    conf,
                },
            );
        }
        for (id, _) in &physical {
            self.forgotten.remove(id);
        }
        self.profiles.insert(key(&physical), profile);
    }
}

impl Db {
    /// Cambia el identificador de un monitor en toda la memoria (perfiles incluidos).
    pub fn rename(&mut self, old: &str, new: &str) {
        if let Some(c) = self.monitors.remove(old) {
            self.monitors.insert(new.into(), c);
        }
        if let Some(p) = self.positions.remove(old) {
            self.positions.insert(new.into(), p);
        }
        let profiles = std::mem::take(&mut self.profiles);
        for (k, mut profile) in profiles {
            if let Some(p) = profile.remove(old) {
                profile.insert(new.into(), p);
            }
            for p in profile.values_mut() {
                if p.mirror.as_ref().is_some_and(|m| m == old) {
                    p.mirror = Some(new.into());
                }
            }
            let key = if profile.contains_key(new) {
                let ids: Vec<&str> = profile.keys().map(MonitorId::as_str).collect();
                ids.join(" + ") // BTreeMap: ya ordenados
            } else {
                k
            };
            self.profiles.insert(key, profile);
        }
    }

    /// Gemelos recordados por puerto (`desc @DP-1`, versiones anteriores) que ahora se
    /// identifican por su nº de serie: se renombran para no tratarlos como nuevos.
    fn migrate_twins(&mut self, physical: &[(MonitorId, Monitor)]) {
        for (id, m) in physical {
            if id
                .as_str()
                .rsplit_once(" #")
                .is_none_or(|(base, _)| base != m.description)
            {
                continue;
            }
            let old = format!("{} @{}", m.description, m.name);
            let known =
                |db: &Db, k: &str| db.monitors.contains_key(k) || db.positions.contains_key(k);
            if !known(self, id.as_str()) && known(self, &old) {
                self.rename(&old, id.as_str());
            }
        }
    }

    /// Olvida un monitor y todos los perfiles en los que aparece. Si sigue conectado, el
    /// daemon no lo vuelve a aprender hasta el próximo cambio de pantallas conectadas (al
    /// reconectarlo, como nuevo) o hasta que se confirme un cambio con él: los dos lo
    /// recuerdan con [`Db::remember`].
    pub fn forget(&mut self, id: &str) {
        self.monitors.remove(id);
        self.positions.remove(id);
        self.profiles.retain(|_, p| !p.contains_key(id));
        self.forgotten.insert(id.into());
    }
}

/// Monitores físicos con su identificador único y su estado "efectivo" (si el modo tapa
/// tiene la interna desactivada, se usa su configuración real).
pub fn physical(monitors: &[Monitor]) -> Vec<(MonitorId, Monitor)> {
    physical_with(monitors, |m| crate::monitor::edid_serial(&m.name))
}

/// Como [`physical`], con el nº de serie numérico del EDID de cada conector.
fn physical_with(
    monitors: &[Monitor],
    serial_of: impl Fn(&Monitor) -> Option<u32>,
) -> Vec<(MonitorId, Monitor)> {
    let list: Vec<&Monitor> = monitors.iter().filter(|m| !m.is_virtual()).collect();
    let twins = |m: &Monitor| -> Vec<&Monitor> {
        list.iter()
            .copied()
            .filter(|o| !m.description.is_empty() && o.description == m.description)
            .collect()
    };
    list.iter()
        .map(|m| {
            let base = if m.description.is_empty() {
                m.name.clone()
            } else {
                m.description.clone()
            };
            let twins = twins(m);
            let id = if twins.len() > 1 {
                // Dos monitores idénticos sin nº de serie en la descripción: el nº de serie
                // numérico del EDID los distingue aunque cambien de puerto; si falta o se
                // repite, el puerto.
                let serials: Vec<Option<u32>> = twins.iter().map(|o| serial_of(o)).collect();
                let unique = serials.iter().all(Option::is_some)
                    && serials
                        .iter()
                        .enumerate()
                        .all(|(i, s)| !serials[..i].contains(s));
                match serial_of(m).filter(|_| unique) {
                    Some(serial) => format!("{base} #{serial:08X}"),
                    None => format!("{base} @{}", m.name),
                }
            } else {
                base
            };
            (MonitorId(id), clamshell::effective(m))
        })
        .collect()
}

pub fn key(physical: &[(MonitorId, Monitor)]) -> String {
    let mut ids: Vec<&str> = physical.iter().map(|(id, _)| id.as_str()).collect();
    ids.sort_unstable();
    ids.join(" + ")
}

/// Máxima resolución y, dentro de ella, la máxima tasa de refresco. Excepción: los modos
/// "de cine" algo más anchos con la misma altura (4096x2160 junto a 3840x2160, 2048x1080
/// junto a 1920x1080; televisores y algunos monitores los anuncian a 24/30 Hz) no ganan a
/// su equivalente con más refresco: se elige el que da más Hz a esa altura.
pub fn best_mode(m: &Monitor) -> Option<(u32, u32, f64)> {
    let modes: Vec<(u32, u32, f64)> = m
        .available_modes
        .iter()
        .filter_map(|s| {
            let (res, hz) = s.trim_end_matches("Hz").split_once('@')?;
            let (w, h) = res.split_once('x')?;
            Some((
                w.parse::<u32>().ok()?,
                h.parse::<u32>().ok()?,
                hz.parse::<f64>().ok()?,
            ))
        })
        .collect();
    let top = modes.iter().copied().max_by(|a, b| {
        (a.0 as u64 * a.1 as u64)
            .cmp(&(b.0 as u64 * b.1 as u64))
            .then(a.2.total_cmp(&b.2))
    })?;
    modes
        .into_iter()
        .filter(|c| c.1 == top.1 && c.0 <= top.0 && c.0 as u64 * 10 >= top.0 as u64 * 9)
        .max_by(|a, b| {
            // Más de 0,5 Hz de diferencia decide el refresco; si no, el más ancho.
            if (a.2 - b.2).abs() > 0.5 {
                a.2.total_cmp(&b.2)
            } else {
                a.0.cmp(&b.0).then(a.2.total_cmp(&b.2))
            }
        })
}

/// Tamaño en coordenadas de layout (con escala y rotación).
fn logical_size(m: &Monitor) -> (i32, i32) {
    let (w, h) = if m.transform % 2 == 1 {
        (m.height, m.width)
    } else {
        (m.width, m.height)
    };
    let s = if m.scale > 0.0 { m.scale } else { 1.0 };
    ((w as f64 / s).round() as i32, (h as f64 / s).round() as i32)
}

fn overlaps(a: &Monitor, b: &Monitor) -> bool {
    let (aw, ah) = logical_size(a);
    let (bw, bh) = logical_size(b);
    a.x < b.x + bw && b.x < a.x + aw && a.y < b.y + bh && b.y < a.y + ah
}

/// Cierra los huecos horizontales de una combinación compuesta automáticamente (p. ej. al
/// desconectar el monitor del medio de tres): los de la derecha se desplazan a la
/// izquierda. Hyprland no lleva el cursor a través de un hueco, así que una pantalla
/// separada quedaría inalcanzable con el ratón. Las pilas verticales no tienen hueco en
/// X y no se tocan; los perfiles guardados por el usuario tampoco pasan por aquí.
fn close_gaps(desired: &mut [Monitor]) {
    let mut spans: Vec<(i32, i32)> = desired
        .iter()
        .filter(|m| !m.disabled && m.mirror.is_none())
        .map(|m| (m.x, m.x + logical_size(m).0))
        .collect();
    spans.sort_unstable();
    let Some(&(_, first_end)) = spans.first() else {
        return;
    };
    // (desde qué x, cuánto desplazar a la izquierda), acumulado.
    let mut shifts: Vec<(i32, i32)> = Vec::new();
    let (mut covered, mut total) = (first_end, 0);
    for &(start, end) in &spans[1..] {
        if start > covered {
            total += start - covered;
            shifts.push((start, total));
        }
        covered = covered.max(end);
    }
    for m in desired
        .iter_mut()
        .filter(|m| !m.disabled && m.mirror.is_none())
    {
        if let Some(&(_, shift)) = shifts.iter().rev().find(|(from, _)| m.x >= *from) {
            m.x -= shift;
        }
    }
}

/// Deja el estado deseado en una disposición que Hyprland pueda mostrar: nunca todo
/// apagado, y los espejos solo de una pantalla activa que no sea a su vez un espejo
/// (ni de sí misma, ni en cadena, ni de una desactivada: dejarían salidas en negro).
fn sanitize(desired: &mut [Monitor]) {
    if let Some(i) = desired
        .iter()
        .position(|m| !m.is_internal())
        .or(Some(0))
        .filter(|_| !desired.is_empty() && desired.iter().all(|m| m.disabled))
    {
        let m = &mut desired[i];
        m.disabled = false;
        m.mirror = None;
        (m.x, m.y) = (0, 0);
        if (m.width == 0 || m.height == 0)
            && let Some((w, h, hz)) = best_mode(m)
        {
            (m.width, m.height, m.refresh_rate) = (w, h, hz);
        }
    }
    let state: Vec<(String, bool, bool)> = desired
        .iter()
        .map(|m| (m.name.clone(), m.disabled, m.mirror.is_some()))
        .collect();
    let mut unmirrored = Vec::new();
    for (i, m) in desired.iter_mut().enumerate() {
        let Some(src) = m.mirror.clone() else {
            continue;
        };
        let valid = !m.disabled
            && src != m.name
            && state
                .iter()
                .any(|(n, disabled, mirrors)| *n == src && !disabled && !mirrors);
        if !valid {
            m.mirror = None;
            if !m.disabled {
                unmirrored.push(i);
            }
        }
    }
    // Un espejo que deja de serlo ocupaba la posición de su origen: a la derecha de todos.
    for i in unmirrored {
        let me = desired[i].clone();
        let others = || {
            desired
                .iter()
                .enumerate()
                .filter(|(j, o)| *j != i && !o.disabled && o.mirror.is_none())
                .map(|(_, o)| o)
        };
        if others().any(|o| overlaps(&me, o)) {
            let x = others().map(|o| o.x + logical_size(o).0).max().unwrap_or(0);
            (desired[i].x, desired[i].y) = (x, 0);
        }
    }
}

/// Resultado de planificar una combinación de monitores.
pub struct Plan {
    /// Estado deseado de cada monitor físico.
    pub desired: Vec<Monitor>,
    /// Monitores que se han configurado por primera vez.
    pub new_monitors: Vec<MonitorId>,
    /// Si se ha restaurado un perfil existente.
    pub from_profile: bool,
}

/// Calcula el estado deseado para los monitores conectados y actualiza la base de datos.
/// `previous` son los identificadores conectados antes del cambio (cuyas posiciones se
/// respetan al componer una combinación nueva).
pub fn plan(db: &mut Db, monitors: &[Monitor], previous: Option<&[MonitorId]>) -> Plan {
    let physical = physical(monitors);
    db.migrate_twins(&physical);
    let k = key(&physical);

    if let Some(profile) = db.profiles.get(&k) {
        let mut desired: Vec<Monitor> = physical
            .iter()
            .map(|(id, m)| {
                let mut d = m.clone();
                if let Some(p) = profile.get(id) {
                    if p.conf.width > 0 && p.conf.height > 0 {
                        p.conf.apply_to(&mut d);
                    }
                    (d.x, d.y, d.disabled) = (p.x, p.y, !p.enabled);
                    d.mirror = p.mirror.as_ref().and_then(|src| {
                        physical
                            .iter()
                            .find(|(i, _)| i == src)
                            .map(|(_, o)| o.name.clone())
                    });
                }
                d
            })
            .collect();
        sanitize(&mut desired);
        return Plan {
            desired,
            new_monitors: vec![],
            from_profile: true,
        };
    }

    // Combinación nueva: componer.
    let mut desired: Vec<(MonitorId, Monitor, bool)> = Vec::new(); // (id, monitor, colocar)
    let mut new_monitors = Vec::new();
    // Olvidados que no se han desconectado: se dejan como están (no se tratan como nuevos:
    // no se han reconectado). Sin estado previo (recarga de Hyprland, daemon reiniciado) la
    // combinación no se recuerda: lo "en vivo" saldría de las reglas que se olvidaron. Con
    // un cambio real de pantallas sí, y dejan de estar olvidados (la interna de un
    // portátil nunca se reconecta).
    let mut forgotten_here = false;
    for (id, m) in &physical {
        let mut d = m.clone();
        let forgotten = db.forgotten.contains(id) && previous.is_none_or(|p| p.contains(id));
        forgotten_here |= forgotten && previous.is_none();
        if let Some(conf) = db.monitors.get(id).filter(|c| c.width > 0 && c.height > 0) {
            conf.apply_to(&mut d);
        } else if !forgotten {
            if let Some((w, h, hz)) = best_mode(m) {
                (d.width, d.height, d.refresh_rate) = (w, h, hz);
            }
            new_monitors.push(id.clone());
        }
        // Un monitor desconocido (sin posición recordada) siempre se coloca sin solapar,
        // aunque no haya estado previo (daemon arrancando con él ya conectado).
        let keep_position = forgotten
            || match previous {
                Some(p) => p.contains(id),
                None => db.positions.contains_key(id) || db.monitors.contains_key(id),
            };
        desired.push((id.clone(), d, !keep_position));
    }

    // Sin estado previo (daemon o Hyprland recién arrancados) la posición "en vivo" de un
    // monitor conocido viene de reglas guardadas para otras combinaciones: dos monitores
    // recordados en el mismo sitio en escritorios distintos saldrían superpuestos, o uno
    // apagado por la regla de otro escritorio. Esos se recolocan como si fueran nuevos.
    if previous.is_none() {
        for i in 0..desired.len() {
            let (_, m, place) = &desired[i];
            if *place || m.mirror.is_some() {
                continue;
            }
            let clash = (m.disabled && !m.is_internal())
                || desired[..i].iter().any(|(_, o, o_place)| {
                    !*o_place && !o.disabled && o.mirror.is_none() && overlaps(m, o)
                });
            if clash {
                desired[i].2 = true;
            }
        }
    }

    // Los que no estaban antes vuelven a su última posición si no se solapa con nadie...
    for i in 0..desired.len() {
        let Some(pos) = db
            .positions
            .get(&desired[i].0)
            .copied()
            .filter(|_| desired[i].2)
        else {
            continue;
        };
        let mut candidate = desired[i].1.clone();
        (candidate.x, candidate.y) = (pos.x, pos.y);
        let free = desired
            .iter()
            .enumerate()
            .filter(|(j, (_, m, place))| *j != i && !*place && !m.disabled)
            .all(|(_, (_, m, _))| !overlaps(&candidate, m));
        if free {
            let d = &mut desired[i];
            (d.1.x, d.1.y, d.1.disabled, d.2) = (pos.x, pos.y, false, false);
        }
    }

    // ...y si no, a la derecha de los demás (en orden de conexión).
    for i in 0..desired.len() {
        if !desired[i].2 {
            continue;
        }
        let anchor = desired
            .iter()
            .enumerate()
            .filter(|(j, (_, m, place))| *j != i && !*place && !m.disabled)
            .map(|(_, (_, m, _))| (m.x + logical_size(m).0, m.y))
            .max_by_key(|(right, _)| *right);
        let (x, y) = anchor.unwrap_or((0, 0));
        let d = &mut desired[i];
        (d.1.x, d.1.y, d.1.disabled, d.2) = (x, y, false, false);
    }

    let mut desired: Vec<Monitor> = desired.into_iter().map(|(_, m, _)| m).collect();
    close_gaps(&mut desired);
    sanitize(&mut desired);
    if !forgotten_here {
        db.remember(&desired);
    }
    Plan {
        desired,
        new_monitors,
        from_profile: false,
    }
}

/// Igualdad de configuración con las mismas tolerancias que [`same`] (refresco ±0,5 Hz:
/// HDMI da 119,98 Hz para un 120 pedido; escala ±0,01).
pub fn conf_close(a: &MonitorConf, b: &MonitorConf) -> bool {
    a.width == b.width
        && a.height == b.height
        && (a.refresh - b.refresh).abs() < 0.5
        && (a.scale - b.scale).abs() < 0.01
        && a.transform == b.transform
        && a.vrr == b.vrr
}

/// Igualdad de disposición con tolerancias (no con `==` sobre floats).
pub fn placement_close(a: &Placement, b: &Placement) -> bool {
    a.enabled == b.enabled
        && (!a.enabled
            || (a.x == b.x && a.y == b.y && a.mirror == b.mirror && conf_close(&a.conf, &b.conf)))
}

pub fn profile_close(
    a: &BTreeMap<MonitorId, Placement>,
    b: &BTreeMap<MonitorId, Placement>,
) -> bool {
    a.len() == b.len()
        && a.iter()
            .all(|(id, p)| b.get(id).is_some_and(|q| placement_close(p, q)))
}

/// ¿Coincide el estado actual con el deseado? (para no reconfigurar sin necesidad)
pub fn same(a: &Monitor, b: &Monitor) -> bool {
    a.disabled == b.disabled
        && (a.disabled
            || (a.width == b.width
                && a.height == b.height
                && (a.refresh_rate - b.refresh_rate).abs() < 0.5
                && a.x == b.x
                && a.y == b.y
                && (a.scale - b.scale).abs() < 0.01
                && a.transform == b.transform
                && a.vrr == b.vrr
                && a.mirror == b.mirror))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(name: &str, desc: &str, w: u32, h: u32, hz: f64, x: i32, modes: &[&str]) -> Monitor {
        serde_json::from_value(serde_json::json!({
            "id": 0, "name": name, "description": desc, "width": w, "height": h,
            "refreshRate": hz, "x": x, "y": 0, "scale": 1.0,
            "availableModes": modes,
        }))
        .unwrap()
    }

    fn laptop(x: i32) -> Monitor {
        mon(
            "eDP-1",
            "Lenovo",
            1920,
            1080,
            60.0,
            x,
            &["1920x1080@60.00Hz"],
        )
    }

    const FAST: &[&str] = &[
        "1920x1080@60.00Hz",
        "2560x1440@59.95Hz",
        "2560x1440@540.00Hz",
        "2560x1440@144.00Hz",
        "1920x1080@600.00Hz",
    ];

    #[test]
    fn mejor_modo_prioriza_resolucion_y_luego_refresco() {
        let m = mon("DP-1", "X", 1920, 1080, 60.0, 0, FAST);
        assert_eq!(best_mode(&m), Some((2560, 1440, 540.0)));
    }

    #[test]
    fn monitor_nuevo_al_maximo_y_a_la_derecha() {
        let mut db = Db::default();
        db.remember(&[laptop(0)]);
        let ext = mon("DP-1", "Nuevo", 1920, 1080, 60.0, 0, FAST);
        let plan = plan(&mut db, &[laptop(0), ext], Some(&["Lenovo".into()]));
        let d = &plan.desired[1];
        assert_eq!((d.width, d.height, d.refresh_rate), (2560, 1440, 540.0));
        assert_eq!((d.x, d.y), (1920, 0));
        assert_eq!(plan.new_monitors, vec!["Nuevo".to_string()]);
        assert!(db.monitors.contains_key("Nuevo"));
        assert!(db.profiles.contains_key("Lenovo + Nuevo"));
    }

    #[test]
    fn monitor_conocido_recupera_su_configuracion_en_otra_combinacion() {
        let mut db = Db::default();
        db.remember(&[laptop(0)]);
        // El usuario eligió 144 Hz para este monitor en otra mesa.
        db.monitors.insert(
            "Conocido".into(),
            MonitorConf {
                width: 2560,
                height: 1440,
                refresh: 144.0,
                scale: 1.25,
                transform: 0,
                vrr: true,
            },
        );
        let ext = mon("HDMI-A-1", "Conocido", 1920, 1080, 60.0, 0, FAST);
        let plan = plan(&mut db, &[laptop(0), ext], Some(&["Lenovo".into()]));
        let d = &plan.desired[1];
        assert_eq!(
            (d.width, d.height, d.refresh_rate, d.scale, d.vrr),
            (2560, 1440, 144.0, 1.25, true)
        );
        assert!(plan.new_monitors.is_empty());
    }

    #[test]
    fn combinacion_conocida_restaura_el_perfil_exacto() {
        let mut db = Db::default();
        // Perfil guardado: externo a la IZQUIERDA del portátil.
        let ext = mon("DP-1", "Ext", 2560, 1440, 144.0, 0, FAST);
        db.remember(&[laptop(2560), ext.clone()]);
        // Al reconectar, Hyprland lo pone en otra posición: el perfil lo corrige.
        let mut ext_moved = ext;
        ext_moved.x = 1920;
        let plan = plan(&mut db, &[laptop(0), ext_moved], Some(&["Lenovo".into()]));
        assert!(plan.from_profile);
        assert_eq!(plan.desired[0].x, 2560);
        assert_eq!(plan.desired[1].x, 0);
    }

    #[test]
    fn monitor_vuelve_a_su_ultima_posicion_en_combinacion_nueva() {
        let mut db = Db::default();
        db.remember(&[laptop(0)]);
        // Este monitor estuvo a la izquierda (x = -2560) en otra mesa.
        db.positions
            .insert("Ext".into(), Position { x: -2560, y: 100 });
        let ext = mon("DP-1", "Ext", 2560, 1440, 144.0, 1920, FAST);
        let plan = plan(&mut db, &[laptop(0), ext], Some(&["Lenovo".into()]));
        assert_eq!((plan.desired[1].x, plan.desired[1].y), (-2560, 100));
    }

    #[test]
    fn ultima_posicion_solapada_se_coloca_a_la_derecha() {
        let mut db = Db::default();
        db.remember(&[laptop(0)]);
        db.positions.insert("Ext".into(), Position { x: 500, y: 0 }); // encima del portátil
        let ext = mon("DP-1", "Ext", 2560, 1440, 144.0, 0, FAST);
        let plan = plan(&mut db, &[laptop(0), ext], Some(&["Lenovo".into()]));
        assert_eq!((plan.desired[1].x, plan.desired[1].y), (1920, 0));
    }

    #[test]
    fn al_confirmar_se_guarda_la_posicion_por_monitor() {
        let mut db = Db::default();
        let ext = mon("DP-1", "Ext", 2560, 1440, 144.0, 4513, FAST);
        db.remember(&[laptop(0), ext]);
        assert_eq!(db.positions["Ext"], Position { x: 4513, y: 0 });
    }

    #[test]
    fn el_espejo_se_guarda_por_edid_y_se_restaura_con_el_conector_actual() {
        let mut db = Db::default();
        let mut ext = mon("HDMI-A-1", "Ext", 1920, 1080, 60.0, 0, FAST);
        ext.mirror = Some("eDP-1".into());
        db.remember(&[laptop(0), ext.clone()]);
        assert_eq!(
            db.profiles["Ext + Lenovo"]["Ext"].mirror,
            Some("Lenovo".into())
        );
        // Mismo monitor, ahora en otro puerto y sin espejo: el perfil lo restaura.
        let mut moved = ext;
        (moved.name, moved.mirror) = ("DP-1".into(), None);
        let plan = plan(&mut db, &[laptop(0), moved], None);
        assert_eq!(plan.desired[1].mirror.as_deref(), Some("eDP-1"));
    }

    /// `MonitorId` es solo un tipo en Rust: `monitors.json` sigue usando cadenas.
    #[test]
    fn el_json_de_la_memoria_usa_cadenas_como_antes() {
        let mut db = Db::default();
        let mut ext = mon("HDMI-A-1", "Ext", 1920, 1080, 60.0, 0, FAST);
        ext.mirror = Some("eDP-1".into());
        db.remember(&[laptop(0), ext]);
        db.forget("Viejo");
        let json = serde_json::to_value(&db).unwrap();
        assert_eq!(json["profiles"]["Ext + Lenovo"]["Ext"]["mirror"], "Lenovo");
        assert_eq!(
            json["positions"]["Lenovo"],
            serde_json::json!({"x": 0, "y": 0})
        );
        assert_eq!(json["monitors"]["Ext"]["width"], 1920);
        assert_eq!(json["forgotten"], serde_json::json!(["Viejo"]));
        let back: Db = serde_json::from_value(json).unwrap();
        assert_eq!(back.profiles, db.profiles);
    }

    #[test]
    fn identicos_sin_serie_se_distinguen_por_puerto() {
        let a = mon("DP-1", "Same", 1920, 1080, 60.0, 0, &[]);
        let b = mon("DP-2", "Same", 1920, 1080, 60.0, 1920, &[]);
        let ids: Vec<MonitorId> = physical(&[a, b]).into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, vec!["Same @DP-1", "Same @DP-2"]);
    }

    #[test]
    fn gemelos_por_serie_del_edid_y_migracion_desde_el_puerto() {
        let a = mon("DP-1", "Same", 1920, 1080, 60.0, 0, &[]);
        let b = mon("DP-2", "Same", 1920, 1080, 60.0, 1920, &[]);
        let serial = |m: &Monitor| Some(if m.name == "DP-1" { 0xA } else { 0xB });
        let ids: Vec<MonitorId> = physical_with(&[a.clone(), b.clone()], serial)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(ids, vec!["Same #0000000A", "Same #0000000B"]);
        // Intercambiados de puerto: cada uno conserva su identidad.
        let (mut a2, mut b2) = (a.clone(), b.clone());
        (a2.name, b2.name) = ("DP-2".into(), "DP-1".into());
        let swapped = physical_with(&[a2, b2], |m: &Monitor| {
            Some(if m.name == "DP-1" { 0xB } else { 0xA })
        });
        assert_eq!(swapped[0].0, "Same #0000000A");
        // Serie repetida o ausente: el puerto.
        let ids: Vec<MonitorId> = physical_with(&[a.clone(), b.clone()], |_| Some(7))
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(ids, vec!["Same @DP-1", "Same @DP-2"]);
        // Lo recordado por puerto pasa a la serie (perfil y espejo incluidos).
        let mut db = Db::default();
        let mut b_m = b.clone();
        b_m.mirror = Some("DP-1".into());
        db.remember(&[laptop(0), a.clone(), b_m]);
        let phys = physical_with(&[laptop(0), a, b], serial);
        db.migrate_twins(&phys);
        assert!(db.monitors.contains_key("Same #0000000A"));
        assert!(!db.monitors.contains_key("Same @DP-1"));
        let p = &db.profiles["Lenovo + Same #0000000A + Same #0000000B"];
        assert_eq!(p["Same #0000000B"].mirror, Some("Same #0000000A".into()));
        assert_eq!(db.profiles.len(), 1);
    }

    fn learned(db: &Db, ms: &[Monitor]) -> bool {
        let mut probe = Db::default();
        probe.remember(ms);
        let k = key(&physical(ms));
        profile_close(&probe.profiles[&k], &db.profiles[&k])
    }

    #[test]
    fn modeline_elegido_en_la_app_se_recuerda_y_se_reaplica_igual() {
        let tv = ["1920x1080@60.00Hz", "1920x1080@59.94Hz"];
        let mut chosen = mon("HDMI-A-1", "TV", 1920, 1080, 60.0, 0, &tv);
        chosen.modeline_ok = true;
        let applied = crate::modes::output_mode(&chosen);
        assert!(applied.starts_with("modeline "), "{applied}");
        // Lo recordado lleva el refresco real del modeline...
        let conf = MonitorConf::of(&chosen);
        assert!((conf.refresh - 59.934).abs() < 0.001, "{}", conf.refresh);
        // ...y el daemon, al reaplicarlo sin permiso para crear modelines, regenera el mismo.
        let mut later = mon("HDMI-A-1", "TV", 1920, 1080, 60.0, 0, &tv);
        conf.apply_to(&mut later);
        assert_eq!(crate::modes::output_mode(&later), applied);
        // Ya en uso y recordado con el nominal (60, versiones anteriores): se conserva.
        let old = MonitorConf {
            refresh: 60.0,
            ..conf.clone()
        };
        let (_, _, running_hz) = crate::modes::parse_modeline(&applied).unwrap();
        let mut live = mon("HDMI-A-1", "TV", 1920, 1080, running_hz, 0, &tv);
        old.apply_to(&mut live);
        assert_eq!(crate::modes::output_mode(&live), applied);
        // Otro refresco recordado sí lo cambia.
        let other = MonitorConf {
            refresh: 50.0,
            ..conf.clone()
        };
        let with50 = [
            "1920x1080@60.00Hz",
            "1920x1080@59.94Hz",
            "1920x1080@50.00Hz",
        ];
        let mut live = mon("HDMI-A-1", "TV", 1920, 1080, running_hz, 0, &with50);
        other.apply_to(&mut live);
        assert_eq!(live.refresh_rate, 50.0);
        // Sin elegirlo en la app, el daemon usa el modo anunciado (59,94 o 60).
        let auto = mon("HDMI-A-1", "TV", 1920, 1080, 59.94, 0, &tv);
        assert_eq!(MonitorConf::of(&auto).refresh, 59.94);
        assert_eq!(crate::modes::output_mode(&auto), "1920x1080@59.94");
    }

    #[test]
    fn aprender_usa_tolerancias_de_refresco() {
        let mut db = Db::default();
        let ext = mon("HDMI-A-1", "Ext", 1920, 1080, 120.0, 1920, FAST);
        db.remember(&[laptop(0), ext.clone()]);
        // HDMI informa 119,98 Hz para un 120 pedido: no es un cambio.
        let mut live = ext.clone();
        live.refresh_rate = 119.98;
        assert!(learned(&db, &[laptop(0), live.clone()]));
        // Modeline 60 -> ~59,72 en vivo: igual.
        let mut db2 = Db::default();
        db2.remember(&[laptop(0)]);
        let mut l = laptop(0);
        l.refresh_rate = 59.72;
        assert!(learned(&db2, &[l]));
        // Un cambio real (144 Hz, posición, escala) sí difiere.
        live.refresh_rate = 144.0;
        assert!(!learned(&db, &[laptop(0), live]));
        let mut moved = ext.clone();
        moved.x = 2000;
        assert!(!learned(&db, &[laptop(0), moved]));
        let mut scaled = ext;
        scaled.scale = 1.5;
        assert!(!learned(&db, &[laptop(0), scaled]));
    }

    #[test]
    fn mismo_par_deseado_vivo_se_aplica_dos_veces_como_mucho() {
        let mut a = HashMap::new();
        assert!(may_apply(&mut a, "x".into()));
        assert!(may_apply(&mut a, "x".into()));
        assert!(!may_apply(&mut a, "x".into()));
        assert!(!may_apply(&mut a, "x".into()));
        assert!(may_apply(&mut a, "y".into()));
        // Alternar entre dos estados tampoco reinicia la cuenta.
        assert!(!may_apply(&mut a, "x".into()));
    }

    #[test]
    fn la_huella_distingue_el_estado_en_vivo() {
        let mut want = laptop(0);
        want.vrr = false;
        let mut live = laptop(0);
        live.vrr = true;
        let a = attempt_fingerprint(&[want.clone()], &[live.clone()]);
        assert_eq!(a, attempt_fingerprint(&[want.clone()], &[live.clone()]));
        live.x = 5;
        assert_ne!(a, attempt_fingerprint(&[want], &[live]));
    }

    #[test]
    fn la_marca_pendiente_caduca_y_el_temporal_es_por_proceso() {
        let f = std::env::temp_dir().join(format!("d00-pend-{}", std::process::id()));
        let _ = std::fs::remove_file(&f);
        assert!(!marker_fresh(&f));
        std::fs::write(&f, b"1").unwrap();
        assert!(marker_fresh(&f));
        let _ = std::fs::remove_file(&f);
        let t = tmp_path(std::path::Path::new("/x/monitors.json"));
        assert!(
            t.to_string_lossy()
                .contains(&std::process::id().to_string())
        );
    }

    #[test]
    fn marca_caducada_tras_verse_fresca_es_prueba_abandonada() {
        let ttl = PENDING_TTL;
        assert_eq!(marker_of(None), Marker::Absent);
        assert_eq!(marker_of(Some(ttl / 2)), Marker::Fresh);
        assert_eq!(marker_of(Some(ttl)), Marker::Stale);
        assert!(trial_abandoned(true, Marker::Stale));
        // Quitada (confirmar/revertir) o caducada de antes de arrancar: nada que deshacer.
        assert!(!trial_abandoned(true, Marker::Absent));
        assert!(!trial_abandoned(false, Marker::Stale));
        assert!(!trial_abandoned(true, Marker::Fresh));
    }

    #[test]
    fn nunca_todo_apagado_ni_espejos_imposibles() {
        let mut a = laptop(0);
        let mut b = mon("DP-1", "Ext", 2560, 1440, 144.0, 0, FAST);
        (a.disabled, b.disabled) = (true, true);
        let mut v = vec![a.clone(), b.clone()];
        sanitize(&mut v);
        assert!(!v[1].disabled && v[0].disabled);
        // Espejo en cadena / de una desactivada / de sí mismo.
        let (mut a, mut b) = (laptop(0), b);
        (b.disabled, a.mirror) = (false, Some("DP-1".into()));
        b.mirror = Some("eDP-1".into());
        let mut v = vec![a, b];
        sanitize(&mut v);
        assert!(v.iter().all(|m| m.mirror.is_none()));
        assert_ne!((v[0].x, v[0].y), (v[1].x, v[1].y));
    }

    #[test]
    fn ignora_salidas_virtuales() {
        let h = mon("HEADLESS-1", "", 1920, 1080, 60.0, 0, &[]);
        assert!(physical(&[laptop(0), h]).len() == 1);
    }
}

/// Marca de "cambio de la app pendiente de confirmar": el daemon no aprende mientras exista.
fn pending_marker() -> PathBuf {
    crate::service::runtime_dir().join("display00-pending")
}

/// La app avisa de que hay (o ya no hay) un cambio pendiente de confirmar.
pub fn mark_pending(on: bool) -> Result<(), String> {
    let p = pending_marker();
    let r = if on {
        std::fs::write(&p, b"1")
    } else {
        match std::fs::remove_file(&p) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            r => r,
        }
    };
    r.map_err(|e| format!("{}: {e}", p.display()))
}

/// Antigüedad máxima de la marca para considerar el cambio aún en prueba. Debe superar con
/// holgura la prueba de la app (15 s + aplicar/revertir, con hasta 10 s por llamada a
/// hyprctl); la app además renueva la marca al terminar de aplicar.
const PENDING_TTL: Duration = Duration::from_secs(90);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marker {
    Absent,
    Fresh,
    /// Existe pero caducó sin que nadie la quitara (la app murió durante la prueba).
    Stale,
}

fn marker_of(age: Option<Duration>) -> Marker {
    match age {
        None => Marker::Absent,
        Some(a) if a < PENDING_TTL => Marker::Fresh,
        Some(_) => Marker::Stale,
    }
}

fn marker_age(p: &std::path::Path) -> Option<Duration> {
    let m = std::fs::metadata(p).ok()?;
    // Un reloj ligeramente en el futuro cuenta como recién escrita; muy en el futuro
    // (reloj retrasado), como caducada: si no, bloquearía al daemon indefinidamente.
    Some(match m.modified().ok()?.elapsed() {
        Ok(a) => a,
        Err(e) if e.duration() > PENDING_TTL => PENDING_TTL,
        Err(_) => Duration::ZERO,
    })
}

/// ¿Se ha abandonado una prueba? (se vio fresca y ahora está caducada, no quitada)
fn trial_abandoned(seen_fresh: bool, now: Marker) -> bool {
    seen_fresh && now == Marker::Stale
}

#[cfg(test)]
fn marker_fresh(p: &std::path::Path) -> bool {
    marker_of(marker_age(p)) == Marker::Fresh
}

/// Tiempo que un estado distinto del recordado debe mantenerse para aprenderlo.
const LEARN_AFTER: Duration = Duration::from_secs(5);
/// Margen tras aplicar algo o recargar Hyprland, antes de fiarse del estado en vivo.
const SETTLE: Duration = Duration::from_secs(4);
/// Margen tras abrir o cerrar la tapa (periodo de gracia del modo tapa incluido).
const LID_SETTLE: Duration = Duration::from_secs(12);
/// Agrupa escrituras del fichero de monitores.
const SYNC_DEBOUNCE: Duration = Duration::from_secs(3);

/// Aplicador para el daemon: actúa cuando cambia el conjunto de monitores conectados
/// (restaura o compone) y, con el conjunto estable, aprende los cambios hechos fuera de
/// Display00. Nunca pisa lo que el usuario esté probando desde la app.
#[derive(Default)]
pub struct AutoConfig {
    last: Option<Vec<MonitorId>>,
    unmirrored: Vec<String>,
    settle_until: Option<Instant>,
    /// Estado en vivo distinto del recordado: (desde cuándo, huella).
    diverged: Option<(Instant, String)>,
    /// Disposición pendiente de volcar al fichero de monitores.
    sync_pending: Option<(Instant, Vec<Monitor>)>,
    lid_closed: Option<bool>,
    /// Intentos de aplicar por huella (deseado+vivo); se vacía cuando no queda nada por aplicar.
    attempts: HashMap<String, u32>,
    /// Se vio la marca de cambio pendiente fresca (para detectar que caduque sin quitarse).
    pending_seen: bool,
    /// Configuración que se aplicó a cada monitor (por id) y aún no se ha visto en vivo.
    /// Si Hyprland pone otro modo (límite de ancho de banda de un hub MST o un dock, de
    /// esa combinación), se aprende para la combinación pero no para el monitor: solo o
    /// en otro sitio podría usar el modo bueno.
    unconfirmed: HashMap<MonitorId, MonitorConf>,
    /// Monitor (id) en el que vivía cada espacio de trabajo (por nombre) mientras había
    /// varias pantallas activas; al volver a activarse ese monitor se le devuelven.
    ws_home: HashMap<String, MonitorId>,
    /// Monitores activos (encendidos y sin duplicar) en el último ciclo estable.
    ws_active: Option<BTreeSet<MonitorId>>,
    /// Último error al guardar lo aprendido (para no repetirlo en el registro).
    learn_error: Option<String>,
}

/// Rehace la memoria por monitor de `ids` como estaba en `old` (o la quita si no había).
fn keep_monitor_memory(db: &mut Db, old: &BTreeMap<MonitorId, MonitorConf>, ids: &[MonitorId]) {
    for id in ids {
        match old.get(id) {
            Some(c) => {
                db.monitors.insert(id.clone(), c.clone());
            }
            None => {
                db.monitors.remove(id);
            }
        }
    }
}

/// Mismo modo (resolución y refresco, con la tolerancia de [`conf_close`]).
fn same_mode(a: &MonitorConf, b: &MonitorConf) -> bool {
    a.width == b.width && a.height == b.height && (a.refresh - b.refresh).abs() < 0.5
}

/// Huella de un intento de aplicar: lo deseado frente a lo que había en vivo.
fn attempt_fingerprint(to_apply: &[Monitor], monitors: &[Monitor]) -> String {
    let rows: Vec<String> = to_apply
        .iter()
        .map(|d| {
            let live = monitors.iter().find(|m| m.name == d.name);
            format!(
                "{}|{:?}|{:?}",
                d.name,
                MonitorConf::of(d),
                live.map(|m| (MonitorConf::of(m), m.x, m.y, m.disabled, &m.mirror))
            )
        })
        .collect();
    format!("{rows:?}")
}

/// Máximo de intentos de aplicar el mismo estado deseado sobre el mismo estado en vivo.
const MAX_ATTEMPTS: u32 = 2;

/// Registra un intento y dice si se puede aplicar: un mismo par (deseado, vivo) se
/// aplica como mucho [`MAX_ATTEMPTS`] veces; después Hyprland no lo acepta. Se cuenta
/// por huella (no solo la última) para cortar también ciclos que alternan estados.
fn may_apply(attempts: &mut HashMap<String, u32>, fp: String) -> bool {
    let n = attempts.entry(fp).or_insert(0);
    if *n >= MAX_ATTEMPTS {
        return false;
    }
    *n += 1;
    true
}

impl AutoConfig {
    /// Espejos de la pantalla interna que no se han podido aplicar con la tapa cerrada
    /// (el modo tapa los volverá a duplicar al abrirla).
    pub fn take_unmirrored(&mut self) -> Vec<String> {
        std::mem::take(&mut self.unmirrored)
    }

    /// Hyprland ha recargado su configuración (las reglas en vivo se pierden): en el
    /// siguiente `tick` se reaplica el perfil recordado si el estado difiere.
    pub fn config_reloaded(&mut self) {
        self.last = None;
        self.diverged = None;
        self.settle_until = Some(Instant::now() + SETTLE);
    }

    /// Estado de la tapa en cada ciclo. Un cambio abre un margen en el que no se aprende
    /// (el modo tapa está moviendo pantallas); con la tapa cerrada tampoco se aprende.
    pub fn note_lid(&mut self, closed: bool) {
        if self.lid_closed != Some(closed) {
            self.hold();
        }
        self.lid_closed = Some(closed);
    }

    /// No aprender durante un rato (transiciones del modo tapa en curso).
    pub fn hold(&mut self) {
        self.diverged = None;
        self.settle_until = Some(Instant::now() + LID_SETTLE);
    }

    /// ¿Conviene volver a llamar a `tick` pronto? (hay algo en espera)
    pub fn busy(&self) -> bool {
        self.diverged.is_some() || self.sync_pending.is_some()
    }

    fn settle(&mut self) {
        self.diverged = None;
        self.settle_until = Some(Instant::now() + SETTLE);
    }

    /// Vuelca al fichero de monitores (solo si su include está activo), con debounce.
    fn queue_sync(&mut self, monitors: &[Monitor]) {
        // Las salidas virtuales (Sunshine, wayvnc, `output create headless`) son
        // temporales: una regla suya en el fichero sobreviviría a la salida.
        let real = monitors
            .iter()
            .filter(|m| !m.is_virtual())
            .cloned()
            .collect();
        self.sync_pending = Some((Instant::now(), real));
    }

    fn flush_sync(&mut self) {
        let due = self
            .sync_pending
            .as_ref()
            .is_some_and(|(t, _)| t.elapsed() >= SYNC_DEBOUNCE);
        if !due {
            return;
        }
        let Some((_, monitors)) = self.sync_pending.take() else {
            return;
        };
        if !config::include_status().included {
            return;
        }
        let path = config::target_file();
        let lua = path.extension().is_some_and(|e| e == "lua");
        let existing = std::fs::read_to_string(&path).unwrap_or_default();
        if config::render_current(&monitors, &existing, lua) == existing {
            return;
        }
        match config::save(&monitors) {
            Ok(_) => clamshell::log("fichero de monitores actualizado"),
            Err(e) => clamshell::log(&format!("error al guardar el fichero de monitores: {e}")),
        }
    }

    /// Con el conjunto de monitores estable: aprende cambios hechos desde fuera.
    fn learn(&mut self, monitors: &[Monitor], skip_internal: bool) {
        self.flush_sync();
        let settled = self.settle_until.is_none_or(|t| Instant::now() >= t);
        let phys = physical(monitors);
        let transient = phys
            .iter()
            .any(|(_, m)| !m.disabled && (m.width == 0 || m.height == 0));
        // Todo apagado (o sin nada activo) nunca es un estado que merezca recordarse.
        let none_active = phys.iter().all(|(_, m)| m.disabled);
        if skip_internal || self.lid_closed == Some(true) || !settled || transient || none_active {
            self.diverged = None;
            return;
        }
        // Lo aplicado que ya se ve en vivo queda confirmado; si el modo es otro, Hyprland
        // no lo aceptó (ancho de banda): no es una elección del usuario.
        let mut rejected = Vec::new();
        for (id, m) in &phys {
            let Some(applied) = self.unconfirmed.get(id) else {
                continue;
            };
            if m.disabled {
                continue;
            }
            if same_mode(applied, &MonitorConf::of(m)) {
                self.unconfirmed.remove(id);
            } else {
                rejected.push(id.clone());
            }
        }
        let Ok(Some(mut db)) = Db::load() else { return };
        // Con un monitor olvidado conectado, la combinación no se aprende (su perfil lo
        // incluiría) hasta el próximo cambio de pantallas (ver `plan`).
        if phys.iter().any(|(id, _)| db.forgotten.contains(id)) {
            self.diverged = None;
            return;
        }
        let mut probe = Db {
            monitors: db.monitors.clone(),
            ..Db::default()
        };
        probe.remember(monitors);
        let k = key(&phys);
        let live = probe.profiles.get(&k);
        let unchanged = match (live, db.profiles.get(&k)) {
            (Some(l), Some(old)) => profile_close(l, old),
            (None, None) => true,
            _ => false,
        };
        if unchanged {
            // Lo aplicado ya está en vivo: Hyprland lo aceptó. Sin esto los intentos se
            // acumulan entre conexiones (cada vez que se reconecta el mismo monitor la
            // huella es la misma) y a la tercera se daría por "no aceptado" y se
            // recordaría el estado por defecto de Hyprland en lugar del perfil.
            self.attempts.clear();
            self.diverged = None;
            return;
        }
        let fp = serde_json::to_string(&live).unwrap_or_default();
        match &self.diverged {
            Some((since, f)) if *f == fp => {
                if since.elapsed() >= LEARN_AFTER {
                    let old = db.monitors.clone();
                    db.remember(monitors);
                    keep_monitor_memory(&mut db, &old, &rejected);
                    // Lo que solo difiere por redondeo del refresco (119,98 vs 120) conserva
                    // el valor recordado: no se reescribe ni se reaplica.
                    for (id, conf) in db.monitors.iter_mut() {
                        if let Some(o) = old.get(id).filter(|o| conf_close(o, conf)) {
                            *conf = o.clone();
                        }
                    }
                    if let Some(profile) = db.profiles.get_mut(&k) {
                        for (id, pl) in profile.iter_mut() {
                            if let Some(o) = old.get(id).filter(|o| conf_close(o, &pl.conf)) {
                                pl.conf = o.clone();
                            }
                        }
                    }
                    let saved = db.save();
                    if let Err(e) = &saved
                        && self.learn_error.as_ref() != Some(e)
                    {
                        // Se reintenta al seguir distinto; el mismo error no se repite.
                        clamshell::log(&format!("no se pudo guardar lo aprendido ({k}): {e}"));
                    }
                    self.learn_error = saved.as_ref().err().cloned();
                    if saved.is_ok() {
                        clamshell::log(&format!("configuración aprendida: {k}"));
                        // Al fichero, con el refresco recordado (120, no 119,98).
                        let mut out = monitors.to_vec();
                        for (id, m) in &phys {
                            if let (Some(c), Some(o)) = (
                                db.monitors.get(id),
                                out.iter_mut().find(|o| o.name == m.name),
                            ) && conf_close(c, &MonitorConf::of(o))
                            {
                                o.refresh_rate = c.refresh;
                            }
                        }
                        self.queue_sync(&out);
                    }
                    self.diverged = None;
                }
            }
            _ => self.diverged = Some((Instant::now(), fp)),
        }
    }

    /// Se creó o movió un espacio de trabajo: si el conjunto de monitores no ha cambiado
    /// (si cambió, se ocupa el siguiente `tick`), se anota dónde vive.
    pub fn workspaces_changed(&mut self, hypr: &crate::ipc::Hyprland) {
        let Some(last) = &self.last else { return };
        let Ok(monitors) = hypr.monitors() else {
            return;
        };
        let phys = physical(&monitors);
        let mut ids: Vec<MonitorId> = phys.iter().map(|(id, _)| id.clone()).collect();
        ids.sort_unstable();
        if &ids == last {
            self.track_workspaces(hypr, &monitors, &phys);
        }
    }

    /// Recuerda en qué monitor vive cada espacio de trabajo y, cuando un monitor vuelve a
    /// estar activo (reconexión, tapa abierta), le devuelve los suyos: Hyprland los movió
    /// a otra pantalla al perderlo y no los devuelve. `live` es el estado real: en `phys`
    /// la interna retenida por el modo tapa figura activa, pero sus espacios están en otra.
    fn track_workspaces(
        &mut self,
        hypr: &crate::ipc::Hyprland,
        live: &[Monitor],
        phys: &[(MonitorId, Monitor)],
    ) {
        let active: BTreeSet<MonitorId> = phys
            .iter()
            .filter(|(_, m)| {
                live.iter()
                    .find(|l| l.name == m.name)
                    .is_some_and(|l| !l.disabled && l.mirror.is_none())
            })
            .map(|(id, _)| id.clone())
            .collect();
        let gained: Vec<MonitorId> = match &self.ws_active {
            Some(before) => active.difference(before).cloned().collect(),
            None => vec![],
        };
        self.ws_active = Some(active.clone());
        let homes_pending = gained.iter().any(|g| self.ws_home.values().any(|h| h == g));
        // Con una sola pantalla no hay nada que aprender: ni se consulta a Hyprland.
        if active.len() < 2 && !homes_pending {
            return;
        }
        let Ok(list) = hypr.workspaces() else { return };
        let id_of = |name: &str| phys.iter().find(|(_, m)| m.name == name).map(|(id, _)| id);
        if homes_pending {
            for ws in list.iter().filter(|w| !w.is_special()) {
                let Some(home) = self.ws_home.get(&ws.name).filter(|h| gained.contains(h)) else {
                    continue;
                };
                if id_of(&ws.monitor) == Some(home) {
                    continue;
                }
                let Some((_, target)) = phys.iter().find(|(id, _)| id == home) else {
                    continue;
                };
                match hypr.move_workspace(&ws.selector(), &target.name) {
                    Ok(()) => clamshell::log(&format!(
                        "espacio de trabajo {} devuelto a {}",
                        ws.name, target.name
                    )),
                    Err(e) => clamshell::log(&format!(
                        "no se pudo devolver el espacio de trabajo {} a {}: {e}",
                        ws.name, target.name
                    )),
                }
            }
            // Las posiciones se vuelven a leer en el siguiente ciclo.
            return;
        }
        self.ws_home
            .retain(|name, _| list.iter().any(|w| &w.name == name));
        for ws in list.iter().filter(|w| !w.is_special()) {
            let Some(at) = id_of(&ws.monitor) else {
                continue;
            };
            // Si su monitor de siempre no está activo, se conserva: está de paso.
            if self
                .ws_home
                .get(&ws.name)
                .is_some_and(|home| !active.contains(home))
            {
                continue;
            }
            self.ws_home.insert(ws.name.clone(), at.clone());
        }
    }

    /// `skip_internal`: no tocar la pantalla interna (la gestiona el modo tapa).
    pub fn tick(
        &mut self,
        hypr: &crate::ipc::Hyprland,
        skip_internal: bool,
    ) -> Result<bool, String> {
        // La app está probando un cambio: ni reaplicar el perfil (una recarga de Hyprland,
        // que en Lua provoca cada aplicación, lo desharía) ni aprender. Al terminar,
        // `last` sigue siendo distinto del actual si hizo falta replanificar.
        let marker = marker_of(marker_age(&pending_marker()));
        if trial_abandoned(self.pending_seen, marker) {
            // La app murió durante la prueba y nadie la confirmó ni revirtió: se vuelve a
            // lo recordado (sin aprender el estado de prueba), acotado por MAX_ATTEMPTS.
            clamshell::log("cambio sin confirmar abandonado: se restaura lo recordado");
            let _ = std::fs::remove_file(pending_marker());
            self.pending_seen = false;
            self.last = None;
            self.diverged = None;
            self.settle_until = None;
        } else if marker == Marker::Fresh {
            self.pending_seen = true;
            self.diverged = None;
            return Ok(false);
        } else {
            self.pending_seen = false;
        }
        let monitors = hypr.monitors()?;
        let phys = physical(&monitors);
        let mut ids: Vec<MonitorId> = phys.iter().map(|(id, _)| id.clone()).collect();
        ids.sort_unstable();
        if self.last.as_ref() == Some(&ids) {
            self.learn(&monitors, skip_internal);
            self.track_workspaces(hypr, &monitors, &phys);
            return Ok(false);
        }
        if ids.is_empty() {
            // Sin monitores físicos (p. ej. durante un hotplug): no hay nada que planificar
            // ni perfil que guardar, pero al volver hay que tratarlo como un cambio.
            self.last = Some(ids);
            return Ok(false);
        }
        let previous = self.last.replace(ids.clone());
        self.unconfirmed.retain(|id, _| ids.contains(id));

        let loaded = match Db::load() {
            Ok(l) => l,
            Err(e) => {
                // No se toca el fichero: se reintenta en el siguiente ciclo.
                self.last = previous;
                return Err(e);
            }
        };
        let Some(mut db) = loaded else {
            clamshell::log("primera ejecución: importando la configuración actual de monitores");
            Db::seed(&monitors).save()?;
            return Ok(false);
        };

        let plan = plan(&mut db, &monitors, previous.as_deref());
        for id in &plan.new_monitors {
            clamshell::log(&format!("monitor nuevo: {id}"));
        }
        // Con la tapa cerrada (modo tapa), un espejo de la pantalla interna no puede
        // aplicarse: se deja como pantalla normal en su lugar y el modo tapa lo volverá a
        // duplicar al abrir la tapa.
        let internal = monitors
            .iter()
            .find(|m| m.is_internal())
            .map(clamshell::effective);
        let desired: Vec<Monitor> = plan
            .desired
            .iter()
            .cloned()
            .map(|mut d| {
                if let Some(int) = internal.as_ref().filter(|_| skip_internal)
                    && d.mirror.as_deref() == Some(int.name.as_str())
                {
                    d.mirror = None;
                    (d.x, d.y) = (int.x, int.y);
                    self.unmirrored.push(d.name.clone());
                }
                d
            })
            .collect();
        let to_apply: Vec<Monitor> = desired
            .iter()
            .zip(monitors.iter().filter(|m| !m.is_virtual()))
            .filter(|(d, actual)| !same(d, actual))
            .filter(|(d, _)| !(skip_internal && d.is_internal()))
            .map(|(d, _)| d.clone())
            .collect();
        // Nunca dejar Hyprland sin ninguna salida activa: estado final de cada monitor
        // = el deseado si se va a aplicar, o el actual si no se toca.
        let would_be_active = monitors.iter().filter(|m| !m.is_virtual()).any(|actual| {
            to_apply
                .iter()
                .find(|d| d.name == actual.name)
                .map_or(!actual.disabled, |d| !d.disabled)
        });
        if to_apply.is_empty() {
            self.attempts.clear();
        }
        let mut gave_up = false;
        if !to_apply.is_empty()
            && would_be_active
            && !may_apply(
                &mut self.attempts,
                attempt_fingerprint(&to_apply, &monitors),
            )
        {
            // Hyprland no ha aceptado el ajuste: se da por bueno el estado real.
            let names: Vec<&str> = to_apply.iter().map(|m| m.name.as_str()).collect();
            clamshell::log(&format!(
                "Hyprland no aceptó la configuración de {}; se recuerda el estado real",
                names.join(", ")
            ));
            // (solo si el estado real es presentable: no se aprende un apagado transitorio)
            let real = physical(&monitors);
            if real
                .iter()
                .any(|(_, m)| !m.disabled && m.width > 0 && m.height > 0)
            {
                let old = db.monitors.clone();
                db.remember(&monitors);
                // Lo rechazado vale para esta combinación, no para cada monitor.
                let ids: Vec<MonitorId> = real
                    .iter()
                    .filter(|(_, m)| to_apply.iter().any(|d| d.name == m.name))
                    .map(|(id, _)| id.clone())
                    .collect();
                keep_monitor_memory(&mut db, &old, &ids);
            }
            gave_up = true;
        } else if !to_apply.is_empty() && would_be_active {
            clamshell::log(&format!(
                "{} ({}): aplicando {} monitor(es)",
                if plan.from_profile {
                    "perfil conocido"
                } else {
                    "combinación nueva"
                },
                key(&physical(&monitors)),
                to_apply.len()
            ));
            if let Err(e) = config::apply_partial(hypr, &to_apply) {
                self.last = previous; // reintentar en el siguiente ciclo (acotado por MAX_ATTEMPTS)
                return Err(e);
            }
            let phys = physical(&monitors);
            for d in to_apply.iter().filter(|d| !d.disabled) {
                if let Some((id, _)) = phys.iter().find(|(_, m)| m.name == d.name) {
                    self.unconfirmed.insert(id.clone(), MonitorConf::of(d));
                }
            }
        }
        db.save()?;
        self.settle();
        if !skip_internal {
            self.queue_sync(if gave_up { &monitors } else { &plan.desired });
        }
        Ok(!to_apply.is_empty() && !gave_up)
    }
}
