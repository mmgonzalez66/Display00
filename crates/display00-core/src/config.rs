//! Generación, aplicación y guardado de la configuración de monitores.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::clamshell;
use crate::ipc::{Flavor, Hyprland, MonitorCmd, config_dir, detect_flavor, lua_quote};
use crate::monitor::Monitor;

fn mode_or_preferred(m: &Monitor) -> String {
    crate::modes::output_mode(m)
}

/// Regla Lua de un monitor (Hyprland >= 0.55).
pub fn lua_rule(m: &Monitor) -> String {
    lua_rule_vrr(m, i8::from(m.vrr), false)
}

/// Nombre de la variable Lua del fichero generado que dice si la interna arranca apagada.
const LID_VAR: &str = "display00_lid_off"; // debe coincidir con LID_PRELUDE

/// Con `lid_guard` (solo pantalla interna activa), la regla lleva `disabled = <variable>`:
/// con la tapa cerrada y un externo en uso, una recarga de Hyprland no la reenciende.
/// `vrr` -1 sigue al ajuste global (`misc:vrr`), ver [`rule_vrr`].
fn lua_rule_vrr(m: &Monitor, vrr: i8, lid_guard: bool) -> String {
    if m.disabled {
        return format!(
            "hl.monitor({{\n    output = {},\n    disabled = true\n}})\n",
            lua_quote(&m.output_id())
        );
    }
    let mut s = format!(
        "hl.monitor({{\n    output = {},\n    mode = {},\n    position = \"{}x{}\",\n    scale = {},\n",
        lua_quote(&m.output_id()),
        lua_quote(&mode_or_preferred(m)),
        m.x,
        m.y,
        trim_float(m.scale)
    );
    if m.transform != 0 {
        s.push_str(&format!("    transform = {},\n", m.transform));
    }
    if let Some(src) = &m.mirror {
        s.push_str(&format!("    mirror = {},\n", lua_quote(src)));
    }
    if lid_guard {
        s.push_str(&format!("    disabled = {LID_VAR},\n"));
    }
    s.push_str(&format!("    vrr = {vrr}\n}})\n"));
    s
}

/// Preludio Lua que calcula `display00_lid_off`: `true` solo si la tapa está cerrada, el
/// modo tapa de Display00 tiene la interna apagada (`disabled_by_us` en su fichero de
/// estado) y alguno de los externos conocidos sigue conectado. Cualquier duda (sin `io`,
/// fichero ilegible, estado obsoleto, sin externo) da `false`: la interna queda activa y
/// Hyprland nunca se queda sin salidas. El daemon corrige el resto en cuanto ve la recarga.
///
/// Solo se lee `status` de los conectores externos ya conocidos (nunca el de la interna ni
/// el de conectores desconocidos). Leer ese fichero en sysfs puede forzar un sondeo del
/// conector (lento en algunos DP/HDMI), por eso se hace solo si la tapa está cerrada y el
/// modo tapa está activo: las comprobaciones previas cortan antes.
fn lid_prelude(externals: &[String]) -> String {
    let list = externals
        .iter()
        .map(|n| lua_quote(n))
        .collect::<Vec<_>>()
        .join(", ");
    LID_PRELUDE
        .replace("@EXTERNOS@", &list)
        .replace("@CLAVE@", crate::clamshell::LID_OFF_KEY)
}

const LID_PRELUDE: &str = r#"-- Display00: con la tapa cerrada y un monitor externo en uso, la pantalla interna se
-- declara apagada para que una recarga de Hyprland no la reenciende. Si algo falla o
-- no hay externo, queda activa.
local function display00_probe()
    local function read(path)
        local f = io.open(path, "r")
        if not f then return nil end
        local s = f:read("*a")
        f:close()
        return s
    end
    local closed = false
    for _, n in ipairs({ "LID", "LID0", "LID1", "LID2" }) do
        local s = read("/proc/acpi/button/lid/" .. n .. "/state")
        if s then
            closed = s:find("closed", 1, true) ~= nil
            break
        end
    end
    if not closed then return false end
    local base = os.getenv("XDG_STATE_HOME")
    if not base or base == "" then base = (os.getenv("HOME") or "") .. "/.local/state" end
    local st = read(base .. "/display00/clamshell.json")
    if not (st and st:find('"@CLAVE@"%s*:%s*true')) then return false end
    for _, name in ipairs({ @EXTERNOS@ }) do
        for card = 0, 3 do
            local s = read("/sys/class/drm/card" .. card .. "-" .. name .. "/status")
            if s and s:find("^connected") then return true end
        end
    end
    return false
end
local display00_lid_off = select(2, pcall(display00_probe)) == true

"#;

/// Argumento de `hyprctl keyword monitor` (la regla clásica sin `monitor=`).
pub fn classic_keyword(m: &Monitor) -> String {
    classic_keyword_vrr(m, i8::from(m.vrr))
}

/// Con `vrr` negativo la regla no lo lleva: Hyprland usa el ajuste global (`misc:vrr`).
fn classic_keyword_vrr(m: &Monitor, vrr: i8) -> String {
    if m.disabled {
        return format!("{},disable", m.output_id());
    }
    let mirror = m
        .mirror
        .as_ref()
        .map(|src| format!(",mirror,{src}"))
        .unwrap_or_default();
    let vrr = if vrr < 0 {
        String::new()
    } else {
        format!(",vrr,{vrr}")
    };
    format!(
        "{},{},{}x{},{},transform,{}{vrr}{mirror}",
        m.output_id(),
        mode_or_preferred(m),
        m.x,
        m.y,
        trim_float(m.scale),
        m.transform,
    )
}

/// Regla en formato clásico `hyprland.conf`.
pub fn conf_rule(m: &Monitor) -> String {
    format!("monitor={}\n", classic_keyword(m))
}

/// Valor `vrr` de la regla previa de un monitor (-1 a 3), si la tiene.
fn previous_vrr(previous: &[(String, String)], m: &Monitor, lua: bool) -> Option<i8> {
    let rule = previous
        .iter()
        .find(|(o, _)| *o == m.output_id() || *o == m.name)?;
    let v: String = if lua {
        let i = rule.1.find("vrr")?;
        rule.1[i + 3..]
            .trim_start()
            .strip_prefix('=')?
            .trim_start()
            .chars()
            .take_while(|c| *c == '-' || c.is_ascii_digit())
            .collect()
    } else {
        let mut it = rule.1.trim().split(',').map(str::trim);
        it.find(|t| *t == "vrr")?;
        it.next()?.to_string()
    };
    v.parse::<i8>().ok().filter(|v| (-1..=3).contains(v))
}

/// Valor `vrr` de la regla de un monitor:
/// - 2 o 3 (solo pantalla completa...) de la regla previa se conservan: la app solo sabe
///   si el VRR está activo ahora (bool) y los reescribiría como 0 o 1.
/// - Si el estado coincide con el que daría el ajuste global `misc:vrr` (`global`, de
///   Hyprland), -1: la regla lo hereda en lugar de fijarlo. Con un global 2 o 3 el estado
///   en vivo depende de si hay algo a pantalla completa, así que siempre se hereda: un
///   monitor nuevo no anula `misc:vrr = 2` con un `vrr 0` explícito.
/// - Si no, 0 o 1 según el estado.
pub(crate) fn rule_vrr(vrr: bool, previous: Option<i8>, global: Option<u8>) -> i8 {
    match (previous, global) {
        (Some(v @ (2 | 3)), _) => v,
        (_, Some(g)) if g >= 2 || vrr == (g == 1) => -1,
        _ => i8::from(vrr),
    }
}

