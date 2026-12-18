//! Comunicación con Hyprland.
//!
//! Las lecturas van directamente por el socket de control (`.socket.sock`), sin lanzar
//! procesos. Las acciones (poco frecuentes) pasan por `hyprctl`: `eval` con Lua en
//! Hyprland >= 0.55 con `hyprland.lua`, `keyword`/`dispatch` en cualquier otro caso.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde::Serialize;

use crate::monitor::Monitor;

/// Primera versión de Hyprland con configuración Lua.
const LUA_MIN_MINOR: u32 = 55;

/// Dialecto con el que se aplican los cambios en Hyprland.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Flavor {
    /// `hyprctl eval '<lua>'` (Hyprland >= 0.55 con `hyprland.lua`).
    Lua,
    /// `hyprctl keyword` / `hyprctl dispatch` (hyprland.conf y versiones antiguas).
    Classic,
}

/// Resultado de `hyprctl eval` según su salida (ya recortada): Hyprland termina bien
/// aunque el código falle, y las versiones sin `eval` responden con un aviso
/// («unknown request», «invalid...»).
fn eval_outcome(out: String) -> Result<(), String> {
    let low = out.to_lowercase();
    if ["error", "unknown", "invalid"]
        .iter()
        .any(|p| low.starts_with(p))
    {
        return Err(out);
    }
    Ok(())
}

/// Lua si existe `config_dir/hyprland.lua` (solo comprueba el sistema de ficheros).
pub fn detect_flavor(config_dir: &Path) -> Flavor {
    if config_dir.join("hyprland.lua").exists() {
        Flavor::Lua
    } else {
        Flavor::Classic
    }
}

/// Carpeta de configuración de Hyprland (`$XDG_CONFIG_HOME/hypr` o `~/.config/hypr`).
pub fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_default()
        .join("hypr")
}

/// Una instancia de Hyprland en ejecución.
#[derive(Debug, Clone)]
pub struct Hyprland {
    pub signature: String,
    dir: PathBuf,
    flavor: Arc<OnceLock<Flavor>>,
}

fn unsafe_uid() -> u32 {
    // Sin valor de reserva: con él se aceptaría como propio el socket de otro usuario.
    // SAFETY: getuid no tiene requisitos y no puede fallar.
    unsafe { libc::getuid() }
}

/// ¿Es `path` del usuario `uid` y no un enlace simbólico?
fn owned_by(path: &Path, uid: u32) -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_symlink() && m.uid() == uid)
}

/// Carpetas candidatas con las instancias de Hyprland, en orden de preferencia.
pub fn socket_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut push = |p: PathBuf| {
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    };
    if let Some(x) = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        push(PathBuf::from(x).join("hypr"));
    }
    push(PathBuf::from(format!("/run/user/{}", unsafe_uid())).join("hypr"));
    push(PathBuf::from("/tmp/hypr")); // Hyprland < 0.40
    dirs
}

/// Literal de cadena Lua entre comillas dobles (escapa `\`, `"` y caracteres de control;
/// el resto, incluido Unicode, va tal cual en UTF-8). `{:?}` de Rust no sirve: genera
/// escapes `\u{..}` y `\'` que Lua puede no entender.
pub fn lua_quote(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '"' => o.push_str("\\\""),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                o.push_str(&format!("\\{:03}", c as u32));
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// Tiempo máximo de una llamada a `hyprctl` (un Hyprland colgado no debe colgarnos).
const HYPRCTL_TIMEOUT: Duration = Duration::from_secs(10);

/// Ejecuta un comando con tiempo máximo: devuelve (éxito, stdout, stderr).
pub(crate) fn run_with_timeout(
    mut cmd: Command,
    timeout: Duration,
) -> Result<(bool, String, String), String> {
    use std::process::Stdio;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("No se pudo ejecutar {:?}: {e}", cmd.get_program()))?;
    let drain = |r: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            if let Some(mut r) = r {
                let _ = r.read_to_end(&mut b);
            }
            String::from_utf8_lossy(&b).trim().to_string()
        })
    };
    let out = drain(child.stdout.take().map(|r| Box::new(r) as _));
    let err = drain(child.stderr.take().map(|r| Box::new(r) as _));
    let deadline = std::time::Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if std::time::Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{:?} no respondió en {} s (¿Hyprland colgado?)",
                    cmd.get_program(),
                    timeout.as_secs()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(e.to_string()),
        }
    };
    Ok((
        status.success(),
        out.join().unwrap_or_default(),
        err.join().unwrap_or_default(),
    ))
}

