//! Toma de control de la configuración de monitores de Hyprland: detecta las reglas
//! previas del usuario, las desactiva comentándolas con una marca (nunca se borran, y
//! siempre con copia de seguridad) y permite restaurarlas.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::config::can_write;
use crate::ipc::config_dir;

pub const MARKER_CONF: &str = "# [Display00] desactivado: ";
pub const MARKER_LUA: &str = "-- [Display00] desactivado: ";
const INCLUDE_CONF: &str = "# [Display00] include desactivado: ";
const INCLUDE_LUA: &str = "-- [Display00] include desactivado: ";
const MAX_DEPTH: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictKind {
    MonitorRule,
    MonitorV2Block,
    LuaMonitor,
    SourceMonitors,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    pub file: PathBuf,
    /// Primera línea (base 1).
    pub start_line: usize,
    /// Última línea (inclusive).
    pub end_line: usize,
    /// Líneas originales unidas con `\n`.
    pub text: String,
    pub kind: ConflictKind,
}

fn is_lua(p: &Path) -> bool {
    p.extension().is_some_and(|e| e == "lua")
}

fn marker(p: &Path) -> &'static str {
    if is_lua(p) { MARKER_LUA } else { MARKER_CONF }
}

fn include_marker(p: &Path) -> &'static str {
    if is_lua(p) { INCLUDE_LUA } else { INCLUDE_CONF }
}

pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    a == b
        || matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

pub(crate) fn glob_match(p: &[char], s: &[char]) -> bool {
    match p.split_first() {
        None => s.is_empty(),
        Some(('*', rest)) => (0..=s.len()).any(|i| glob_match(rest, &s[i..])),
        Some((c, rest)) => s
            .split_first()
            .is_some_and(|(sc, srest)| (*c == '?' || c == sc) && glob_match(rest, srest)),
    }
}

/// Expande una ruta de `source =` (`~`, `$HOME`, relativa a la carpeta, globs simples).
pub(crate) fn expand_conf(raw: &str, dir: &Path, vars: &[(String, String)]) -> Vec<PathBuf> {
    let raw = raw.split(" #").next().unwrap_or(raw).trim();
    let home = std::env::var("HOME").unwrap_or_default();
    // Variables de la propia config (`$configs = ~/.config/hypr`), las de nombre más
    // largo primero para que `$a` no pise a `$ab`.
    let mut vars: Vec<&(String, String)> = vars.iter().collect();
    vars.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
    let mut s = raw.to_string();
    for (n, v) in vars {
        s = s.replace(&format!("${n}"), v);
    }
    let s = s.replace("${HOME}", &home).replace("$HOME", &home);
    let s = s.replacen('~', &home, usize::from(s.starts_with('~')));
    let p = if Path::new(&s).is_absolute() {
        PathBuf::from(s)
    } else {
        dir.join(s)
    };
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if !name.contains(['*', '?']) {
        return vec![p];
    }
    let pat: Vec<char> = name.chars().collect();
    let mut found: Vec<PathBuf> = std::fs::read_dir(p.parent().unwrap_or(dir))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let n: Vec<char> = e.file_name().to_string_lossy().chars().collect();
            glob_match(&pat, &n)
        })
        .map(|e| e.path())
        .collect();
    found.sort();
    found
}

/// Primer texto entrecomillado de una llamada `require`/`dofile`/`loadfile`.
pub(crate) fn lua_include_arg(t: &str) -> Option<String> {
    let pos = ["require", "dofile", "loadfile"]
        .iter()
        .filter_map(|k| t.find(k).map(|i| (i, *k)))
        .min()?;
    if t[..pos.0].contains("--") {
        return None;
    }
    let rest = &t[pos.0 + pos.1.len()..];
    let q = rest.find(['"', '\''])?;
    let quote = rest[q..].chars().next()?;
    let body = &rest[q + 1..];
    // Solo `require("x")` / `require "x"`: antes de la comilla no debe haber otra cosa.
    if !rest[..q].chars().all(|c| c == '(' || c.is_whitespace()) {
        return None;
    }
    Some(body[..body.find(quote)?].to_string())
}