/// `misc:vrr` de la instancia de Hyprland en marcha (nunca en los tests: no se consulta
/// la sesión real).
fn global_vrr() -> Option<u8> {
    // DISPLAY00_ASSUME_CONNECTORS: tests de integración (tampoco tocan la sesión real).
    if cfg!(test) || std::env::var_os("DISPLAY00_ASSUME_CONNECTORS").is_some() {
        return None;
    }
    Hyprland::discover().ok()?.global_vrr()
}

/// Reglas previas del fichero de monitores (para conservar sus valores `vrr`).
fn file_rules() -> (Vec<(String, String)>, bool) {
    let path = target_file();
    let lua = path.extension().is_some_and(|e| e == "lua");
    let existing = std::fs::read_to_string(&path).unwrap_or_default();
    let rules = if lua {
        lua_blocks(&existing)
    } else {
        conf_lines(&existing)
    };
    (rules, lua)
}

fn trim_float(v: f64) -> String {
    // Una escala no finita (db editada) rompería la regla (`inf.0`): se usa 1.
    let v = if v.is_finite() { v } else { 1.0 };
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.contains('.') {
        s.to_string()
    } else {
        format!("{s}.0")
    }
}

const HEADER_LUA: &str = "-- Generado por Display00. Se puede editar desde la app.\n\n";
const HEADER_CONF: &str = "# Generado por Display00. Se puede editar desde la app.\n\n";

/// Copia de la lista con los gemelos marcados (`dup_desc`): la que llega de la interfaz no
/// trae la marca (no se serializa) y una regla `desc:` se aplicaría a los dos monitores.
fn with_twins(monitors: &[Monitor]) -> Vec<Monitor> {
    let mut list = monitors.to_vec();
    crate::monitor::mark_twins(&mut list);
    list
}

pub fn to_lua(monitors: &[Monitor]) -> String {
    let monitors = &with_twins(monitors);
    let mut s = String::from(HEADER_LUA);
    monitors.iter().for_each(|m| s.push_str(&lua_rule(m)));
    s
}

pub fn to_conf(monitors: &[Monitor]) -> String {
    let monitors = &with_twins(monitors);
    let mut s = String::from(HEADER_CONF);
    monitors.iter().for_each(|m| s.push_str(&conf_rule(m)));
    s
}

// ---------------------------------------------------------------------------
// Aplicar en caliente
// ---------------------------------------------------------------------------

/// Aplica la disposición en Hyprland (no persiste: se pierde al recargar).
pub fn apply(hypr: &Hyprland, monitors: &[Monitor]) -> Result<(), String> {
    if monitors.iter().all(|m| m.disabled) {
        return Err("No se pueden desactivar todas las pantallas".into());
    }
    apply_partial(hypr, monitors)
}

/// Aplica solo los monitores indicados (el resto no se toca).
pub fn apply_partial(hypr: &Hyprland, monitors: &[Monitor]) -> Result<(), String> {
    if monitors.is_empty() {
        return Ok(());
    }
    let monitors = &with_twins(monitors);
    // Primero los activos y después los que se desactivan, para que Hyprland nunca se
    // quede sin salidas a mitad del cambio.
    // Orden: pantallas normales, después las que duplican (su origen ya existe) y por
    // último las que se desactivan.
    // El mismo `vrr` que irá al fichero: heredar el global si coincide, conservar 2/3.
    let (rules, lua) = file_rules();
    let global = hypr.global_vrr();
    let cmd = |m: &Monitor| {
        let vrr = rule_vrr(m.vrr, previous_vrr(&rules, m, lua), global);
        MonitorCmd {
            lua: lua_rule_vrr(m, vrr, false),
            classic: classic_keyword_vrr(m, vrr),
        }
    };
    let mut cmds: Vec<MonitorCmd> = Vec::new();
    cmds.extend(
        monitors
            .iter()
            .filter(|m| !m.disabled && m.mirror.is_none())
            .map(cmd),
    );
    cmds.extend(
        monitors
            .iter()
            .filter(|m| !m.disabled && m.mirror.is_some())
            .map(cmd),
    );
    cmds.extend(
        monitors
            .iter()
            .filter(|m| m.disabled && !clamshell::is_held(m))
            .map(cmd),
    );
    hypr.apply_monitor_cmds(&cmds)
}

// ---------------------------------------------------------------------------
// Guardar en disco
// ---------------------------------------------------------------------------

/// Fichero de monitores: `monitors.lua` si la config es Lua, si no `monitors.conf`.
pub fn target_file() -> PathBuf {
    monitors_file(&config_dir())
}

pub(crate) fn monitors_file(dir: &Path) -> PathBuf {
    match detect_flavor(dir) {
        Flavor::Lua => dir.join("monitors.lua"),
        Flavor::Classic => dir.join("monitors.conf"),
    }
}

/// Valor de cadena Lua (con escapes) que sigue a `output =` en un bloque.
fn lua_output(block: &str) -> Option<String> {
    let mut from = 0;
    while let Some(i) = block[from..].find("output") {
        let at = from + i;
        from = at + 1;
        let before = block[..at].chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
            continue;
        }
        let rest = block[at + 6..].trim_start().strip_prefix('=')?.trim_start();
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let mut out = String::new();
        let mut chars = rest[1..].chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                c if c == quote => return Some(out),
                '\\' => match chars.next()? {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    d if d.is_ascii_digit() => {
                        let mut n = d.to_digit(10)?;
                        for _ in 0..2 {
                            match chars.peek().and_then(|c| c.to_digit(10)) {
                                Some(v) => {
                                    n = n * 10 + v;
                                    chars.next();
                                }
                                None => break,
                            }
                        }
                        out.push(char::from_u32(n)?);
                    }
                    o => out.push(o),
                },
                c => out.push(c),
            }
        }
        return None;
    }
    None
}

/// Reglas `hl.monitor({...})` / `hl.monitor{...}` de un fichero Lua existente: (output,
/// texto). Solo bloques que empiezan una línea (no comentados) y con el cierre buscado
/// respetando cadenas, para que un `})` dentro de una descripción no corte la regla.
fn lua_blocks(src: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = src.split('\n').collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let Some((col, open, close)) =
            crate::takeover::lua_monitor_call(line).filter(|(c, ..)| line[..*c].trim().is_empty())
        else {
            i += 1;
            continue;
        };
        let end = crate::takeover::block_end(&lines, i, col, open, close, "--");
        let text = lines[i..=end]
            .iter()
            .map(|l| l.trim_end_matches('\r'))
            .collect::<Vec<_>>()
            .join("\n");
        if let Some(output) = lua_output(&text) {
            out.push((output, format!("{}\n", text.trim_start())));
        }
        i = end + 1;
    }
    out
}

