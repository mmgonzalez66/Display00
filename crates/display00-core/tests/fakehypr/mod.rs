#![allow(dead_code)]
//! Hyprland simulado para tests de integración: un socket de control falso
//! (`j/monitors all`, `j/version`) y un `hyprctl` falso (en `PATH`) que solo registra sus
//! argumentos, o falla si se le pide (`Session::fail`). `Session::sync` aplica esas órdenes
//! (dialecto clásico) al "mundo" simulado y anota si en algún instante no quedó ninguna
//! pantalla con imagen. La tapa también es simulada (`Session::set_lid`), y `systemctl` y
//! `loginctl` son de mentira: nada llega a la sesión real.
//!
//! Estado global del proceso (variables de entorno, socket): cada fichero de test que lo
//! use es un proceso distinto, y dentro del fichero `session()` serializa los tests.

use display00_core::Monitor;
use display00_core::ipc::Workspace;
use display00_core::lid::Lid;
use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, Once};

static SERIAL: Mutex<()> = Mutex::new(());
static MONS: Mutex<Vec<Monitor>> = Mutex::new(Vec::new());
static WS: Mutex<Vec<Workspace>> = Mutex::new(Vec::new());
static INIT: Once = Once::new();
static ROOT: Mutex<Option<PathBuf>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn root() -> PathBuf {
    lock(&ROOT).clone().expect("session() no llamado")
}

pub struct Session {
    _guard: MutexGuard<'static, ()>,
    pub root: PathBuf,
    /// Se vio (tras alguna orden) un estado sin ninguna pantalla visible.
    pub black_screen: bool,
    /// Todas las órdenes `hyprctl` recibidas desde el principio de la sesión.
    pub history: Vec<String>,
}

pub fn config_dir() -> PathBuf {
    root().join("config").join("hypr")
}

pub fn session() -> Session {
    let guard = lock(&SERIAL);
    INIT.call_once(init);
    let root = root();
    for d in ["config", "state", "backups"] {
        let _ = std::fs::remove_dir_all(root.join(d));
    }
    let _ = std::fs::remove_file(root.join("run/display00-pending"));
    let _ = std::fs::write(root.join("hyprctl.log"), "");
    let _ = std::fs::remove_file(root.join("fail"));
    let _ = std::fs::write(root.join("failed.log"), "");
    // Portátil con la tapa abierta, salvo que el test diga otra cosa.
    std::fs::write(root.join("lid"), "open").unwrap();
    std::fs::create_dir_all(root.join("config/hypr")).unwrap();
    std::fs::create_dir_all(root.join("config/display00")).unwrap();
    // Nunca bloquear la sesión real del que ejecuta los tests.
    std::fs::write(
        root.join("config/display00/settings.json"),
        r#"{"lidMode":true,"lockOnLidClose":false,"lockCommand":"true","autoUpdate":false}"#,
    )
    .unwrap();
    lock(&MONS).clear();
    lock(&WS).clear();
    Session {
        _guard: guard,
        root,
        black_screen: false,
        history: vec![],
    }
}