/// Espacio de trabajo en vivo (`j/workspaces`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Workspace {
    pub id: i64,
    pub name: String,
    /// Nombre del monitor que lo muestra.
    pub monitor: String,
}

impl Workspace {
    /// Los especiales (scratchpads) no pertenecen a un monitor concreto.
    pub fn is_special(&self) -> bool {
        self.id < 0 && self.name.starts_with("special")
    }
    /// Selector para los dispatchers: el número o `name:<nombre>`.
    pub fn selector(&self) -> String {
        if self.id > 0 {
            self.id.to_string()
        } else {
            format!("name:{}", self.name)
        }
    }
}

/// Una orden de monitor en los dos dialectos.
#[derive(Debug, Clone)]
pub struct MonitorCmd {
    /// Código Lua (`hl.monitor({...})`).
    pub lua: String,
    /// Argumento de `keyword monitor`.
    pub classic: String,
}

/// Línea de `hyprctl --batch` con varias reglas de monitor.
pub fn classic_batch(rules: &[String]) -> String {
    rules
        .iter()
        .map(|r| format!("keyword monitor {r}"))
        .collect::<Vec<_>>()
        .join(" ; ")
}

/// Error de la respuesta de `hyprctl --batch`: cada orden devuelve `ok` (según la versión
/// separados por saltos de línea o pegados: `okok`). Lo que no sea `ok` es un error.
fn batch_error(out: &str) -> Option<String> {
    out.lines()
        .map(str::trim)
        .map(|l| {
            let mut l = l;
            while let Some(r) = l.strip_prefix("ok") {
                l = r.trim_start();
            }
            l
        })
        .find(|l| !l.is_empty())
        .map(str::to_owned)
}

/// Socket de Wayland de la instancia: `hyprland.lock` lleva el pid en la primera línea y
/// el nombre del socket (`wayland-1`) en la segunda.
fn wayland_from_lock(text: &str) -> Option<String> {
    let name = text.lines().nth(1)?.trim();
    (!name.is_empty() && !name.contains('/') && !name.chars().any(char::is_control))
        .then(|| name.to_owned())
}

/// Extrae `major.minor` de una etiqueta como `v0.55.1` o `0.34.0-rc1`.
fn parse_minor(tag: &str) -> Option<(u32, u32)> {
    let mut it = tag.trim().trim_start_matches('v').split('.');
    let major = it.next()?.parse().ok()?;
    let minor: String = it
        .next()?
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    Some((major, minor.parse().ok()?))
}

impl Hyprland {
    /// Localiza la instancia: primero `HYPRLAND_INSTANCE_SIGNATURE`, si no la más
    /// reciente de la primera carpeta de `socket_dirs()` que tenga una que acepte
    /// conexiones.
    pub fn discover() -> Result<Self, String> {
        Self::discover_in(
            &socket_dirs(),
            std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok(),
            unsafe_uid(),
        )
    }

    /// La instancia `signature` de la carpeta `base` (p. ej. `$XDG_RUNTIME_DIR/hypr`), sin
    /// buscar en ninguna otra: para quien sabe dónde está, como los tests con un Hyprland
    /// simulado (no deben acabar nunca en la sesión real). Como en `discover`, solo vale si
    /// es del propio usuario y acepta conexiones.
    pub fn at(base: &Path, signature: &str) -> Result<Self, String> {
        let h = Self {
            dir: base.join(signature),
            signature: signature.to_string(),
            flavor: Arc::default(),
        };
        if h.usable(unsafe_uid()) {
            Ok(h)
        } else {
            Err(format!(
                "No hay ninguna instancia de Hyprland en {}",
                h.dir.display()
            ))
        }
    }