/// Regla leída de un `monitors.lua`: (output, configuración, posición).
pub type ParsedRule = (String, crate::profiles::MonitorConf, Option<(i32, i32)>);

/// Lee las reglas de monitor de un `monitors.lua` (para importarlas la primera vez).
pub fn parse_lua_rules(src: &str) -> Vec<ParsedRule> {
    fn field<'a>(block: &'a str, name: &str) -> Option<&'a str> {
        block.lines().find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k.trim() == name).then(|| v.trim().trim_end_matches(',').trim().trim_matches('"'))
        })
    }
    lua_blocks(src)
        .into_iter()
        .filter_map(|(output, block)| {
            if field(&block, "disabled") == Some("true") {
                return None;
            }
            let mode = field(&block, "mode")?;
            let (w, h, hz) = match crate::modes::parse_modeline(mode) {
                Some((w, h, hz)) => (w.to_string(), h.to_string(), format!("{hz:.2}")),
                None => {
                    let (res, hz) = mode.split_once('@')?;
                    let (w, h) = res.split_once('x')?;
                    (w.to_string(), h.to_string(), hz.to_string())
                }
            };
            let pos = field(&block, "position")
                .and_then(|p| p.split_once('x'))
                .and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)));
            Some((
                output,
                crate::profiles::MonitorConf {
                    width: w.parse().ok()?,
                    height: h.parse().ok()?,
                    refresh: hz.parse().ok()?,
                    scale: field(&block, "scale")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(1.0),
                    transform: field(&block, "transform")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0),
                    vrr: field(&block, "vrr").is_some_and(|v| v != "0" && v != "false"),
                },
                pos,
            ))
        })
        .collect()
}

/// Reglas `monitor=` de un fichero conf existente: (output, línea).
fn conf_lines(src: &str) -> Vec<(String, String)> {
    src.lines()
        .filter_map(|l| {
            let t = l.trim();
            let v = t.strip_prefix("monitor")?.trim_start().strip_prefix('=')?;
            let output = v.split(',').next()?.trim().to_string();
            Some((output, format!("{t}\n")))
        })
        .collect()
}

/// Genera el contenido a guardar: reglas de los monitores conectados + reglas previas de
/// monitores que ahora no están conectados (para no perderlas).
pub fn render_file(monitors: &[Monitor], existing: &str, lua: bool) -> String {
    render_file_vrr(monitors, existing, lua, None)
}

/// Contenido completo que guardaría [`save`] ahora (reglas, VRR global de la sesión y
/// bloque de arranque sin systemd).
pub fn render_current(monitors: &[Monitor], existing: &str, lua: bool) -> String {
    with_autostart(&render_file_vrr(monitors, existing, lua, global_vrr()), lua)
}

/// Como [`render_file`], con el `misc:vrr` global de Hyprland (ver [`rule_vrr`]).
pub fn render_file_vrr(
    monitors: &[Monitor],
    existing: &str,
    lua: bool,
    global_vrr: Option<u8>,
) -> String {
    let monitors = &with_twins(monitors);
    let current: Vec<String> = monitors.iter().map(Monitor::output_id).collect();
    let previous = if lua {
        lua_blocks(existing)
    } else {
        conf_lines(existing)
    };
    let mut s = String::from(if lua { HEADER_LUA } else { HEADER_CONF });
    // Si el modo tapa tiene la interna desactivada, se guarda su configuración real para
    // que no arranque apagada la próxima vez.
    let mut shown: Vec<Monitor> = monitors.iter().map(clamshell::effective).collect();
    // Nunca escribir una disposición sin ninguna salida activa (pantalla en negro al
    // recargar): se rescata la interna (o la primera) con su modo preferido.
    if !shown.is_empty() && shown.iter().all(|m| m.disabled) {
        let i = shown.iter().position(Monitor::is_internal).unwrap_or(0);
        let m = &mut shown[i];
        m.disabled = false;
        (m.width, m.height) = (0, 0);
        if !Monitor::scale_ok(m.scale) {
            m.scale = 1.0;
        }
    }
    // Un monitor que se duplica a sí mismo se quedaría sin imagen.
    for m in &mut shown {
        if m.mirror.as_ref() == Some(&m.name) {
            m.mirror = None;
        }
    }
    // Un espejo hacia una salida desactivada, desconocida o en ciclo dejaría sin imagen:
    // la pantalla queda como normal.
    let snapshot: Vec<(String, bool, Option<String>)> = shown
        .iter()
        .map(|m| (m.name.clone(), m.disabled, m.mirror.clone()))
        .collect();
    for m in &mut shown {
        let Some(src) = m.mirror.clone() else {
            continue;
        };
        let mut cur = src;
        let mut ok = false;
        for _ in 0..=snapshot.len() {
            match snapshot.iter().find(|(n, ..)| *n == cur) {
                Some((_, true, _)) | None => break,
                Some((n, false, _)) if *n == m.name => break,
                Some((_, false, None)) => {
                    ok = true;
                    break;
                }
                Some((_, false, Some(next))) => cur = next.clone(),
            }
        }
        if !ok {
            m.mirror = None;
        }
    }
    if lua && shown.iter().any(|m| m.is_internal() && !m.disabled) {
        let mut externals: Vec<String> = shown
            .iter()
            .filter(|m| !m.is_internal() && !m.disabled && !m.is_virtual())
            .map(|m| m.name.clone())
            .collect();
        externals.sort_unstable();
        externals.dedup();
        s.push_str(&lid_prelude(&externals));
    }
    for m in &shown {
        let vrr = rule_vrr(m.vrr, previous_vrr(&previous, m, lua), global_vrr);
        s.push_str(&if lua {
            lua_rule_vrr(m, vrr, m.is_internal() && !m.disabled)
        } else {
            format!("monitor={}\n", classic_keyword_vrr(m, vrr))
        });
    }
    let kept: Vec<_> = previous
        .into_iter()
        // Se descarta si es de un monitor conectado, tanto por `desc:` como por nombre.
        // También la `desc:` de uno que ahora se identifica por conector (dos iguales):
        // seguiría aplicándose a ambos y pisaría sus reglas.
        .filter(|(o, _)| {
            !current.contains(o)
                && !monitors.iter().any(|m| {
                    &m.name == o
                        || o.strip_prefix("desc:")
                            .is_some_and(|d| !d.is_empty() && d == m.description)
                })
        })
        .collect();
    if !kept.is_empty() {
        s.push_str(if lua {
            "\n-- Monitores no conectados ahora mismo (se conservan)\n"
        } else {
            "\n# Monitores no conectados ahora mismo (se conservan)\n"
        });
        kept.iter().for_each(|(_, rule)| s.push_str(rule));
    }
    s
}

// ---------------------------------------------------------------------------
// Copias de seguridad (fuera de la carpeta de configuración, que puede ser un repo)
// ---------------------------------------------------------------------------