/// Ruta a la que apunta un include Lua: `require("a.b")` → `dir/a/b.lua`; las rutas de
/// `dofile` se usan tal cual.
pub(crate) fn lua_target(arg: &str, dir: &Path, is_require: bool) -> PathBuf {
    if !is_require {
        let home = std::env::var("HOME").unwrap_or_default();
        let s = arg.replacen('~', &home, usize::from(arg.starts_with('~')));
        return dir.join(s);
    }
    let rel = arg.replace('.', "/");
    let plain = dir.join(format!("{rel}.lua"));
    let init = dir.join(&rel).join("init.lua");
    if !plain.exists() && init.exists() {
        init
    } else {
        plain
    }
}

/// Llamada `hl.monitor(...)` / `hl.monitor{...}` en una línea: (columna, apertura, cierre).
pub(crate) fn lua_monitor_call(line: &str) -> Option<(usize, char, char)> {
    let mut from = 0;
    while let Some(i) = line[from..].find("hl.monitor") {
        let col = from + i;
        match line[col + "hl.monitor".len()..].trim_start().chars().next() {
            Some('(') => return Some((col, '(', ')')),
            Some('{') => return Some((col, '{', '}')),
            _ => from = col + 1,
        }
    }
    None
}

/// Línea (índice) donde se cierran los delimitadores abiertos desde `col` en `start`.
pub(crate) fn block_end(
    lines: &[&str],
    start: usize,
    col: usize,
    open: char,
    close: char,
    cmt: &str,
) -> usize {
    let (mut depth, mut opened) = (0i32, false);
    for (i, line) in lines.iter().enumerate().skip(start) {
        let from = if i == start { col } else { 0 };
        let mut quote: Option<char> = None;
        let rest = &line[from..];
        let mut chars = rest.char_indices();
        while let Some((j, c)) = chars.next() {
            match quote {
                Some(_) if c == '\\' => {
                    chars.next();
                }
                Some(q) if c == q => quote = None,
                Some(_) => {}
                None if rest[j..].starts_with(cmt) => break,
                // En `.conf` las comillas no tienen significado (`Bob's TV` no abre cadena).
                None if cmt == "--" && (c == '"' || c == '\'') => quote = Some(c),
                None if c == open => {
                    depth += 1;
                    opened = true;
                }
                None if c == close => {
                    depth -= 1;
                    if opened && depth <= 0 {
                        return i;
                    }
                }
                None => {}
            }
        }
    }
    start
}

/// Si la línea abre un comentario largo de Lua, la secuencia que lo cierra (`]]`, `]=]`...).
fn long_comment_close(t: &str) -> Option<String> {
    let rest = t.strip_prefix("--[")?;
    let eq = rest.chars().take_while(|c| *c == '=').count();
    rest[eq..]
        .starts_with('[')
        .then(|| format!("]{}]", "=".repeat(eq)))
}

struct Walk {
    dir: PathBuf,
    ours: PathBuf,
    seen: HashSet<PathBuf>,
    files: Vec<PathBuf>,
    conflicts: Vec<Conflict>,
    /// Líneas (fichero, índice) que cargan el fichero de Display00.
    own_includes: Vec<(PathBuf, usize)>,
    /// Variables `$nombre = valor` de la config clásica.
    vars: Vec<(String, String)>,
}

impl Walk {
    fn run(dir: &Path) -> Self {
        let mut w = Walk {
            dir: dir.to_path_buf(),
            ours: crate::config::monitors_file(dir),
            seen: HashSet::new(),
            files: vec![],
            conflicts: vec![],
            own_includes: vec![],
            vars: vec![],
        };
        let lua = dir.join("hyprland.lua");
        let main = if lua.exists() {
            lua
        } else {
            dir.join("hyprland.conf")
        };
        w.file(&main, 0);
        w
    }