    /// ¿Es del usuario `uid` (carpeta y socket, sin enlaces) y acepta conexiones?
    fn usable(&self, uid: u32) -> bool {
        owned_by(&self.dir, uid) && owned_by(&self.dir.join(".socket.sock"), uid) && self.alive()
    }

    /// Como [`discover`](Self::discover), con las carpetas, la firma y el uid propio dados.
    /// Las carpetas se recorren por orden de preferencia (dentro de cada una, la instancia
    /// más reciente primero) y solo valen instancias del propio usuario: una carpeta
    /// compartida (`/tmp/hypr`) la puede crear cualquiera con un Hyprland falso.
    fn discover_in(dirs: &[PathBuf], sig: Option<String>, uid: u32) -> Result<Self, String> {
        let make = |dir: PathBuf, signature: String| Self {
            dir,
            signature,
            flavor: Arc::default(),
        };
        let usable = |h: &Self| h.usable(uid);
        if let Some(sig) = sig {
            for base in dirs {
                let h = make(base.join(&sig), sig.clone());
                if usable(&h) {
                    return Ok(h);
                }
            }
        }
        for base in dirs {
            let Ok(entries) = std::fs::read_dir(base) else {
                continue;
            };
            let mut candidates: Vec<(std::time::SystemTime, Self)> = entries
                .flatten()
                .filter_map(|e| {
                    let mtime = e.metadata().ok()?.modified().ok()?;
                    let sig = e.file_name().into_string().ok()?;
                    Some((mtime, make(e.path(), sig)))
                })
                .collect();
            candidates.sort_by_key(|c| std::cmp::Reverse(c.0));
            if let Some((_, h)) = candidates.into_iter().find(|(_, h)| usable(h)) {
                return Ok(h);
            }
        }
        Err("No hay ninguna instancia de Hyprland en ejecución".into())
    }

    /// Versión de Hyprland (etiqueta de `j/version`), si responde.
    pub fn version(&self) -> Option<String> {
        let v: serde_json::Value = serde_json::from_str(&self.request("j/version").ok()?).ok()?;
        ["tag", "version"]
            .iter()
            .find_map(|k| v.get(k)?.as_str().filter(|s| !s.is_empty()))
            .map(str::to_owned)
    }

    /// Dialecto a usar: Lua si hay `hyprland.lua` y la versión en ejecución lo soporta, y
    /// clásico sin `hyprland.lua` o con una versión anterior a la 0.55. Se calcula una vez,
    /// salvo con una versión desconocida (Hyprland sin responder): entonces se usa Lua sin
    /// fijarlo y se vuelve a preguntar la próxima vez.
    pub fn flavor(&self) -> Flavor {
        if let Some(f) = self.flavor.get() {
            return *f;
        }
        if detect_flavor(&config_dir()) == Flavor::Classic {
            return *self.flavor.get_or_init(|| Flavor::Classic);
        }
        match self.version().as_deref().and_then(parse_minor) {
            Some((0, minor)) if minor < LUA_MIN_MINOR => {
                *self.flavor.get_or_init(|| Flavor::Classic)
            }
            Some(_) => *self.flavor.get_or_init(|| Flavor::Lua),
            // Versión desconocida (Hyprland sin responder): Lua, pero sin fijarlo.
            None => Flavor::Lua,
        }
    }