/// Carpeta de copias: `$DISPLAY00_BACKUP_DIR` (tests) o `~/.local/state/display00/backups`.
pub(crate) fn backup_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("DISPLAY00_BACKUP_DIR") {
        return PathBuf::from(d);
    }
    if cfg!(test) {
        return std::env::temp_dir().join(format!("d00-backups-test-{}", std::process::id()));
    }
    std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("display00")
        .join("backups")
}

/// Ruta de la copia de `orig` con un sufijo (`.bak`, `.display00-orig`...): lleva la ruta
/// real del original en el nombre (`/` → `%`), así que no choca con otros ficheros.
pub(crate) fn backup_path(orig: &Path, suffix: &str) -> PathBuf {
    let real = std::fs::canonicalize(orig).unwrap_or_else(|_| orig.to_path_buf());
    let flat = real.to_string_lossy().replace('/', "%");
    backup_dir().join(format!("{flat}{suffix}"))
}

/// Guarda una copia (crea la carpeta). Con `once`, no sobrescribe una existente.
pub(crate) fn write_backup(
    orig: &Path,
    suffix: &str,
    content: &str,
    once: bool,
) -> std::io::Result<PathBuf> {
    let b = backup_path(orig, suffix);
    std::fs::create_dir_all(b.parent().unwrap_or(Path::new(".")))?;
    if !(once && b.exists()) {
        write_atomic(&b, content)?;
    }
    Ok(b)
}

/// Copia `.bak` móvil + la primera versión anterior a Display00 (`.display00-orig`, una
/// sola vez; se omite si el fichero ya lo generó Display00).
fn backup_existing(path: &Path, existing: &str) -> Result<(), String> {
    let err = |e: std::io::Error| format!("No se pudo crear la copia de seguridad: {e}");
    write_backup(path, ".bak", existing, false).map_err(err)?;
    if !existing.starts_with(HEADER_LUA.trim_end()) && !existing.starts_with(HEADER_CONF.trim_end())
    {
        write_backup(path, ".display00-orig", existing, true).map_err(err)?;
    }
    Ok(())
}

/// Escribe `content` en `tmp` y lo lleva a disco (`fsync`) antes de que el llamador haga
/// `rename`: sin él, un corte de luz justo después puede dejar el fichero final vacío
/// (ext4/btrfs con asignación diferida) y se perderían perfiles o ajustes.
pub(crate) fn write_synced(tmp: &Path, content: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::create(tmp)?;
    f.write_all(content)?;
    f.sync_all()
}

/// Escribe un fichero con temporal + `rename` en su carpeta (nunca queda a medias).
/// Sigue los enlaces simbólicos (se escribe el fichero real, el enlace se conserva) y
/// mantiene los permisos. Si no se puede crear el temporal (carpeta de solo lectura) o
/// sustituir el fichero (montaje de un solo fichero...) escribe directamente; si lo que
/// falla es la propia escritura (disco lleno, cuota...), devuelve el error sin tocar el
/// original: reescribirlo a mano lo dejaría truncado.
pub fn write_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    // Varios hilos del mismo proceso (comandos de la app) pueden guardar a la vez.
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let real = resolve_target(path);
    // Contenido idéntico: no se toca el fichero (Hyprland vigila su configuración y
    // recarga con cualquier escritura o `rename`, aunque no cambie nada).
    if std::fs::read(&real).is_ok_and(|cur| cur == content.as_bytes()) {
        return Ok(());
    }
    let name = real.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = real.with_file_name(format!(
        ".{name}.d00-tmp-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let mut f = match std::fs::File::create(&tmp) {
        Ok(f) => f,
        // Carpeta de solo escritura para el fichero (no se pueden crear temporales): se
        // escribe directamente. Cualquier otro error (disco lleno, cuota...) se devuelve
        // sin tocar el original: reescribirlo a mano podría dejarlo vacío.
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            return std::fs::write(&real, content);
        }
        Err(e) => return Err(e),
    };
    let written = f.write_all(content.as_bytes()).and_then(|()| {
        if let Ok(meta) = std::fs::metadata(&real) {
            f.set_permissions(meta.permissions())?;
        }
        f.sync_all()
    });
    drop(f);
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, &real).or_else(|e| {
        let _ = std::fs::remove_file(&tmp);
        // Solo si el fichero no admite `rename` (montaje de un solo fichero, EBUSY).
        if e.raw_os_error() == Some(libc::EBUSY) {
            std::fs::write(&real, content)
        } else {
            Err(e)
        }
    })
}

/// Ruta real donde escribir: sigue los enlaces simbólicos, también los rotos (si no, el
/// `rename` sustituiría el enlace de los dotfiles por un fichero normal).
fn resolve_target(path: &Path) -> PathBuf {
    if let Ok(real) = std::fs::canonicalize(path) {
        return real;
    }
    match std::fs::read_link(path) {
        Ok(t) => path.parent().map_or(t.clone(), |p| p.join(&t)),
        Err(_) => path.to_path_buf(),
    }
}

/// Líneas de un fichero de monitores que Display00 no sabe regenerar: todo lo que no sea
/// una regla de monitor, un comentario, una línea vacía, el preludio de la tapa o el
/// bloque de arranque. [`save`] reescribe el fichero entero, así que se perderían.
pub fn foreign_lines(existing: &str, lua: bool) -> Vec<String> {
    let src = strip_autostart(existing);
    let lines: Vec<&str> = src.split('\n').collect();
    let comment = if lua { "--" } else { "#" };
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim();
        if lua {
            if t.starts_with("local function display00_probe(")
                && let Some(k) = lines[i..]
                    .iter()
                    .position(|l| l.trim_start().starts_with("local display00_lid_off ="))
            {
                i += k + 1;
                continue;
            }
            if let Some((col, open, close)) = crate::takeover::lua_monitor_call(line)
                .filter(|(c, ..)| line[..*c].trim().is_empty())
            {
                let end = crate::takeover::block_end(&lines, i, col, open, close, comment);
                // Solo es regenerable si se sabe de qué salida es (si no, `render_file` la
                // descartaría).
                if lua_output(&lines[i..=end].join("\n")).is_some() {
                    i = end + 1;
                    continue;
                }
            }
        } else if t
            .strip_prefix("monitor")
            .is_some_and(|r| r.trim_start().starts_with('='))
        {
            i += 1;
            continue;
        }
        if !t.is_empty() && !t.starts_with(comment) {
            out.push(t.to_string());
        }
        i += 1;
    }
    out
}

/// Guarda la disposición (con copia `.bak` del fichero anterior). Devuelve la ruta.
pub fn save(monitors: &[Monitor]) -> Result<PathBuf, String> {
    let path = target_file();
    let lua = path.extension().is_some_and(|e| e == "lua");
    // Si existe pero no se puede leer, no se sobrescribe: se perderían las reglas previas.
    let existing = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("No se pudo leer {}: {e}", path.display())),
    };
    // Fichero con configuración propia del usuario (`workspace=`, binds, código Lua...):
    // regenerarlo la borraría. No se toca.
    if let Some(first) = foreign_lines(&existing, lua).first() {
        return Err(format!(
            "{} contiene configuración que no es de monitores (p. ej. «{first}»). Display00 \
             no lo sobrescribe para no perderla: mueve esas líneas a otro fichero.",
            path.display()
        ));
    }
    let content = render_current(monitors, &existing, lua);
    if content == existing {
        return Ok(path); // sin cambios: no se escribe nada (ni copia de seguridad)
    }
    if !existing.is_empty() {
        backup_existing(&path, &existing)?;
    }
    write_atomic(&path, &content)
        .map_err(|e| format!("No se pudo escribir {}: {e}", path.display()))?;
    Ok(path)
}