fn init() {
    let root = std::env::temp_dir().join(format!("display00-fakehypr-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let sockdir = root.join("run/hypr/fake");
    std::fs::create_dir_all(&sockdir).unwrap();
    std::fs::create_dir_all(root.join("bin")).unwrap();
    // `fail` (ver `Session::fail`): la orden que contenga la 1.ª línea falla tantas veces
    // como diga la 2.ª, sin aplicarse, y queda en `failed.log`.
    let hyprctl = r#"#!/bin/sh
f="$D00_FAKE_ROOT/fail"
if [ -s "$f" ]; then
    pat=$(sed -n 1p "$f"); n=$(sed -n 2p "$f")
    case "$*" in
    *"$pat"*)
        if [ "$n" -gt 0 ]; then
            printf '%s
%s
' "$pat" $((n - 1)) > "$f"
            printf '%s
' "$*" >> "$D00_FAKE_ROOT/failed.log"
            echo "error: fallo simulado" >&2
            exit 1
        fi
        ;;
    esac
fi
printf '%s
' "$*" >> "$D00_FAKE_LOG"
echo ok
"#;
    let refuse = "#!/bin/sh\necho \"$0: no disponible en los tests\" >&2\nexit 1\n";
    for (tool, script) in [
        ("hyprctl", hyprctl),
        ("systemctl", refuse),
        ("loginctl", refuse),
    ] {
        use std::os::unix::fs::PermissionsExt;
        let p = root.join("bin").join(tool);
        std::fs::write(&p, script).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!(
        "{}:{}",
        root.join("bin").display(),
        std::env::var("PATH").unwrap_or_default()
    );
    // SAFETY: una sola vez, antes de arrancar el servidor ni leer estas variables.
    unsafe {
        std::env::set_var("DISPLAY00_ASSUME_CONNECTORS", "1");
        std::env::set_var("HOME", &root);
        std::env::set_var("XDG_CONFIG_HOME", root.join("config"));
        std::env::set_var("XDG_STATE_HOME", root.join("state"));
        std::env::set_var("XDG_DATA_HOME", root.join("data"));
        std::env::set_var("XDG_CACHE_HOME", root.join("cache"));
        std::env::set_var("XDG_RUNTIME_DIR", root.join("run"));
        std::env::set_var("DISPLAY00_BACKUP_DIR", root.join("backups"));
        std::env::set_var("DISPLAY00_LID_FILE", root.join("lid"));
        std::env::set_var("HYPRLAND_INSTANCE_SIGNATURE", "fake");
        std::env::remove_var("WAYLAND_DISPLAY");
        std::env::set_var("D00_FAKE_LOG", root.join("hyprctl.log"));
        std::env::set_var("D00_FAKE_ROOT", &root);
        std::env::set_var("PATH", path);
    }
    let listener = UnixListener::bind(sockdir.join(".socket.sock")).unwrap();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut s) = conn else { continue };
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let body = if req.starts_with("j/monitors") {
                serde_json::to_string(&*lock(&MONS)).unwrap()
            } else if req.starts_with("j/workspaces") {
                serde_json::to_string(&*lock(&WS)).unwrap()
            } else if req.starts_with("j/version") {
                r#"{"tag":"v0.50.0"}"#.to_string()
            } else {
                String::new()
            };
            let _ = s.write_all(body.as_bytes());
        }
    });
    *lock(&ROOT) = Some(root);
}

/// El Hyprland simulado, construido sobre su carpeta: nunca se busca en otras (como
/// `/run/user/<uid>/hypr`), así que si el simulado falla no se acaba en la sesión real.
pub fn hypr() -> display00_core::ipc::Hyprland {
    display00_core::ipc::Hyprland::at(&root().join("run/hypr"), "fake")
        .expect("Hyprland falso no localizable")
}

/// Rellena `id`/`mirrorOf` de forma coherente con el campo `mirror` (nombre del origen).
fn normalize(list: &mut [Monitor]) {
    for (i, m) in list.iter_mut().enumerate() {
        m.id = i as i64;
    }
    let ids: Vec<(String, i64)> = list.iter().map(|m| (m.name.clone(), m.id)).collect();
    for m in list.iter_mut() {
        m.mirror_of = match &m.mirror {
            Some(src) => ids
                .iter()
                .find(|(n, _)| n == src)
                .map_or(src.clone(), |(_, id)| id.to_string()),
            None => "none".into(),
        };
    }
}

fn visible(list: &[Monitor]) -> bool {
    // Hay imagen si alguna pantalla física está activa, no duplica a otra y su DPMS no
    // la apaga; una duplicada solo se ve si su origen está activo y no duplica a su vez.
    list.iter()
        .filter(|m| !m.name.starts_with("HEADLESS") && !m.name.starts_with("FALLBACK"))
        .any(|m| !m.disabled && m.mirror.is_none())
}

impl Session {
    /// Estado de la tapa que leerá `lid::state()` (`None`: equipo sin tapa).
    pub fn set_lid(&self, lid: Option<Lid>) {
        let text = match lid {
            Some(Lid::Open) => "open",
            Some(Lid::Closed) => "closed",
            None => "",
        };
        std::fs::write(self.root.join("lid"), text).unwrap();
    }

    /// Las próximas `times` órdenes de `hyprctl` que contengan `pattern` fallan.
    pub fn fail(&self, pattern: &str, times: u32) {
        std::fs::write(self.root.join("fail"), format!("{pattern}\n{times}\n")).unwrap();
    }

    /// Órdenes de `hyprctl` que fallaron a propósito (ver [`Session::fail`]).
    pub fn failed(&self) -> Vec<String> {
        std::fs::read_to_string(self.root.join("failed.log"))
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    }

    pub fn set(&self, monitors: &[Monitor]) {
        let mut v = monitors.to_vec();
        normalize(&mut v);
        *lock(&MONS) = v;
    }

    pub fn get(&self) -> Vec<Monitor> {
        lock(&MONS).clone()
    }

    pub fn find(&self, name: &str) -> Monitor {
        self.get()
            .into_iter()
            .find(|m| m.name == name)
            .unwrap_or_else(|| panic!("no hay {name}"))
    }