    /// Entorno para los programas que lanzamos y deben hablar con esta sesión (el
    /// bloqueador). El servicio suele arrancar antes que Hyprland y no hereda
    /// `WAYLAND_DISPLAY`: sin ella hyprlock aborta ("Couldn't connect to a wayland
    /// compositor") y la sesión se queda sin bloquear.
    pub fn session_env(&self) -> Vec<(&'static str, String)> {
        let mut env = vec![("HYPRLAND_INSTANCE_SIGNATURE", self.signature.clone())];
        let wayland = std::fs::read_to_string(self.dir.join("hyprland.lock"))
            .ok()
            .and_then(|t| wayland_from_lock(&t))
            .or_else(|| {
                std::env::var("WAYLAND_DISPLAY")
                    .ok()
                    .filter(|v| !v.is_empty())
            });
        if let Some(w) = wayland {
            env.push(("WAYLAND_DISPLAY", w));
        }
        env
    }

    pub fn alive(&self) -> bool {
        UnixStream::connect(self.dir.join(".socket.sock")).is_ok()
    }

    /// Petición cruda al socket de control (p. ej. `j/monitors all`).
    pub fn request(&self, cmd: &str) -> Result<String, String> {
        let mut s = UnixStream::connect(self.dir.join(".socket.sock"))
            .map_err(|e| format!("No se pudo conectar con Hyprland: {e}"))?;
        s.set_read_timeout(Some(Duration::from_secs(5))).ok();
        s.set_write_timeout(Some(Duration::from_secs(5))).ok();
        s.write_all(cmd.as_bytes()).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        s.read_to_end(&mut out).map_err(|e| e.to_string())?;
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    pub fn monitors(&self) -> Result<Vec<Monitor>, String> {
        let json = self.request("j/monitors all")?;
        let mut list: Vec<Monitor> =
            serde_json::from_str(&json).map_err(|e| format!("JSON de Hyprland inválido: {e}"))?;
        // `mirrorOf` es el id del origen ("none" si no duplica): traducirlo a nombre.
        let names: Vec<(i64, String)> = list.iter().map(|m| (m.id, m.name.clone())).collect();
        crate::monitor::mark_twins(&mut list);
        for m in &mut list {
            m.mirror = match m.mirror_of.as_str() {
                "" | "none" => None,
                // Id numérico: si no corresponde a ningún monitor (-1, obsoleto), no es espejo.
                v => match v.parse::<i64>() {
                    Ok(id) => names.iter().find(|(i, _)| *i == id).map(|(_, n)| n.clone()),
                    Err(_) => Some(v.to_string()),
                }
                .filter(|src| *src != m.name),
            };
        }
        Ok(list)
    }

    fn hyprctl(&self, args: &[&str]) -> Result<String, String> {
        let mut cmd = Command::new("hyprctl");
        cmd.env("HYPRLAND_INSTANCE_SIGNATURE", &self.signature)
            .args(args);
        let (ok, stdout, stderr) = run_with_timeout(cmd, HYPRCTL_TIMEOUT)
            .map_err(|e| format!("No se pudo ejecutar hyprctl: {e}"))?;
        if !ok {
            return Err([stdout, stderr]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" "));
        }
        Ok(stdout)
    }

    /// Recarga la configuración (`hyprctl reload`).
    pub fn reload(&self) -> Result<(), String> {
        self.hyprctl(&["reload"]).map(|_| ())
    }

    /// Ejecuta código Lua en Hyprland (`hyprctl eval`).
    pub fn eval(&self, lua: &str) -> Result<(), String> {
        eval_outcome(self.hyprctl(&["eval", lua])?)
    }

    /// Aplica reglas de monitor con el dialecto de esta instancia.
    pub fn apply_monitor_cmds(&self, cmds: &[MonitorCmd]) -> Result<(), String> {
        if cmds.is_empty() {
            return Ok(());
        }
        match self.flavor() {
            Flavor::Lua => {
                let lua: String = cmds.iter().map(|c| c.lua.as_str()).collect();
                self.eval(&lua)
            }
            Flavor::Classic => {
                let rules: Vec<String> = cmds.iter().map(|c| c.classic.clone()).collect();
                let out = self.hyprctl(&["--batch", &classic_batch(&rules)])?;
                batch_error(&out).map_or(Ok(()), Err)
            }
        }
    }