// ---------------------------------------------------------------------------
// Arranque del daemon con Hyprland en sistemas sin systemd
// ---------------------------------------------------------------------------
//
// Hyprland no ejecuta el autoarranque XDG: sin un gestor de usuario de systemd (Void,
// Gentoo con OpenRC, Artix...) el daemon solo arrancaría al abrir la app. En ese modo el
// fichero de monitores (que Display00 ya gestiona y la configuración principal incluye)
// lleva también la orden de arrancarlo. La copia que sobre (si ya hay uno en marcha)
// espera sin hacer nada gracias al cerrojo de instancia única del daemon.

const AUTOSTART_BEGIN: &str = ">>> display00d: arranque con Hyprland (sistema sin systemd)";
const AUTOSTART_END: &str = "<<< display00d";

/// Comillas simples de `sh` (Hyprland ejecuta las órdenes con `sh -c`).
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Bloque que arranca `bin` al iniciar Hyprland (sintaxis Lua o clásica).
pub fn autostart_block(bin: &Path, lua: bool) -> String {
    let cmd = sh_quote(&bin.to_string_lossy());
    if lua {
        format!(
            "\n-- {AUTOSTART_BEGIN}\nhl.on(\"hyprland.start\", function()\n    hl.exec_cmd({})\nend)\n-- {AUTOSTART_END}\n",
            lua_quote(&cmd)
        )
    } else {
        // En la sintaxis clásica `#` abre un comentario; `##` es un `#` literal.
        format!(
            "\n# {AUTOSTART_BEGIN}\nexec-once = {}\n# {AUTOSTART_END}\n",
            cmd.replace('#', "##")
        )
    }
}

/// Quita el bloque de arranque (si lo hay) de un fichero de monitores.
fn strip_autostart(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    // Líneas del bloque abierto: si falta la marca de cierre (editado a mano), se
    // conservan, para no borrar el resto del fichero.
    let mut block: Option<String> = None;
    for line in content.split_inclusive('\n') {
        let l = line.trim_start_matches(['#', '-', ' ']).trim_end();
        if let Some(b) = block.as_mut() {
            b.push_str(line);
            if l == AUTOSTART_END {
                block = None;
                // La línea en blanco que lo precede también es nuestra.
                if out.ends_with("\n\n") {
                    out.pop();
                }
            }
            continue;
        }
        if l == AUTOSTART_BEGIN {
            block = Some(line.to_string());
            continue;
        }
        out.push_str(line);
    }
    if let Some(b) = block {
        out.push_str(&b);
    }
    out
}

/// Contenido del fichero con el bloque de arranque al día: presente solo si el servicio
/// está en modo sin systemd (ver `service::hyprland_autostart`).
pub fn with_autostart(content: &str, lua: bool) -> String {
    let mut s = strip_autostart(content);
    if let Some(bin) = crate::service::hyprland_autostart() {
        if !s.is_empty() && !s.ends_with('\n') {
            s.push('\n');
        }
        s.push_str(&autostart_block(&bin, lua));
    }
    s
}

/// Si, sin systemd, el fichero de monitores arranca de verdad el daemon con Hyprland.
pub fn autostart_programmed() -> bool {
    let path = target_file();
    let Ok(existing) = std::fs::read_to_string(&path) else {
        return false;
    };
    let lua = path.extension().is_some_and(|e| e == "lua");
    crate::service::hyprland_autostart().is_some() && with_autostart(&existing, lua) == existing
}

/// Pone al día el bloque de arranque del fichero de monitores, si ya existe (si no, se
/// añadirá al crearlo). No toca nada más del fichero.
pub fn sync_autostart() -> Result<(), String> {
    let path = target_file();
    let existing = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("No se pudo leer {}: {e}", path.display())),
    };
    let lua = path.extension().is_some_and(|e| e == "lua");
    let content = with_autostart(&existing, lua);
    if content != existing {
        write_atomic(&path, &content)
            .map_err(|e| format!("No se pudo escribir {}: {e}", path.display()))?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Comprobar / añadir el include del fichero de monitores en la config principal
// ---------------------------------------------------------------------------

/// Si la configuración principal carga el fichero de monitores de Display00.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IncludeStatus {
    pub flavor: Flavor,
    /// Fichero de monitores que escribe Display00.
    pub file: PathBuf,
    /// Configuración principal (`hyprland.lua` / `hyprland.conf`).
    pub main: PathBuf,
    pub included: bool,
    /// `false` si la config principal es de solo lectura (p. ej. NixOS / Home Manager).
    pub writable: bool,
    /// Línea que hay que añadir a la config principal.
    pub line: String,
}

pub fn include_status() -> IncludeStatus {
    include_status_in(&config_dir())
}

fn tilde(p: &Path) -> String {
    match std::env::var_os("HOME").map(PathBuf::from) {
        Some(h) if p.starts_with(&h) => format!("~/{}", p.strip_prefix(h).unwrap().display()),
        _ => p.display().to_string(),
    }
}

/// Líneas de código (sin comentarios ni vacías).
fn code_lines(src: &str, comment: &str) -> Vec<String> {
    src.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with(comment))
        .map(str::to_owned)
        .collect()
}

/// ¿Esta línea carga el fichero de monitores `file`? Se compara la ruta resuelta (no
/// subcadenas): `source = ~/.config/hypr/configs/monitors.conf` o
/// `require("config.monitors")` son otros ficheros y no cuentan como incluido.
fn line_includes(flavor: Flavor, line: &str, file: &Path, dir: &Path) -> bool {
    use crate::takeover::{expand_conf, glob_match, lua_include_arg, lua_target};
    match flavor {
        Flavor::Lua => lua_include_arg(line).is_some_and(|arg| {
            // Misma regla que el recorrido de `takeover`.
            let target = lua_target(&arg, dir, line.contains("require"));
            same_path(&target, file)
        }),
        Flavor::Classic => {
            let Some(raw) = source_path(line) else {
                return false;
            };
            if expand_conf(raw, dir, &[])
                .iter()
                .any(|t| same_path(t, file))
            {
                return true;
            }
            // Comodín de la misma carpeta (`~/.config/hypr/*.conf`) aunque el fichero de
            // monitores aún no exista.
            let (parent, pat) = match raw.rsplit_once('/') {
                Some((d, pat)) => (expand_conf(d, dir, &[]).into_iter().next(), pat),
                None => (Some(dir.to_path_buf()), raw),
            };
            let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
            pat.contains(['*', '?'])
                && parent
                    .zip(file.parent())
                    .is_some_and(|(a, b)| same_path(&a, b))
                && glob_match(
                    &pat.chars().collect::<Vec<_>>(),
                    &name.chars().collect::<Vec<_>>(),
                )
        }
    }
}