    fn file(&mut self, path: &Path, depth: usize) {
        let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if depth > MAX_DEPTH || same_file(path, &self.ours) || !self.seen.insert(canon) {
            return;
        }
        let Ok(src) = std::fs::read_to_string(path) else {
            return;
        };
        self.files.push(path.to_path_buf());
        let lua = is_lua(path);
        let (cmt, close) = if lua { ("--", ')') } else { ("#", '}') };
        let lines: Vec<&str> = src.split('\n').collect();
        let mut i = 0;
        while i < lines.len() {
            let line = lines[i];
            let t = line.trim();
            let mut end = i;
            let mut kind = None;
            // Comentario largo de Lua (`--[[ ... ]]`, `--[==[ ... ]==]`): su contenido no es código.
            if lua && let Some(close) = long_comment_close(t) {
                match (i..lines.len())
                    .find(|&j| lines[j][if j == i { 4 } else { 0 }..].contains(&close))
                {
                    Some(j) => i = j + 1,
                    None => i = lines.len(),
                }
                continue;
            }
            if t.is_empty() || t.starts_with(cmt) {
                i += 1;
                continue;
            }
            if lua {
                if let Some((col, open, close)) =
                    lua_monitor_call(line).filter(|(c, ..)| !line[..*c].contains(cmt))
                {
                    end = block_end(&lines, i, col, open, close, cmt);
                    kind = Some(ConflictKind::LuaMonitor);
                } else if let Some(arg) = lua_include_arg(t) {
                    let req = t.contains("require");
                    let target = lua_target(&arg, &self.dir, req);
                    if let Some(k) = self.include(path, i, &[target], depth) {
                        kind = Some(k);
                    }
                }
            } else if let Some((n, v)) = t.strip_prefix('$').and_then(|d| d.split_once('=')) {
                let v = v.split(" #").next().unwrap_or(v).trim();
                self.vars.push((n.trim().to_string(), v.to_string()));
            } else if let Some(v) = t
                .strip_prefix("monitor")
                .map(str::trim_start)
                .filter(|v| v.starts_with('='))
            {
                let _ = v;
                kind = Some(ConflictKind::MonitorRule);
            } else if t
                .strip_prefix("monitorv2")
                .is_some_and(|v| v.trim_start().is_empty() || v.trim_start().starts_with('{'))
            {
                let col = line.find("monitorv2").unwrap_or(0);
                end = block_end(&lines, i, col, '{', close, cmt);
                kind = Some(ConflictKind::MonitorV2Block);
            } else if let Some(p) = t
                .strip_prefix("source")
                .map(str::trim_start)
                .and_then(|v| v.strip_prefix('='))
            {
                let here = path.parent().unwrap_or(&self.dir);
                let mut targets = expand_conf(p, here, &self.vars);
                if targets.len() == 1 && !targets[0].exists() {
                    targets = expand_conf(p, &self.dir, &self.vars);
                }
                kind = self.include(path, i, &targets, depth);
            }
            if let Some(kind) = kind {
                self.conflicts.push(Conflict {
                    file: path.to_path_buf(),
                    start_line: i + 1,
                    end_line: end + 1,
                    text: lines[i..=end].join("\n"),
                    kind,
                });
            }
            i = end + 1;
        }
    }

    /// Trata una línea de include: `Some(SourceMonitors)` si es un conflicto; si no,
    /// entra en los ficheros incluidos.
    fn include(
        &mut self,
        from: &Path,
        line: usize,
        targets: &[PathBuf],
        depth: usize,
    ) -> Option<ConflictKind> {
        let mut conflict = false;
        let mut descend = Vec::new();
        // Un comodín (`conf.d/*.conf`) carga también binds, reglas...: desactivar la línea
        // entera los perdería. Se entra en cada fichero y solo se comentan sus `monitor=`.
        let wildcard = targets.len() > 1;
        for t in targets {
            if same_file(t, &self.ours) {
                if targets.len() == 1 {
                    self.own_includes.push((from.to_path_buf(), line));
                }
                continue;
            }
            let name = t.file_stem().and_then(|n| n.to_str()).unwrap_or("");
            if !wildcard && name.to_lowercase().contains("monitor") {
                conflict = true;
            } else {
                descend.push(t.clone());
            }
        }
        if conflict {
            return Some(ConflictKind::SourceMonitors);
        }
        descend.iter().for_each(|t| self.file(t, depth + 1));
        None
    }
}