    /// Espacios de trabajo en vivo.
    pub fn workspaces(&self) -> Result<Vec<Workspace>, String> {
        let json = self.request("j/workspaces")?;
        serde_json::from_str(&json).map_err(|e| format!("j/workspaces: {e}"))
    }

    /// Lleva un espacio de trabajo (selector de [`Workspace::selector`]) a un monitor.
    pub fn move_workspace(&self, workspace: &str, monitor: &str) -> Result<(), String> {
        match self.flavor() {
            Flavor::Lua => self.eval(&format!(
                "hl.dispatch(hl.dsp.workspace.move({{ workspace = {}, monitor = {} }}))",
                lua_quote(workspace),
                lua_quote(monitor)
            )),
            Flavor::Classic => {
                let out =
                    self.hyprctl(&["dispatch", "moveworkspacetomonitor", workspace, monitor])?;
                if out.is_empty() || out == "ok" {
                    Ok(())
                } else {
                    Err(out)
                }
            }
        }
    }

    /// ¿Está la sesión bloqueada (bloqueo de Wayland activo)? `None` si este Hyprland no
    /// lo dice (anterior a `hyprctl locked`) o no responde.
    pub fn locked(&self) -> Option<bool> {
        parse_locked(&self.request("j/locked").ok()?)
    }

    /// Valor global de `misc:vrr` (0-3), si Hyprland lo informa.
    pub fn global_vrr(&self) -> Option<u8> {
        let json = self.request("j/getoption misc:vrr").ok()?;
        let v: serde_json::Value = serde_json::from_str(&json).ok()?;
        v.get("int")?
            .as_u64()
            .filter(|v| *v <= 3)
            .and_then(|v| u8::try_from(v).ok())
    }

    /// Enciende o apaga una pantalla (DPMS).
    pub fn dpms(&self, monitor: &str, on: bool) -> Result<(), String> {
        match self.flavor() {
            Flavor::Lua => self.eval(&format!(
                "hl.dispatch(hl.dsp.dpms({{ action = {}, monitor = hl.get_monitor({}) }}))",
                lua_quote(if on { "enable" } else { "disable" }),
                lua_quote(monitor)
            )),
            Flavor::Classic => {
                let out =
                    self.hyprctl(&["dispatch", "dpms", if on { "on" } else { "off" }, monitor])?;
                if out.is_empty() || out == "ok" {
                    Ok(())
                } else {
                    Err(out)
                }
            }
        }
    }

    /// Lista de teclas/switches con bind activo (p. ej. `switch:on:Lid Switch`).
    pub fn bind_keys(&self) -> Result<Vec<String>, String> {
        let json = self.request("j/binds")?;
        let v: Vec<serde_json::Value> = serde_json::from_str(&json).map_err(|e| e.to_string())?;
        Ok(v.iter()
            .filter_map(|b| b.get("key")?.as_str().map(str::to_owned))
            .collect())
    }

    /// Abre el socket de eventos (`.socket2.sock`). Devuelve un iterador de líneas
    /// `evento>>datos` que termina cuando Hyprland se cierra.
    pub fn events(&self) -> Result<impl Iterator<Item = String> + use<>, String> {
        let s = UnixStream::connect(self.dir.join(".socket2.sock"))
            .map_err(|e| format!("No se pudo abrir el socket de eventos: {e}"))?;
        Ok(event_lines(s))
    }
}

/// Líneas de eventos. Se leen como bytes: un título de ventana que no es UTF-8 válido
/// (`windowtitle>>…` de un cliente Xwayland en Latin-1) no debe cortar el flujo, que solo
/// termina en EOF o con un error de lectura real.
fn event_lines<R: Read>(r: R) -> impl Iterator<Item = String> {
    BufReader::new(r)
        .split(b'\n')
        .map_while(Result::ok)
        .map(|l| String::from_utf8_lossy(&l).into_owned())
}