/// Misma ruta, aunque el fichero aún no exista (se compara la carpeta canónica y el nombre).
fn same_path(a: &Path, b: &Path) -> bool {
    if crate::takeover::same_file(a, b) {
        return true;
    }
    match (a.parent(), b.parent()) {
        (Some(pa), Some(pb)) => {
            a.file_name() == b.file_name() && crate::takeover::same_file(pa, pb)
        }
        _ => false,
    }
}

fn source_path(line: &str) -> Option<&str> {
    let v = line
        .strip_prefix("source")?
        .trim_start()
        .strip_prefix('=')?;
    // Comentario al final de la línea (`source = x.conf # nota`).
    let end = v
        .char_indices()
        .find(|&(i, c)| c == '#' && v[..i].ends_with([' ', '\t']))
        .map_or(v.len(), |(i, _)| i);
    Some(v[..end].trim())
}

/// Ficheros que carga una línea (un nivel de profundidad).
fn sourced_file(flavor: Flavor, line: &str, dir: &Path) -> Option<PathBuf> {
    match flavor {
        Flavor::Classic => {
            let p = source_path(line)?;
            let p = match p.strip_prefix("~/") {
                Some(rest) => PathBuf::from(std::env::var_os("HOME")?).join(rest),
                None => dir.join(p),
            };
            Some(p)
        }
        Flavor::Lua => {
            let rest = line.split("require").nth(1)?;
            let name = rest.split(['"', '\'']).nth(1)?;
            let rel = name.replace('.', "/");
            [format!("{rel}.lua"), format!("{rel}/init.lua")]
                .into_iter()
                .map(|f| dir.join(f))
                .find(|p| p.exists())
        }
    }
}

fn is_included(flavor: Flavor, dir: &Path, main_src: &str, file: &Path) -> bool {
    let comment = if flavor == Flavor::Lua { "--" } else { "#" };
    let lines = code_lines(main_src, comment);
    // Rutas con `$variables`, relativas a otro fichero, etc.: lo resuelve el recorrido
    // de `takeover`.
    if lines.iter().any(|l| line_includes(flavor, l, file, dir))
        || crate::takeover::has_own_include(dir)
    {
        return true;
    }
    lines
        .iter()
        .filter_map(|l| sourced_file(flavor, l, dir))
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .any(|src| {
            code_lines(&src, comment)
                .iter()
                .any(|l| line_includes(flavor, l, file, dir))
        })
}