pub fn scan_in(config_dir: &Path) -> Result<Vec<Conflict>, String> {
    Ok(Walk::run(config_dir).conflicts)
}

fn real_path(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

fn timestamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (days, rem) = ((secs / 86400) as i64, secs % 86400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}{m:02}{d:02}{:02}{:02}{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Cambios pendientes de un fichero: contenido nuevo y líneas afectadas.
struct Edit {
    path: PathBuf,
    content: String,
    manual: Vec<String>,
}

/// Comprueba que todos los ficheros se pueden escribir (sin tocar nada).
fn check_writable(edits: &[Edit]) -> Result<(), String> {
    let blocked: Vec<&Edit> = edits.iter().filter(|e| !can_write(&e.path)).collect();
    if blocked.is_empty() {
        return Ok(());
    }
    let list: Vec<String> = blocked
        .iter()
        .map(|e| format!("{}:\n{}", e.path.display(), e.manual.join("\n")))
        .collect();
    Err(format!(
        "No se puede escribir en estos ficheros (solo lectura o gestionados por NixOS / \
         Home Manager). Comenta o elimina a mano estas líneas y vuelve a intentarlo:\n{}",
        list.join("\n")
    ))
}

/// Escribe todos los cambios o ninguno: antes de tocar nada comprueba que todos los
/// ficheros se pueden escribir y, si una escritura falla, devuelve los ya escritos a su
/// estado original. Si `backup`, guarda una copia previa de cada uno.
fn commit(edits: Vec<Edit>, backup: bool) -> Result<Vec<PathBuf>, String> {
    check_writable(&edits)?;
    let ts = timestamp();
    let mut backups = Vec::new();
    let mut done: Vec<(PathBuf, String)> = Vec::new();
    let result = (|| {
        for e in &edits {
            let real = real_path(&e.path);
            let original = std::fs::read_to_string(&real)
                .map_err(|err| format!("No se pudo leer {}: {err}", e.path.display()))?;
            if backup {
                let b = crate::config::write_backup(
                    &e.path,
                    &format!(".display00-bak-{ts}"),
                    &original,
                    true,
                )
                .map_err(|err| {
                    format!("No se pudo crear la copia de {}: {err}", e.path.display())
                })?;
                backups.push(b);
            }
            crate::config::write_atomic(&real, &e.content)
                .map_err(|err| format!("No se pudo escribir {}: {err}", e.path.display()))?;
            done.push((real, original));
        }
        Ok(())
    })();
    if let Err(err) = result {
        let failed: Vec<String> = done
            .into_iter()
            .filter_map(|(real, original)| {
                crate::config::write_atomic(&real, &original)
                    .err()
                    .map(|e| format!("{}: {e}", real.display()))
            })
            .collect();
        return Err(rollback_error(err, &failed, &backups));
    }
    Ok(backups)
}

/// Error de [`commit`] cuando una escritura falla: si algún fichero ya escrito no se pudo
/// devolver a su estado original (`failed`), lo dice, con las copias previas.
fn rollback_error(err: String, failed: &[String], backups: &[PathBuf]) -> String {
    if failed.is_empty() {
        return err;
    }
    let mut msg = format!(
        "{err}. Además, no se pudieron devolver a su estado original: {}",
        failed.join("; ")
    );
    if !backups.is_empty() {
        let list: Vec<String> = backups.iter().map(|b| b.display().to_string()).collect();
        msg.push_str(&format!(". Copias previas: {}", list.join(", ")));
    }
    msg
}

/// ¿El conflicto ocupa líneas completas? Un `hl.monitor(` que empieza a mitad de línea
/// (`if x then hl.monitor(..) end`) no se puede comentar sin romper la sintaxis de Lua.
fn standalone(c: &Conflict) -> bool {
    if c.kind != ConflictKind::LuaMonitor {
        return true;
    }
    let first = c.text.lines().next().unwrap_or("");
    let last = c.text.lines().last().unwrap_or("");
    let last = last.split("--").next().unwrap_or(last).trim();
    first.trim_start().starts_with("hl.monitor")
        && (last.trim_end_matches(';').ends_with(')') || last.trim_end_matches(';').ends_with('}'))
}

/// Calcula los cambios de `disable_in` sin escribir nada.
fn plan_disable(conflicts: &[Conflict]) -> Result<Vec<Edit>, String> {
    let manual: Vec<String> = conflicts
        .iter()
        .filter(|c| !standalone(c))
        .map(|c| {
            format!(
                "  {}:{}: {}",
                c.file.display(),
                c.start_line,
                c.text.replace('\n', " ")
            )
        })
        .collect();
    if !manual.is_empty() {
        return Err(format!(
            "Estas reglas no están en líneas propias y no se pueden desactivar sin riesgo de \
             romper la configuración. Coméntalas a mano y vuelve a intentarlo:\n{}",
            manual.join("\n")
        ));
    }
    let mut seen = HashSet::new();
    let mut edits = Vec::new();
    for f in conflicts
        .iter()
        .map(|c| c.file.as_path())
        .filter(|f| seen.insert(*f))
    {
        let src = std::fs::read_to_string(f)
            .map_err(|e| format!("No se pudo leer {}: {e}", f.display()))?;
        let mut lines: Vec<String> = src.split('\n').map(str::to_owned).collect();
        let mut manual = Vec::new();
        for c in conflicts.iter().filter(|c| c.file == f) {
            let stale = c.start_line == 0
                || c.end_line > lines.len()
                || lines[c.start_line - 1..c.end_line].join("\n") != c.text;
            if stale {
                return Err(format!(
                    "{} ha cambiado desde el análisis; vuelve a analizar los conflictos.",
                    f.display()
                ));
            }
            for (n, l) in lines[c.start_line - 1..c.end_line].iter_mut().enumerate() {
                manual.push(format!("  {}: {l}", c.start_line + n));
                *l = format!("{}{l}", marker(f));
            }
        }
        edits.push(Edit {
            path: f.to_path_buf(),
            content: lines.join("\n"),
            manual,
        });
    }
    Ok(edits)
}

/// Comprueba que `disable_in` podría hacerse (sin escribir nada).
pub fn validate_disable(conflicts: &[Conflict]) -> Result<(), String> {
    check_writable(&plan_disable(conflicts)?)
}

pub fn disable_in(config_dir: &Path, conflicts: &[Conflict]) -> Result<Vec<PathBuf>, String> {
    let _ = config_dir;
    commit(plan_disable(conflicts)?, true)
}

pub fn restore_in(config_dir: &Path) -> Result<usize, String> {
    let walk = Walk::run(config_dir);
    let mut restored = 0;
    let mut edits = Vec::new();
    for f in &walk.files {
        let src = std::fs::read_to_string(f)
            .map_err(|e| format!("No se pudo leer {}: {e}", f.display()))?;
        let (mut n, mut changed) = (0, false);
        let mut manual = Vec::new();
        let lines: Vec<String> = src
            .split('\n')
            .enumerate()
            .map(|(i, l)| {
                if let Some(orig) = l.strip_prefix(marker(f)) {
                    n += 1;
                    changed = true;
                    manual.push(format!("  {}: {l}", i + 1));
                    orig.to_string()
                } else if walk.own_includes.contains(&(f.clone(), i)) {
                    changed = true;
                    manual.push(format!("  {}: {l}", i + 1));
                    format!("{}{l}", include_marker(f))
                } else {
                    l.to_string()
                }
            })
            .collect();
        if changed {
            restored += n;
            edits.push(Edit {
                path: f.clone(),
                content: lines.join("\n"),
                manual,
            });
        }
    }
    commit(edits, false)?;
    Ok(restored)
}

/// Descomenta el include de Display00 desactivado por `restore`. `true` si lo había.
pub(crate) fn reenable_include_in(config_dir: &Path) -> Result<bool, String> {
    let walk = Walk::run(config_dir);
    let mut edits = Vec::new();
    for f in &walk.files {
        let src = std::fs::read_to_string(f).unwrap_or_default();
        if !src.lines().any(|l| l.starts_with(include_marker(f))) {
            continue;
        }
        let lines: Vec<&str> = src
            .split('\n')
            .map(|l| l.strip_prefix(include_marker(f)).unwrap_or(l))
            .collect();
        edits.push(Edit {
            path: f.clone(),
            content: lines.join("\n"),
            manual: vec![format!(
                "  (quita «{}» de la línea del include)",
                include_marker(f)
            )],
        });
    }
    let found = !edits.is_empty();
    commit(edits, false)?;
    Ok(found)
}

/// ¿Alguna línea activa de la config (incluidos los ficheros que carga, con variables y
/// rutas relativas) carga el fichero de monitores de Display00?
pub(crate) fn has_own_include(config_dir: &Path) -> bool {
    !Walk::run(config_dir).own_includes.is_empty()
}

pub fn scan() -> Result<Vec<Conflict>, String> {
    scan_in(&config_dir())
}

pub fn disable(c: &[Conflict]) -> Result<Vec<PathBuf>, String> {
    disable_in(&config_dir(), c)
}

pub fn restore() -> Result<usize, String> {
    restore_in(&config_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regresión: si al deshacer un `commit` fallido algún fichero no se podía restaurar, el
    /// fallo se descartaba: la configuración quedaba a medias sin que el error lo dijera.
    #[test]
    fn un_fallo_al_deshacer_se_cuenta_con_las_copias() {
        let backups = [PathBuf::from("/c/a.conf.display00-bak-1")];
        let msg = rollback_error(
            "No se pudo escribir /c/b.conf: disco lleno".into(),
            &["/c/a.conf: permiso denegado".into()],
            &backups,
        );
        assert!(msg.starts_with("No se pudo escribir /c/b.conf"), "{msg}");
        assert!(msg.contains("/c/a.conf: permiso denegado"), "{msg}");
        assert!(msg.contains("/c/a.conf.display00-bak-1"), "{msg}");
        // Si todo se restauró, el error es el original.
        assert_eq!(rollback_error("x".into(), &[], &backups), "x");
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("d00-take-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn w(d: &Path, f: &str, s: &str) {
        let p = d.join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, s).unwrap();
    }

    fn r(d: &Path, f: &str) -> String {
        std::fs::read_to_string(d.join(f)).unwrap()
    }

    #[test]
    fn clasico_monitor_v2_y_nwg() {
        let d = tmp("conf");
        let main = "monitor=eDP-1,preferred,auto,1\n  monitor = DP-1, 1920x1080, 0x0, 1\n\
# monitor=X,disable\nmonitorv2 {\n  output = DP-2\n  mode = 1920x1080\n}\n\
source = ~/.config/hypr/other.conf\nsource = monitors.conf\nsource = nwg-monitors.conf\n";
        w(&d, "hyprland.conf", main);
        w(&d, "other.conf", "monitor=HDMI-A-1,preferred,auto,1\n");
        w(&d, "nwg-monitors.conf", "monitor=Z,disable\n");
        let c = scan_in(&d).unwrap();
        let kinds: Vec<_> = c
            .iter()
            .map(|c| (c.start_line, c.end_line, &c.kind))
            .collect();
        assert_eq!(
            kinds,
            vec![
                (1, 1, &ConflictKind::MonitorRule),
                (2, 2, &ConflictKind::MonitorRule),
                (4, 7, &ConflictKind::MonitorV2Block),
                (10, 10, &ConflictKind::SourceMonitors),
            ]
        );
        assert_eq!(c[2].text.lines().count(), 4);
    }

    #[test]
    fn desactivar_idempotente_y_restaurar_identico() {
        let d = tmp("round");
        let main = "monitor=eDP-1,preferred,auto,1\n\tmonitorv2{\n\toutput=A\n}\nsource = nwg-monitors.conf\nsource = x.conf\n";
        w(&d, "hyprland.conf", main);
        w(&d, "x.conf", "monitor=B,disable\r\nbind = a, b\n");
        w(&d, "nwg-monitors.conf", "monitor=Z,disable\n");
        let c = scan_in(&d).unwrap();
        assert_eq!(c.len(), 4);
        let backups = disable_in(&d, &c).unwrap();
        assert_eq!(backups.len(), 2);
        assert!(backups.iter().all(|b| b.exists()));
        let txt = r(&d, "hyprland.conf");
        assert!(
            txt.starts_with("# [Display00] desactivado: monitor=eDP-1"),
            "{txt}"
        );
        assert!(
            txt.contains("# [Display00] desactivado: \tmonitorv2{"),
            "{txt}"
        );
        assert!(scan_in(&d).unwrap().is_empty());
        assert_eq!(restore_in(&d).unwrap(), 6);
        assert_eq!(r(&d, "hyprland.conf"), main);
        assert_eq!(r(&d, "x.conf"), "monitor=B,disable\r\nbind = a, b\n");
        assert_eq!(scan_in(&d).unwrap().len(), 4);
    }

    #[test]
    fn lua_multilinea_y_require() {
        let d = tmp("lua");
        let main = "require(\"config.monitors\")\nrequire(\"monitors\")\nrequire(\"config.keys\")\n\
hl.monitor({\n  output = \"eDP-1\", -- (x)\n  mode = \"preferred\",\n})\n";
        w(&d, "hyprland.lua", main);
        w(&d, "monitors.lua", "-- ours\n");
        w(&d, "config/monitors.lua", "hl.monitor({output=\"A\"})\n");
        w(&d, "config/keys.lua", "hl.monitor({\n output=\"K\" })\n");
        let c = scan_in(&d).unwrap();
        let k: Vec<_> = c
            .iter()
            .map(|c| (&c.file, c.start_line, c.end_line, &c.kind))
            .collect();
        assert_eq!(k.len(), 3, "{k:?}");
        assert_eq!(c[0].kind, ConflictKind::SourceMonitors);
        assert_eq!((c[1].start_line, c[1].end_line), (1, 2));
        assert_eq!((c[2].start_line, c[2].end_line), (4, 7));
        disable_in(&d, &c).unwrap();
        assert!(r(&d, "hyprland.lua").contains("-- [Display00] desactivado:   output"));
        assert!(scan_in(&d).unwrap().is_empty());
        restore_in(&d).unwrap();
        assert_eq!(
            r(&d, "hyprland.lua"),
            main.replace(
                "require(\"monitors\")",
                "-- [Display00] include desactivado: require(\"monitors\")"
            )
        );
    }

    #[test]
    fn enlace_simbolico_y_ciclos() {
        let d = tmp("link");
        w(
            &d,
            "dot/real.conf",
            "monitor=A,disable\nsource = hyprland.conf\nsource = b.conf\n",
        );
        w(&d, "b.conf", "source = hyprland.conf\n");
        std::os::unix::fs::symlink(d.join("dot/real.conf"), d.join("hyprland.conf")).unwrap();
        let c = scan_in(&d).unwrap();
        assert_eq!(c.len(), 1);
        disable_in(&d, &c).unwrap();
        assert!(d.join("hyprland.conf").is_symlink());
        assert!(r(&d, "dot/real.conf").starts_with(MARKER_CONF));
    }

    #[test]
    fn cambiado_y_solo_lectura() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmp("ro");
        w(&d, "hyprland.conf", "monitor=A,disable\n");
        let c = scan_in(&d).unwrap();
        w(&d, "hyprland.conf", "monitor=B,disable\n");
        assert!(
            disable_in(&d, &c)
                .unwrap_err()
                .contains("vuelve a analizar")
        );
        let c = scan_in(&d).unwrap();
        let p = d.join("hyprland.conf");
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o444)).unwrap();
        if !can_write(&p) {
            let e = disable_in(&d, &c).unwrap_err();
            assert!(e.contains("1: monitor=B,disable"), "{e}");
            assert_eq!(r(&d, "hyprland.conf"), "monitor=B,disable\n");
        }
    }

    #[test]
    fn include_se_comenta_y_se_reactiva() {
        let d = tmp("inc");
        w(&d, "hyprland.conf", "monitor=A,disable\n");
        crate::config::add_include_in(&d).unwrap();
        assert!(crate::config::include_status_in(&d).included);
        let c = scan_in(&d).unwrap();
        disable_in(&d, &c).unwrap();
        restore_in(&d).unwrap();
        let txt = r(&d, "hyprland.conf");
        assert!(txt.contains("monitor=A,disable"));
        assert!(
            txt.contains("# [Display00] include desactivado: source = "),
            "{txt}"
        );
        assert!(!crate::config::include_status_in(&d).included);
        crate::config::add_include_in(&d).unwrap();
        let txt = r(&d, "hyprland.conf");
        assert!(crate::config::include_status_in(&d).included);
        assert_eq!(txt.matches("source = ").count(), 1, "{txt}");
        assert!(!txt.contains("include desactivado"));
    }

    #[test]
    fn lua_a_mitad_de_linea_no_se_desactiva() {
        let d = tmp("mid");
        let main = "if x then hl.monitor({ output = \"A\" }) end\nhl.monitor({ output = \"B\" })\n";
        w(&d, "hyprland.lua", main);
        let c = scan_in(&d).unwrap();
        assert_eq!(c.len(), 2);
        let e = validate_disable(&c).unwrap_err();
        assert!(e.contains("hyprland.lua:1:"), "{e}");
        assert!(disable_in(&d, &c).is_err());
        assert_eq!(r(&d, "hyprland.lua"), main);
        // Solo la línea completa sí se puede.
        assert!(validate_disable(&c[1..]).is_ok());
    }

    #[test]
    fn variables_y_lua_sin_parentesis() {
        let d = tmp("vars");
        w(
            &d,
            "hyprland.conf",
            "$cfg = ~/x\nsource = $cfg/monitors.conf # nota\n",
        );
        assert!(
            scan_in(&d)
                .unwrap()
                .iter()
                .all(|c| c.kind == ConflictKind::SourceMonitors)
        );
        let d = tmp("vars2");
        w(
            &d,
            "hyprland.conf",
            "$c = .\nsource = $c/monitors.conf # n\n",
        );
        assert!(crate::config::include_status_in(&d).included);
        let d = tmp("luabr");
        w(&d, "hyprland.lua", "hl.monitor{\n output = \"A\" }\n");
        let c = scan_in(&d).unwrap();
        assert_eq!((c.len(), c[0].end_line), (1, 2));
        assert!(validate_disable(&c).is_ok());
    }

    #[test]
    fn comentario_largo_lua_y_apostrofe_en_conf() {
        let d = tmp("largo");
        w(
            &d,
            "hyprland.lua",
            "--[[\nhl.monitor({ output = \"A\" })\n]]\nhl.monitor({ output = \"B\" })\n",
        );
        let c = scan_in(&d).unwrap();
        assert_eq!(c.len(), 1, "{c:?}");
        assert_eq!(c[0].start_line, 4);
        let d = tmp("apostrofe");
        w(
            &d,
            "hyprland.conf",
            "monitorv2 {\n  output = desc:Bob's TV\n  mode = 1920x1080\n}\nbind = a,b\n",
        );
        let c = scan_in(&d).unwrap();
        assert_eq!((c[0].start_line, c[0].end_line), (1, 4));
    }
}