/// Respuesta de `j/locked`: `{"locked": true}`. Un Hyprland antiguo contesta
/// "unknown request".
fn parse_locked(json: &str) -> Option<bool> {
    serde_json::from_str::<serde_json::Value>(json)
        .ok()?
        .get("locked")?
        .as_bool()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `hyprctl eval` acaba con éxito aunque el Lua falle: el error está en la salida.
    #[test]
    fn eval_no_da_por_buena_una_respuesta_de_error() {
        assert_eq!(eval_outcome("ok".into()), Ok(()));
        assert_eq!(eval_outcome(String::new()), Ok(()));
        for out in [
            "error: [string \"hl.monitor({\"]:1: unexpected symbol near <eof>",
            "Error: hl.monitor: output is required",
            "unknown request",
            "Invalid dispatcher",
        ] {
            assert_eq!(eval_outcome(out.into()), Err(out.to_string()), "{out}");
        }
    }

    #[test]
    fn estado_del_bloqueo() {
        assert_eq!(parse_locked("{\n    \"locked\": true\n}\n"), Some(true));
        assert_eq!(parse_locked(r#"{"locked": false}"#), Some(false));
        assert_eq!(parse_locked("unknown request"), None);
        assert_eq!(parse_locked(""), None);
    }

    #[test]
    fn eventos_con_utf8_invalido_no_cortan_el_flujo() {
        let raw: &[u8] = b"monitoradded>>DP-1\nactivewindow>>x,caf\xe9\nmonitorremoved>>DP-1\n";
        let lines: Vec<String> = event_lines(raw).collect();
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert_eq!(lines[0], "monitoradded>>DP-1");
        assert_eq!(lines[2], "monitorremoved>>DP-1");
    }

    #[test]
    fn socket_wayland_desde_hyprland_lock() {
        assert_eq!(
            wayland_from_lock("886\nwayland-1\n").as_deref(),
            Some("wayland-1")
        );
        assert_eq!(wayland_from_lock("886\n"), None); // Hyprland antiguo: solo el pid
        assert_eq!(wayland_from_lock("886\n../x\n"), None);
        assert_eq!(wayland_from_lock(""), None);
    }

    #[test]
    fn el_entorno_de_sesion_incluye_wayland_display() {
        let dir = tmp("lock");
        std::fs::write(dir.join("hyprland.lock"), "1234\nwayland-7\n").unwrap();
        let h = Hyprland {
            dir: dir.clone(),
            signature: "sig".into(),
            flavor: Arc::default(),
        };
        let env = h.session_env();
        assert!(env.contains(&("HYPRLAND_INSTANCE_SIGNATURE", "sig".into())));
        assert!(env.contains(&("WAYLAND_DISPLAY", "wayland-7".into())));
        let _ = std::fs::remove_dir_all(dir);
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("d00-ipc-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn flavor_por_fichero() {
        let d = tmp("flavor");
        assert_eq!(detect_flavor(&d), Flavor::Classic);
        std::fs::write(d.join("hyprland.conf"), "").unwrap();
        assert_eq!(detect_flavor(&d), Flavor::Classic);
        std::fs::write(d.join("hyprland.lua"), "").unwrap();
        assert_eq!(detect_flavor(&d), Flavor::Lua);
        assert_eq!(serde_json::to_string(&Flavor::Lua).unwrap(), "\"lua\"");
    }

    #[test]
    fn batch_clasico() {
        let r = vec!["DP-1,disable".to_string(), "eDP-1,preferred,auto,1".into()];
        assert_eq!(
            classic_batch(&r),
            "keyword monitor DP-1,disable ; keyword monitor eDP-1,preferred,auto,1"
        );
    }

    #[test]
    fn respuesta_de_batch() {
        assert_eq!(batch_error("ok"), None);
        assert_eq!(batch_error("okok\nok"), None);
        assert_eq!(batch_error("ok\n"), None);
        assert_eq!(
            batch_error("ok\nInvalid monitor"),
            Some("Invalid monitor".into())
        );
        assert_eq!(batch_error("okError: bad"), Some("Error: bad".into()));
    }

    #[test]
    fn comillas_lua() {
        assert_eq!(
            lua_quote("desc:A \"B\" \\ é\u{301}"),
            "\"desc:A \\\"B\\\" \\\\ é\u{301}\""
        );
        assert_eq!(lua_quote("a\nb\t\u{1}"), "\"a\\nb\\t\\001\"");
    }

    #[test]
    fn comando_con_tiempo_maximo() {
        let mut c = Command::new("sleep");
        c.arg("5");
        let t = std::time::Instant::now();
        assert!(run_with_timeout(c, Duration::from_millis(200)).is_err());
        assert!(t.elapsed() < Duration::from_secs(3));
        let mut c = Command::new("sh");
        c.args(["-c", "echo hola; echo mal >&2; exit 3"]);
        assert_eq!(
            run_with_timeout(c, Duration::from_secs(5)).unwrap(),
            (false, "hola".into(), "mal".into())
        );
    }

    #[test]
    fn versiones() {
        assert_eq!(parse_minor("v0.55.1"), Some((0, 55)));
        assert_eq!(parse_minor("0.34.0-rc1"), Some((0, 34)));
        assert_eq!(parse_minor("desconocida"), None);
    }

    /// Carpeta de sockets con una instancia que acepta conexiones (el oyente se devuelve
    /// para mantenerlo vivo).
    fn instancia(base: &Path, sig: &str) -> std::os::unix::net::UnixListener {
        let dir = base.join(sig);
        std::fs::create_dir_all(&dir).unwrap();
        std::os::unix::net::UnixListener::bind(dir.join(".socket.sock")).unwrap()
    }

    fn raices(nombre: &str) -> (PathBuf, PathBuf, PathBuf) {
        let t = std::env::temp_dir().join(format!("d00-discover-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let (a, b) = (t.join("propia"), t.join("compartida"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        (t, a, b)
    }

    /// Regresión (seguridad): las instancias de todas las carpetas se ordenaban juntas
    /// por fecha, así que una carpeta compartida (`/tmp/hypr`, que cualquier usuario puede
    /// crear) con una fecha futura ganaba a la instancia real.
    #[test]
    fn una_carpeta_preferida_gana_aunque_la_otra_sea_mas_reciente() {
        let (t, propia, compartida) = raices("orden");
        let _real = instancia(&propia, "real");
        std::thread::sleep(Duration::from_millis(20));
        let _otra = instancia(&compartida, "zzz");
        let h = Hyprland::discover_in(&[propia, compartida], None, unsafe_uid()).unwrap();
        let _ = std::fs::remove_dir_all(&t);
        assert_eq!(h.signature, "real");
    }

    /// Regresión (seguridad): una instancia de otro usuario o tras un enlace no se acepta.
    #[test]
    fn solo_se_aceptan_instancias_propias() {
        let (t, propia, compartida) = raices("dueno");
        let _ajena = instancia(&compartida, "ajena");
        // Con otro uid, la carpeta (nuestra) cuenta como ajena: ni por firma ni buscando.
        let otro = unsafe_uid() + 1;
        let dirs = [propia.clone(), compartida.clone()];
        assert!(Hyprland::discover_in(&dirs, Some("ajena".into()), otro).is_err());
        assert!(Hyprland::discover_in(&dirs, None, otro).is_err());
        // Un enlace a una instancia viva tampoco.
        std::os::unix::fs::symlink(compartida.join("ajena"), propia.join("enlace")).unwrap();
        let h = Hyprland::discover_in(&[propia], None, unsafe_uid());
        let _ = std::fs::remove_dir_all(&t);
        assert!(h.is_err(), "{:?}", h.map(|h| h.signature));
    }

    #[test]
    fn carpetas_de_socket() {
        let d = socket_dirs();
        assert!(d.contains(&PathBuf::from("/tmp/hypr")));
        assert_eq!(d.last(), Some(&PathBuf::from("/tmp/hypr")));
    }
}