/// ¿Se puede escribir en el fichero? No si no existe, vive en /nix/store, es de
/// solo lectura o su sistema de archivos lo es.
///
/// NUNCA abre el fichero: abrirlo en escritura (aunque no se escriba nada) y
/// cerrarlo emite `IN_CLOSE_WRITE`, y Hyprland, que vigila su configuración,
/// la recarga (y eso reenciende la pantalla del portátil con la tapa cerrada).
/// `access(2)` cubre permisos, root y `EROFS` sin tocar el fichero.
pub fn can_write(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(real) = std::fs::canonicalize(path) else {
        return false;
    };
    if real.starts_with("/nix/store") {
        return false;
    }
    let Ok(c_path) = std::ffi::CString::new(real.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: `c_path` es una cadena C válida terminada en NUL durante la llamada.
    unsafe { libc::access(c_path.as_ptr(), libc::W_OK) == 0 }
}

pub fn include_status_in(dir: &Path) -> IncludeStatus {
    let flavor = detect_flavor(dir);
    let file = monitors_file(dir);
    let (main, line) = match flavor {
        Flavor::Lua => (
            dir.join("hyprland.lua"),
            "require(\"monitors\")".to_string(),
        ),
        Flavor::Classic => (
            dir.join("hyprland.conf"),
            format!("source = {}", tilde(&file)),
        ),
    };
    let included =
        std::fs::read_to_string(&main).is_ok_and(|src| is_included(flavor, dir, &src, &file));
    IncludeStatus {
        flavor,
        writable: can_write(&main),
        file,
        main,
        included,
        line,
    }
}

/// Añade el include a la config principal (con copia `.bak`). Crea el fichero de
/// monitores vacío si no existe, para que cargarlo no falle.
pub fn add_include() -> Result<(), String> {
    add_include_in(&config_dir())
}

pub fn add_include_in(dir: &Path) -> Result<(), String> {
    let st = include_status_in(dir);
    if st.included {
        return Ok(());
    }
    if !st.main.exists() {
        return Err(format!("No se encuentra {}", st.main.display()));
    }
    if crate::takeover::reenable_include_in(dir)? {
        return Ok(());
    }
    if !st.writable {
        return Err(format!(
            "{} es de solo lectura (NixOS / Home Manager u otro gestor de configuración). \
             Añade esta línea a tu configuración de Hyprland y reconstruye: {}",
            st.main.display(),
            st.line
        ));
    }
    let existing = std::fs::read_to_string(&st.main)
        .map_err(|e| format!("No se pudo leer {}: {e}", st.main.display()))?;
    backup_existing(&st.main, &existing)?;
    if !st.file.exists() {
        let header = if st.flavor == Flavor::Lua {
            HEADER_LUA
        } else {
            HEADER_CONF
        };
        std::fs::write(&st.file, header)
            .map_err(|e| format!("No se pudo crear {}: {e}", st.file.display()))?;
    }
    let comment = if st.flavor == Flavor::Lua { "--" } else { "#" };
    let sep = if existing.ends_with('\n') || existing.is_empty() {
        ""
    } else {
        "\n"
    };
    // Solo se añade al final (abriendo la ruta real): un enlace simbólico de dotfiles se
    // conserva y el contenido existente no se reescribe.
    use std::io::Write;
    let text = format!(
        "{sep}\n{comment} Display00: monitores guardados desde la app\n{}\n",
        st.line
    );
    std::fs::OpenOptions::new()
        .append(true)
        .open(&st.main)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .map_err(|e| format!("No se pudo escribir {}: {e}", st.main.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La clave que busca el preludio es la que escribe el modo tapa (`clamshell::State`).
    #[test]
    fn el_preludio_lee_la_clave_del_estado_del_modo_tapa() {
        let pattern = format!("'\"{}\"%s*:%s*true'", crate::clamshell::LID_OFF_KEY);
        assert!(lid_prelude(&[]).contains(&pattern), "{pattern}");
    }

    #[test]
    fn vrr_hereda_el_global_si_coincide() {
        // Sin regla previa: igual que el global → se hereda; distinto → explícito.
        assert_eq!(rule_vrr(false, None, Some(0)), -1);
        assert_eq!(rule_vrr(true, None, Some(1)), -1);
        assert_eq!(rule_vrr(true, None, Some(0)), 1);
        assert_eq!(rule_vrr(false, None, Some(2)), -1);
        assert_eq!(rule_vrr(true, None, Some(3)), -1);
        // Sin saber el global: explícito, como antes.
        assert_eq!(rule_vrr(true, None, None), 1);
        // Modos 2/3 (solo pantalla completa) de una regla previa se conservan.
        assert_eq!(rule_vrr(true, Some(2), Some(0)), 2);
        assert_eq!(rule_vrr(false, Some(3), None), 3);
        let m = mon("DP-1", "Dell", 0);
        assert!(!classic_keyword_vrr(&m, -1).contains("vrr"));
        assert!(classic_keyword_vrr(&m, 1).ends_with(",vrr,1"));
        assert!(lua_rule_vrr(&m, -1, false).contains("vrr = -1"));
        // Se relee lo escrito: -1 en Lua, ausencia en clásico.
        let lua = render_file_vrr(std::slice::from_ref(&m), "", true, Some(0));
        assert!(lua.contains("vrr = -1"), "{lua}");
        let classic = render_file_vrr(std::slice::from_ref(&m), "", false, Some(0));
        assert!(!classic.contains("vrr"), "{classic}");
        let kept = render_file_vrr(
            &[m],
            "monitor=desc:Dell,1920x1080@60,0x0,1,vrr,2\n",
            false,
            Some(0),
        );
        assert!(kept.contains("vrr,2"), "{kept}");
    }

    fn mon(name: &str, desc: &str, x: i32) -> Monitor {
        serde_json::from_value(serde_json::json!({
            "id": 0, "name": name, "description": desc, "width": 1920, "height": 1080,
            "refreshRate": 60.0, "x": x, "y": 0, "scale": 1.0
        }))
        .unwrap()
    }

    const NWG: &str = r#"-- Generated by nwg-displays

hl.monitor({
    output = "desc:Lenovo Group Limited 0x9051",
    mode = "1920x1080@60.0",
    position = "2560x0",
    scale = 1.0,
    vrr = 0
})
hl.monitor({
    output = "desc:CDY XGM27PRO2KV3 0000000000001",
    mode = "2560x1440@59.95",
    position = "0x0",
    scale = 1.0,
    vrr = 0
})
"#;

    #[test]
    fn conserva_monitores_desconectados() {
        let out = render_file(
            &[mon("eDP-1", "Lenovo Group Limited 0x9051", 100)],
            NWG,
            true,
        );
        assert!(out.contains("position = \"100x0\""), "{out}");
        assert!(
            !out.contains("2560x0"),
            "la regla antigua del portátil debe reemplazarse: {out}"
        );
        assert!(out.contains("desc:CDY XGM27PRO2KV3"), "{out}");
        assert_eq!(out.matches("hl.monitor(").count(), 2, "{out}");
    }

    #[test]
    fn dos_monitores_iguales_descartan_la_regla_desc_antigua() {
        let mut a = mon("DP-1", "AOC 24G2 X", 0);
        let mut b = mon("DP-2", "AOC 24G2 X", 1920);
        (a.dup_desc, b.dup_desc) = (true, true);
        let old = render_file(&[mon("DP-1", "AOC 24G2 X", 500)], "", true);
        assert!(old.contains("desc:AOC 24G2 X"), "{old}");
        let out = render_file(&[a, b], &old, true);
        assert!(!out.contains("desc:AOC 24G2 X"), "{out}");
        assert!(!out.contains("500x0"), "{out}");
        assert_eq!(out.matches("hl.monitor(").count(), 2, "{out}");
    }

    #[test]
    fn almohadilla_en_la_descripcion_usa_el_conector() {
        let m = mon("HDMI-A-1", "Foo #2", 0);
        assert_eq!(m.output_id(), "HDMI-A-1");
        assert!(conf_rule(&m).starts_with("monitor=HDMI-A-1,"));
    }

    #[test]
    fn el_resultado_se_puede_volver_a_leer() {
        let out = render_file(&[mon("eDP-1", "Lenovo Group Limited 0x9051", 0)], NWG, true);
        let again = render_file(
            &[mon("eDP-1", "Lenovo Group Limited 0x9051", 0)],
            &out,
            true,
        );
        assert_eq!(again.matches("hl.monitor(").count(), 2, "{again}");
    }

    #[test]
    fn regla_de_espejo() {
        let mut m = mon("HDMI-A-1", "AOC", 0);
        m.mirror = Some("eDP-1".into());
        assert!(lua_rule(&m).contains("mirror = \"eDP-1\""));
        assert!(conf_rule(&m).trim_end().ends_with(",mirror,eDP-1"));
    }

    #[test]
    fn importa_reglas_de_nwg_displays() {
        let rules = parse_lua_rules(NWG);
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[1].0, "desc:CDY XGM27PRO2KV3 0000000000001");
        assert_eq!(
            (rules[1].1.width, rules[1].1.height, rules[1].1.refresh),
            (2560, 1440, 59.95)
        );
    }

    #[test]
    fn conf_conserva_desconectados() {
        let src = "monitor=desc:A,1920x1080@60,0x0,1\nmonitor=desc:B,1920x1080@60,1920x0,1\n";
        let out = render_file(&[mon("DP-1", "A", 0)], src, false);
        assert!(out.contains("monitor=desc:B"), "{out}");
        assert_eq!(out.matches("monitor=desc:A").count(), 1, "{out}");
    }

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("d00-cfg-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn keyword_clasico() {
        let mut m = mon("DP-1", "AOC", 0);
        m.mirror = Some("eDP-1".into());
        let k = classic_keyword(&m);
        assert!(k.starts_with("desc:AOC,"), "{k}");
        assert!(!k.ends_with('\n') && !k.starts_with("monitor="), "{k}");
        assert_eq!(conf_rule(&m), format!("monitor={k}\n"));
        m.disabled = true;
        assert_eq!(classic_keyword(&m), "desc:AOC,disable");
    }

    #[test]
    fn include_lua() {
        let d = tmpdir("lua");
        let main = d.join("hyprland.lua");
        std::fs::write(
            &main,
            "-- require(\"monitors\")\nrequire(\"config.monitors\")\n",
        )
        .unwrap();
        let st = include_status_in(&d);
        assert_eq!(st.flavor, Flavor::Lua);
        assert!(!st.included && st.writable, "{st:?}");
        add_include_in(&d).unwrap();
        assert!(include_status_in(&d).included);
        assert!(d.join("monitors.lua").exists());
        assert!(backup_path(&d.join("hyprland.lua"), ".bak").exists());
        assert!(!d.join("hyprland.lua.bak").exists());
        assert!(backup_path(&d.join("hyprland.lua"), ".display00-orig").exists());
        let n = std::fs::read_to_string(&main).unwrap().len();
        add_include_in(&d).unwrap(); // idempotente
        assert_eq!(std::fs::read_to_string(&main).unwrap().len(), n);
    }

    #[test]
    fn include_lua_en_un_nivel() {
        let d = tmpdir("lua1");
        std::fs::create_dir_all(d.join("config")).unwrap();
        std::fs::write(d.join("hyprland.lua"), "require(\"config.all\")\n").unwrap();
        std::fs::write(d.join("config/all.lua"), "require(\"monitors\")\n").unwrap();
        assert!(include_status_in(&d).included);
    }

    #[test]
    fn include_clasico() {
        let d = tmpdir("conf");
        let main = d.join("hyprland.conf");
        std::fs::write(
            &main,
            "# source = ~/.config/hypr/monitors.conf\nmonitor=,preferred,auto,1",
        )
        .unwrap();
        let st = include_status_in(&d);
        assert_eq!(st.flavor, Flavor::Classic);
        assert!(!st.included);
        assert!(st.line.starts_with("source = ") && st.line.ends_with("monitors.conf"));
        add_include_in(&d).unwrap();
        assert!(include_status_in(&d).included);
        let txt = std::fs::read_to_string(&main).unwrap();
        assert!(txt.contains("preferred,auto,1\n"), "{txt}");
    }

    #[test]
    fn include_compara_la_ruta_resuelta_no_el_nombre() {
        let d = tmpdir("incl-ruta");
        let dd = d.display();
        let conf = |src: String| {
            std::fs::write(d.join("hyprland.conf"), src).unwrap();
            include_status_in(&d).included
        };
        // Otro `monitors.conf` (subcarpeta) o comodín de otra carpeta: no es el nuestro.
        assert!(!conf(format!("source = {dd}/configs/monitors.conf\n")));
        assert!(!conf(format!("source = {dd}/conf.d/*.conf\n")));
        assert!(!conf("source = old-monitors.conf\n".into()));
        // El nuestro: ruta absoluta, relativa o comodín de la misma carpeta (aunque aún
        // no exista el fichero).
        assert!(conf(format!("source = {dd}/monitors.conf\n")));
        assert!(conf("source = ./monitors.conf\n".into()));
        assert!(conf(format!("source = {dd}/*.conf\n")));

        let d = tmpdir("incl-ruta-lua");
        let dd = d.display();
        let lua = |src: String| {
            std::fs::write(d.join("hyprland.lua"), src).unwrap();
            include_status_in(&d).included
        };
        assert!(!lua(format!("dofile(\"{dd}/otra/monitors.lua\")\n")));
        assert!(!lua("require(\"configs.monitors\")\n".into()));
        assert!(lua(format!("dofile(\"{dd}/monitors.lua\")\n")));
        assert!(lua("require(\"monitors\")\n".into()));
    }

    #[test]
    fn include_respeta_enlace_simbolico() {
        let d = tmpdir("link");
        let real = d.join("dotfiles-hyprland.conf");
        std::fs::write(&real, "monitor=,preferred,auto,1\n").unwrap();
        std::os::unix::fs::symlink(&real, d.join("hyprland.conf")).unwrap();
        add_include_in(&d).unwrap();
        assert!(d.join("hyprland.conf").is_symlink());
        assert!(
            std::fs::read_to_string(&real)
                .unwrap()
                .contains("source = ")
        );
    }

    #[test]
    fn include_solo_lectura() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmpdir("ro");
        let main = d.join("hyprland.conf");
        std::fs::write(&main, "").unwrap();
        std::fs::set_permissions(&main, std::fs::Permissions::from_mode(0o444)).unwrap();
        let st = include_status_in(&d);
        assert!(!st.writable);
        let err = add_include_in(&d).unwrap_err();
        assert!(
            err.contains("solo lectura") && err.contains(&st.line),
            "{err}"
        );
    }

    #[test]
    fn conserva_vrr_2_y_3_de_la_regla_previa() {
        let mut m = mon("DP-1", "AOC", 0);
        m.vrr = false;
        let lua = "hl.monitor({\n    output = \"desc:AOC\",\n    vrr = 2\n})\n";
        assert!(render_file(&[m.clone()], lua, true).contains("vrr = 2\n"));
        let conf = "monitor=desc:AOC,1920x1080@60,0x0,1,transform,0,vrr,3\n";
        assert!(render_file(&[m.clone()], conf, false).contains("vrr,3"));
        // vrr 1 previo: manda el estado actual.
        m.vrr = false;
        assert!(render_file(&[m], &lua.replace("= 2", "= 1"), true).contains("vrr = 0\n"));
    }

    #[test]
    fn la_interna_lleva_guarda_de_tapa_y_es_idempotente() {
        let ms = [mon("eDP-1", "Panel", 0), mon("DP-1", "AOC", 1920)];
        let out = render_file(&ms, "", true);
        assert!(out.contains("display00_lid_off = select("), "{out}");
        assert!(out.contains("ipairs({ \"DP-1\" })"), "{out}");
        assert_eq!(
            out.matches("disabled = display00_lid_off,").count(),
            1,
            "{out}"
        );
        assert_eq!(render_file(&ms, &out, true), out);
        // La guarda no impide releer las reglas como activas.
        assert_eq!(parse_lua_rules(&out).len(), 2);
        // Sin pantalla interna no hay preludio; en clásico tampoco.
        assert!(!render_file(&ms[1..], "", true).contains("display00_lid_off"));
        assert!(!render_file(&ms, "", false).contains("display00_lid_off"));
    }

    #[test]
    fn nunca_se_escribe_una_disposicion_sin_salidas_activas() {
        let mut a = mon("eDP-1", "Panel", 0);
        a.disabled = true;
        let out = render_file(&[a], "", true);
        assert!(!out.contains("disabled = true"), "{out}");
        assert!(out.contains("mode = \"preferred\""), "{out}");
    }

    #[test]
    fn write_atomic_no_toca_si_no_cambia() {
        let d = tmpdir("same");
        let f = d.join("monitors.lua");
        write_atomic(&f, "a\n").unwrap();
        let ino = std::fs::metadata(&f).unwrap();
        use std::os::unix::fs::MetadataExt;
        write_atomic(&f, "a\n").unwrap();
        assert_eq!(std::fs::metadata(&f).unwrap().ino(), ino.ino());
        write_atomic(&f, "b\n").unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "b\n");
    }

    #[test]
    fn bloque_de_arranque_sin_cierre_no_borra_el_resto() {
        let content = "a\n\n# >>> display00d: arranque con Hyprland (sistema sin systemd)\nexec-once = x\nmonitor=DP-1,preferred,auto,1\n";
        assert_eq!(strip_autostart(content), content);
        let closed = "a\n\n# >>> display00d: arranque con Hyprland (sistema sin systemd)\nexec-once = x\n# <<< display00d\nb\n";
        assert_eq!(strip_autostart(closed), "a\nb\n");
    }

    #[test]
    fn bloque_de_arranque_sin_systemd() {
        let bin = Path::new("/home/a b/it's #1/display00d");
        let conf = autostart_block(bin, false);
        assert!(
            conf.contains("exec-once = '/home/a b/it'\\''s ##1/display00d'\n"),
            "{conf}"
        );
        let lua = autostart_block(bin, true);
        assert!(
            lua.contains("hl.on(\"hyprland.start\", function()\n"),
            "{lua}"
        );
        assert!(
            lua.contains(r#"hl.exec_cmd("'/home/a b/it'\\''s #1/display00d'")"#),
            "{lua}"
        );
        // Se quita entero (con su línea en blanco) y el resto queda igual.
        for (block, rules) in [
            (conf, "# Generado\n\nmonitor=DP-1,preferred,0x0,1\n"),
            (lua, "-- Generado\n\nhl.monitor({ output = \"DP-1\" })\n"),
        ] {
            let with = format!("{rules}{block}");
            assert_eq!(strip_autostart(&with), rules);
            assert_eq!(strip_autostart(rules), rules);
        }
    }
}