    pub fn modify(&self, f: impl FnOnce(&mut Vec<Monitor>)) {
        let mut g = lock(&MONS);
        f(&mut g);
        normalize(&mut g);
    }

    pub fn unplug(&self, name: &str) {
        self.modify(|v| v.retain(|m| m.name != name));
        // Como Hyprland: sus espacios de trabajo pasan a otra pantalla activa.
        let to = self
            .get()
            .into_iter()
            .find(|m| !m.disabled && m.mirror.is_none())
            .map(|m| m.name);
        for w in lock(&WS).iter_mut().filter(|w| w.monitor == name) {
            w.monitor = to.clone().unwrap_or_default();
        }
    }

    /// Espacios de trabajo en vivo: (número, monitor).
    pub fn set_workspaces(&self, list: &[(i64, &str)]) {
        *lock(&WS) = list
            .iter()
            .map(|(id, mon)| Workspace {
                id: *id,
                name: id.to_string(),
                monitor: mon.to_string(),
            })
            .collect();
    }

    pub fn workspace_monitor(&self, id: i64) -> String {
        lock(&WS)
            .iter()
            .find(|w| w.id == id)
            .map(|w| w.monitor.clone())
            .unwrap_or_default()
    }

    /// Lee las órdenes registradas por `hyprctl`, las aplica al mundo y las devuelve.
    pub fn sync(&mut self) -> Vec<String> {
        let log = std::fs::read_to_string(root().join("hyprctl.log")).unwrap_or_default();
        std::fs::write(root().join("hyprctl.log"), "").unwrap();
        let cmds: Vec<String> = log.lines().map(String::from).collect();
        for line in &cmds {
            self.history.push(line.clone());
            if let Some(batch) = line.strip_prefix("--batch ") {
                for part in batch.split(" ; ") {
                    if let Some(rule) = part.trim().strip_prefix("keyword monitor ") {
                        self.apply_rule(rule);
                    }
                }
            } else if let Some(rest) = line.strip_prefix("dispatch moveworkspacetomonitor ") {
                let mut it = rest.split_whitespace();
                if let (Some(sel), Some(mon)) = (it.next(), it.next()) {
                    for w in lock(&WS).iter_mut() {
                        if w.id.to_string() == sel || format!("name:{}", w.name) == sel {
                            w.monitor = mon.to_string();
                        }
                    }
                }
            } else if let Some(rest) = line.strip_prefix("dispatch dpms ") {
                let mut it = rest.split_whitespace();
                let on = it.next() == Some("on");
                if let Some(name) = it.next() {
                    self.modify(|v| {
                        if let Some(m) = v.iter_mut().find(|m| m.name == name) {
                            m.dpms_status = on;
                        }
                    });
                }
            }
        }
        cmds
    }

    fn apply_rule(&mut self, rule: &str) {
        let parts: Vec<&str> = rule.split(',').collect();
        let id = parts[0].trim();
        let mut v = self.get();
        if let Some(m) = v.iter_mut().find(|m| m.output_id() == id || m.name == id) {
            if parts.get(1).map(|s| s.trim()) == Some("disable") {
                m.disabled = true;
            } else {
                let was_disabled = m.disabled;
                m.disabled = false;
                if was_disabled {
                    m.dpms_status = true;
                }
                if let Some(mode) = parts.get(1) {
                    let mode = mode.trim().trim_end_matches("Hz");
                    if let Some((res, hz)) = mode.split_once('@')
                        && let Some((w, h)) = res.split_once('x')
                        && let (Ok(w), Ok(h), Ok(hz)) = (w.parse(), h.parse(), hz.parse())
                    {
                        (m.width, m.height, m.refresh_rate) = (w, h, hz);
                    }
                }
                if let Some(pos) = parts.get(2)
                    && let Some((x, y)) = pos.trim().split_once('x')
                    && let (Ok(x), Ok(y)) = (x.parse(), y.parse())
                {
                    (m.x, m.y) = (x, y);
                }
                if let Some(Ok(s)) = parts.get(3).map(|s| s.trim().parse::<f64>()) {
                    m.scale = s;
                }
                m.mirror = None;
                let mut i = 4;
                while i + 1 < parts.len() {
                    match parts[i].trim() {
                        "transform" => m.transform = parts[i + 1].trim().parse().unwrap_or(0),
                        "vrr" => m.vrr = parts[i + 1].trim() != "0",
                        "mirror" => m.mirror = Some(parts[i + 1].trim().to_string()),
                        _ => {}
                    }
                    i += 2;
                }
            }
        }
        normalize(&mut v);
        if !visible(&v) {
            self.black_screen = true;
        }
        *lock(&MONS) = v;
    }
}

pub fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}
