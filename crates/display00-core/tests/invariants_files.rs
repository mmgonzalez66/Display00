//! Invariantes sobre ficheros: render del fichero de monitores (idempotente, sin claves de
//! color, citas/acentos/barras, Lua y clásico), restauración exacta de takeover (CRLF, sin
//! salto final, bloques Lua multilínea, enlaces simbólicos) y funciones de consulta que no
//! abren ni escriben la configuración (inotify, como `no_config_touch.rs`).
#![cfg(target_os = "linux")]
mod common;
use common::{isolate_env, mon};
use display00_core::Monitor;
use display00_core::config::{self, include_status_in, parse_lua_rules, render_file};
use display00_core::takeover::{disable_in, restore_in, scan_in, validate_disable};
use std::ffi::CString;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);
/// `save()`/`target_file()` usan el XDG_CONFIG_HOME global del proceso: se serializan.
static GLOBAL_CFG: Mutex<()> = Mutex::new(());

struct Tmp(PathBuf);
impl Tmp {
    fn new() -> Self {
        isolate_env();
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let p = std::env::temp_dir().join(format!("display00-files-{}-{}", std::process::id(), n));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
    fn write(&self, rel: &str, content: &str) -> PathBuf {
        let f = self.0.join(rel);
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(&f, content).unwrap();
        f
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        // Puede haber carpetas de solo lectura.
        fn unlock(p: &Path) {
            let _ = fs::set_permissions(p, fs::Permissions::from_mode(0o755));
            if let Ok(rd) = fs::read_dir(p) {
                for e in rd.flatten() {
                    if e.file_type().is_ok_and(|t| t.is_dir()) {
                        unlock(&e.path());
                    }
                }
            }
        }
        unlock(&self.0);
        let _ = fs::remove_dir_all(&self.0);
    }
}

// ---------------------------------------------------------------------------
// Generación determinista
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
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
}

const NAMES: &[&str] = &[
    "eDP-1", "LVDS-1", "DSI-1", "eDP-2", "HDMI-A-1", "DP-1", "DP-1-1", "DP-2", "DP-3",
];
const DESCS: &[&str] = &[
    "",
    "Dell Inc. DELL U2720Q ABC123",
    "Chimei \"Quote\" 15,6",
    "Dock, with comma; semicolon",
    "Ünïcödé Mönitor ñandú 日本語",
    "back\\slash \\\\ end\\",
    "it's a 'single' quote",
    "closing }) inside) and ]] and --[[ comment",
    "tab\there",
    "monitor=fake,preferred,auto,1",
    "#hash # and -- dashes",
];

fn gen_set(r: &mut Rng) -> Vec<Monitor> {
    let n = 1 + r.below(4);
    let mut used: Vec<&str> = vec![];
    while used.len() < n {
        let c = *r.pick(NAMES);
        if !used.contains(&c) {
            used.push(c);
        }
    }
    used.iter()
        .map(|nm| {
            let mut m = mon(
                nm,
                r.pick(DESCS),
                1920,
                1080,
                *r.pick(&[60.0, 59.94, 144.0, 119.98]),
                *r.pick(&[0, -1920, 1920]),
                &[],
            );
            m.scale = *r.pick(&[1.0, 1.25, 1.5, 2.0, 1.333]);
            m.transform = r.below(4) as u8;
            m.vrr = r.below(2) == 1;
            m.disabled = r.below(5) == 0;
            m
        })
        .collect()
}

fn with_one_enabled(mut v: Vec<Monitor>) -> Vec<Monitor> {
    v[0].disabled = false;
    v
}

const COLOR_KEYS: &[&str] = &[
    "cm",
    "bitdepth",
    "sdrbrightness",
    "sdrsaturation",
    "sdr_eotf",
    "sdr_min_luminance",
    "sdr_max_luminance",
    "supports_wide_color",
    "supports_hdr",
    "icc",
    "max_luminance",
    "min_luminance",
    "max_avg_luminance",
    "wide_color_gamut",
];

/// Sin ninguna clave de color: en Lua como `clave =`; en clásico como campo entre comas.
fn assert_no_color_keys(text: &str, lua: bool) {
    for line in text
        .lines()
        .filter(|l| !l.trim_start().starts_with(['#', '-']))
    {
        if lua {
            if let Some((k, _)) = line.split_once('=') {
                let k = k.trim();
                assert!(
                    !COLOR_KEYS.contains(&k) && !k.starts_with("sdr"),
                    "clave de color `{k}` en: {line}"
                );
            }
        } else {
            for f in line
                .trim_start_matches("monitor=")
                .split(',')
                .map(str::trim)
            {
                assert!(
                    !COLOR_KEYS.contains(&f) && !f.starts_with("sdr"),
                    "clave de color `{f}` en: {line}"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 4. render_file
// ---------------------------------------------------------------------------

#[test]
fn render_is_idempotent_byte_stable_for_generated_sets() {
    isolate_env();
    let mut r = Rng(0xA5A5_5A5A_F00D_BEEF);
    for case in 0..1500 {
        let ms = with_one_enabled(gen_set(&mut r));
        for lua in [true, false] {
            let a = render_file(&ms, "", lua);
            let b = render_file(&ms, &a, lua);
            let c = render_file(&ms, &b, lua);
            assert_eq!(
                a, b,
                "caso {case} lua={lua}: el segundo render difiere\n{a}\n---\n{b}"
            );
            assert_eq!(b, c, "caso {case} lua={lua}");
            assert!(!a.contains('\r'));
            assert_no_color_keys(&a, lua);
        }
    }
}

#[test]
fn render_keeps_disconnected_rules_stable_across_swaps() {
    isolate_env();
    let a = vec![
        mon("eDP-1", "Laptop \"A\"", 1920, 1080, 60.0, 0, &[]),
        mon("DP-1", "Ext, B", 2560, 1440, 144.0, 1920, &[]),
    ];
    let b = vec![mon("eDP-1", "Laptop \"A\"", 1920, 1080, 60.0, 0, &[])];
    for lua in [true, false] {
        let full = render_file(&a, "", lua);
        let only_laptop = render_file(&b, &full, lua);
        assert!(only_laptop.contains("no conectados"), "{only_laptop}");
        assert!(
            only_laptop.contains("Ext, B") || only_laptop.contains("DP-1"),
            "{only_laptop}"
        );
        // Estable aunque se repita, y al volver el externo desaparece de "conservadas".
        assert_eq!(render_file(&b, &only_laptop, lua), only_laptop);
        let back = render_file(&a, &only_laptop, lua);
        assert_eq!(back, full, "lua={lua}: no se recupera el estado original");
        assert!(!back.contains("no conectados"));
    }
}

#[test]
fn render_never_emits_color_keys_even_if_previous_file_had_them() {
    isolate_env();
    let ms = vec![mon(
        "DP-1",
        "Dell Inc. DELL U2720Q",
        3840,
        2160,
        60.0,
        0,
        &[],
    )];
    let lua_prev = "hl.monitor({\n    output = \"desc:Dell Inc. DELL U2720Q\",\n    mode = \"3840x2160@60\",\n    position = \"0x0\",\n    scale = 1,\n    cm = \"hdr\",\n    bitdepth = 10,\n    sdrbrightness = 1.2,\n    vrr = 0\n})\n";
    let out = render_file(&ms, lua_prev, true);
    assert_no_color_keys(&out, true);
    assert_eq!(
        out.matches("hl.monitor(").count(),
        1,
        "regla duplicada: {out}"
    );
    let conf_prev = "monitor=desc:Dell Inc. DELL U2720Q,3840x2160@60,0x0,1,bitdepth,10,cm,hdr,sdrbrightness,1.2\n";
    let out = render_file(&ms, conf_prev, false);
    assert_no_color_keys(&out, false);
    assert_eq!(out.matches("monitor=").count(), 1, "{out}");
}

#[test]
fn render_lua_quoting_roundtrips_through_the_parser() {
    isolate_env();
    for desc in DESCS.iter().filter(|d| !d.is_empty()) {
        let m = mon("DP-1", desc, 1920, 1080, 60.0, 0, &[]);
        let out = render_file(std::slice::from_ref(&m), "", true);
        let rules = parse_lua_rules(&out);
        assert_eq!(rules.len(), 1, "desc {desc:?}: {out}");
        assert_eq!(rules[0].0, m.output_id(), "desc {desc:?}: {out}");
        // Mismos bytes al volver a pasar por render (con la regla previa del propio monitor).
        assert_eq!(
            render_file(std::slice::from_ref(&m), &out, true),
            out,
            "desc {desc:?}"
        );
    }
}

#[test]
fn render_lua_has_no_raw_control_chars_or_unescaped_quotes() {
    isolate_env();
    for desc in [
        "a\"b",
        "line\nbreak",
        "cr\rhere",
        "nul\u{1}x",
        "\\\"",
        "emoji \u{1F600}",
    ] {
        let m = mon("HDMI-A-1", desc, 1920, 1080, 60.0, 0, &[]);
        let out = render_file(std::slice::from_ref(&m), "", true);
        let line = out
            .lines()
            .find(|l| l.trim_start().starts_with("output ="))
            .unwrap();
        // Cada línea de la regla es una sola línea Lua; las comillas internas van escapadas.
        let inner = line
            .trim()
            .trim_start_matches("output = \"")
            .trim_end_matches("\",");
        let mut esc = false;
        for c in inner.chars() {
            assert!(!(c == '"' && !esc), "comilla sin escapar en {line:?}");
            assert!((c as u32) >= 0x20, "carácter de control en {line:?}");
            esc = c == '\\' && !esc;
        }
        assert!(!esc, "barra final sin pareja en {line:?}");
    }
}

#[test]
fn render_classic_has_one_monitor_line_per_output_for_any_description() {
    isolate_env();
    for desc in DESCS {
        let ms = vec![
            mon("DP-1", desc, 1920, 1080, 60.0, 0, &[]),
            mon("HDMI-A-1", "Other", 1920, 1080, 60.0, 1920, &[]),
        ];
        let out = render_file(&ms, "", false);
        let body: Vec<&str> = out.lines().skip(2).filter(|l| !l.is_empty()).collect();
        assert_eq!(body.len(), 2, "desc {desc:?}: líneas inesperadas\n{out}");
        assert!(
            body.iter().all(|l| l.starts_with("monitor=")),
            "desc {desc:?}\n{out}"
        );
        // Ni comas ni `;` de la descripción rompen los campos: 9 campos como mucho por regla.
        for l in &body {
            assert!(l.split(',').count() <= 8, "demasiados campos en {l:?}");
            assert!(
                !l.contains(';'),
                "`;` en la regla clásica (rompe --batch): {l:?}"
            );
        }
    }
}

#[test]
fn render_classic_description_with_newline_stays_on_one_line() {
    isolate_env();
    for desc in ["new\nline", "cr\rx"] {
        let m = mon("DP-1", desc, 1920, 1080, 60.0, 0, &[]);
        let out = render_file(std::slice::from_ref(&m), "", false);
        let body: Vec<&str> = out.lines().skip(2).filter(|l| !l.is_empty()).collect();
        assert_eq!(body.len(), 1, "desc {desc:?}:\n{out:?}");
    }
}

#[test]
fn render_classic_description_with_edge_spaces_is_byte_stable() {
    isolate_env();
    let m = mon("DP-1", "  leading and trailing  ", 1920, 1080, 60.0, 0, &[]);
    let a = render_file(std::slice::from_ref(&m), "", false);
    assert_eq!(render_file(std::slice::from_ref(&m), &a, false), a);
}

#[test]
fn render_handles_crlf_and_missing_final_newline_in_previous_file() {
    isolate_env();
    let ms = vec![mon("eDP-1", "Laptop", 1920, 1080, 60.0, 0, &[])];
    let lua_prev = "-- viejo\r\nhl.monitor({\r\n    output = \"HDMI-A-9\",\r\n    mode = \"1920x1080@60\",\r\n    position = \"0x0\",\r\n    scale = 1\r\n})";
    let out = render_file(&ms, lua_prev, true);
    assert!(!out.contains('\r'), "{out:?}");
    assert!(out.contains("HDMI-A-9"));
    assert!(out.ends_with('\n'));
    assert_eq!(render_file(&ms, &out, true), out);
    let conf_prev = "monitor=HDMI-A-9,1920x1080@60,0x0,1\r\nmonitor=DP-9,preferred,auto,1";
    let out = render_file(&ms, conf_prev, false);
    assert!(!out.contains('\r'), "{out:?}");
    assert!(out.contains("HDMI-A-9") && out.contains("DP-9"));
    assert_eq!(render_file(&ms, &out, false), out);
}

#[test]
fn render_never_writes_a_layout_with_every_output_disabled() {
    isolate_env();
    let mut a = mon("eDP-1", "Laptop", 1920, 1080, 60.0, 0, &[]);
    let mut b = mon("DP-1", "Ext", 1920, 1080, 60.0, 0, &[]);
    a.disabled = true;
    b.disabled = true;
    for lua in [true, false] {
        let out = render_file(&[a.clone(), b.clone()], "", lua);
        let active = if lua {
            out.matches("hl.monitor(").count() - out.matches("disabled = true").count()
        } else {
            out.lines()
                .filter(|l| l.starts_with("monitor=") && !l.ends_with(",disable"))
                .count()
        };
        assert!(active >= 1, "lua={lua}: ninguna salida activa\n{out}");
    }
}

#[test]
fn render_self_mirror_is_dropped() {
    isolate_env();
    let mut selfm = mon("HDMI-A-1", "TV", 1920, 1080, 60.0, 0, &[]);
    selfm.mirror = Some("HDMI-A-1".into());
    for lua in [true, false] {
        let out = render_file(std::slice::from_ref(&selfm), "", lua);
        assert!(!out.contains("mirror"), "lua={lua}: {out}");
    }
}

#[test]
fn render_mirrors_never_point_at_disabled_or_self() {
    isolate_env();
    let mut lap = mon("eDP-1", "Laptop", 1920, 1080, 60.0, 0, &[]);
    lap.disabled = true;
    let mut ext = mon("DP-1", "Ext", 1920, 1080, 60.0, 0, &[]);
    ext.mirror = Some("eDP-1".into());
    let mut selfm = mon("HDMI-A-1", "TV", 1920, 1080, 60.0, 0, &[]);
    selfm.mirror = Some("HDMI-A-1".into());
    for lua in [true, false] {
        let out = render_file(&[lap.clone(), ext.clone(), selfm.clone()], "", lua);
        assert!(!out.contains("mirror"), "lua={lua}: {out}");
    }
}

// ---- save(): idempotente y sin escribir si no cambia ----

/// Carpeta `hypr` del entorno aislado. `isolate_env()` va aquí y no solo en `Tmp::new()`:
/// si un test que la usa corre primero en el proceso, `config_dir()` apuntaría al
/// `~/.config/hypr` real y `reset_cfg()` lo borraría.
fn config_hypr() -> PathBuf {
    isolate_env();
    let d = display00_core::ipc::config_dir();
    assert!(
        d.starts_with(std::env::temp_dir()),
        "config_dir fuera del entorno aislado: {}",
        d.display()
    );
    d
}

fn cfg_lock() -> std::sync::MutexGuard<'static, ()> {
    GLOBAL_CFG.lock().unwrap_or_else(|e| e.into_inner())
}

fn reset_cfg(lua: bool) -> PathBuf {
    let d = config_hypr();
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    if lua {
        fs::write(d.join("hyprland.lua"), "-- main\n").unwrap();
    }
    d
}

const MASK: u32 = libc::IN_CLOSE_WRITE
    | libc::IN_MODIFY
    | libc::IN_ATTRIB
    | libc::IN_CREATE
    | libc::IN_DELETE
    | libc::IN_MOVED_TO
    | libc::IN_MOVED_FROM;

struct Watch(i32);
impl Watch {
    fn new(paths: &[&Path]) -> Self {
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK) };
        assert!(fd >= 0);
        for p in paths {
            let c = CString::new(p.to_str().unwrap()).unwrap();
            let wd = unsafe { libc::inotify_add_watch(fd, c.as_ptr(), MASK) };
            assert!(wd >= 0, "inotify_add_watch {}", p.display());
        }
        Watch(fd)
    }
    fn events(&self) -> usize {
        let mut buf = [0u8; 8192];
        let n = unsafe { libc::read(self.0, buf.as_mut_ptr().cast(), buf.len()) };
        let (mut off, mut count) = (0usize, 0usize);
        while n > 0 && off + 16 <= n as usize {
            let len = u32::from_ne_bytes(buf[off + 12..off + 16].try_into().unwrap()) as usize;
            count += 1;
            off += 16 + len;
        }
        count
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe { libc::close(self.0) };
    }
}

#[test]
fn save_twice_is_byte_stable_and_second_save_touches_nothing() {
    for lua in [true, false] {
        let _g = cfg_lock();
        let dir = reset_cfg(lua);
        let ms = with_one_enabled(vec![
            mon("eDP-1", "Laptop \"Ü\"", 1920, 1200, 60.0, 0, &[]),
            mon("DP-1", "Dell, Ext", 2560, 1440, 144.0, 1920, &[]),
        ]);
        let path = config::save(&ms).unwrap();
        let first = fs::read(&path).unwrap();
        let w = Watch::new(&[&dir, &path]);
        let again = config::save(&ms).unwrap();
        assert_eq!(again, path);
        assert_eq!(fs::read(&path).unwrap(), first, "lua={lua}");
        assert_eq!(
            w.events(),
            0,
            "lua={lua}: el 2º save() tocó la config (Hyprland recargaría)"
        );
        // Y lo escrito es el punto fijo de render_file.
        let text = String::from_utf8(first).unwrap();
        assert_eq!(render_file(&ms, &text, lua), text);
    }
}

#[test]
fn save_refuses_a_monitors_file_with_user_config_and_leaves_it_intact() {
    let cases = [
        (
            true,
            "-- mío\nhl.monitor({ output = \"DP-1\", mode = \"preferred\" })\n\
             hl.workspace_rule({ workspace = \"1\", monitor = \"DP-1\" })\n",
        ),
        (
            true,
            "hl.monitor({ output = mi_salida, mode = \"preferred\" })\n", // salida no literal
        ),
        (
            false,
            "monitor=DP-1,preferred,auto,1\nworkspace=1,monitor:DP-1\n",
        ),
    ];
    for (lua, user) in cases {
        let _g = cfg_lock();
        let dir = reset_cfg(lua);
        let file = dir.join(if lua { "monitors.lua" } else { "monitors.conf" });
        fs::write(&file, user).unwrap();
        let ms = vec![mon("eDP-1", "Laptop", 1920, 1080, 60.0, 0, &[])];
        let err = config::save(&ms).unwrap_err();
        assert!(err.contains("no es de monitores"), "lua={lua}: {err}");
        assert_eq!(fs::read_to_string(&file).unwrap(), user, "lua={lua}");
    }
}

/// Copia `suffix` (`.bak`, `.display00-orig`) de `file` en `DISPLAY00_BACKUP_DIR` (la ruta
/// real del original, con `/` cambiada por `%`, como `config::backup_path`).
fn backup_of(file: &Path, suffix: &str) -> PathBuf {
    let real = fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let flat = real.to_string_lossy().replace('/', "%");
    let dir = PathBuf::from(std::env::var_os("DISPLAY00_BACKUP_DIR").expect("isolate_env"));
    assert!(dir.starts_with(std::env::temp_dir()), "{}", dir.display());
    dir.join(format!("{flat}{suffix}"))
}

/// La primera vez que Display00 reescribe un fichero de monitores ajeno (nwg-displays, a
/// mano) guarda la versión original para siempre (`.display00-orig`) y, en cada guardado,
/// la anterior (`.bak`).
#[test]
fn save_keeps_the_original_and_the_previous_version() {
    for lua in [true, false] {
        let _g = cfg_lock();
        let dir = reset_cfg(lua);
        let file = dir.join(if lua { "monitors.lua" } else { "monitors.conf" });
        let foreign = if lua {
            "hl.monitor({ output = \"DP-1\", mode = \"1920x1080@60\", position = \"0x0\", scale = 1 })\n"
        } else {
            "monitor=DP-1,1920x1080@60,0x0,1\n"
        };
        fs::write(&file, foreign).unwrap();
        let (orig, bak) = (
            backup_of(&file, ".display00-orig"),
            backup_of(&file, ".bak"),
        );
        let _ = fs::remove_file(&orig);
        let _ = fs::remove_file(&bak);

        config::save(&[mon("DP-1", "Dell", 2560, 1440, 144.0, 0, &[])]).unwrap();
        let first = fs::read_to_string(&file).unwrap();
        assert_ne!(first, foreign, "lua={lua}");
        assert_eq!(fs::read_to_string(&orig).unwrap(), foreign, "lua={lua}");
        assert_eq!(fs::read_to_string(&bak).unwrap(), foreign, "lua={lua}");

        // Otro guardado: el `.bak` pasa a ser la versión de Display00 y el original se queda.
        config::save(&[mon("DP-1", "Dell", 1920, 1080, 60.0, 0, &[])]).unwrap();
        assert_eq!(fs::read_to_string(&bak).unwrap(), first, "lua={lua}");
        assert_eq!(fs::read_to_string(&orig).unwrap(), foreign, "lua={lua}");
    }
}

/// Un fichero que ya generó Display00 no es «el original de antes de Display00».
#[test]
fn save_over_a_display00_file_makes_no_original_copy() {
    for lua in [true, false] {
        let _g = cfg_lock();
        let dir = reset_cfg(lua);
        let file = dir.join(if lua { "monitors.lua" } else { "monitors.conf" });
        let ours = render_file(&[mon("DP-1", "Dell", 1920, 1080, 60.0, 0, &[])], "", lua);
        fs::write(&file, &ours).unwrap();
        let orig = backup_of(&file, ".display00-orig");
        let _ = fs::remove_file(&orig);
        config::save(&[mon("DP-1", "Dell", 2560, 1440, 144.0, 0, &[])]).unwrap();
        assert!(!orig.exists(), "lua={lua}");
        assert_eq!(fs::read_to_string(backup_of(&file, ".bak")).unwrap(), ours);
    }
}

/// Sin copia no se sobrescribe: si no se puede guardar el `.bak`, `save` falla y el
/// fichero de monitores queda como estaba.
#[test]
fn save_without_a_backup_leaves_the_monitors_file_intact() {
    let _g = cfg_lock();
    let dir = reset_cfg(false);
    let file = dir.join("monitors.conf");
    let foreign = "monitor=DP-1,1920x1080@60,0x0,1\n";
    fs::write(&file, foreign).unwrap();
    // Una carpeta donde iría el `.bak`: no se puede escribir encima.
    let bak = backup_of(&file, ".bak");
    let _ = fs::remove_file(&bak);
    fs::create_dir_all(&bak).unwrap();
    let r = config::save(&[mon("DP-1", "Dell", 2560, 1440, 144.0, 0, &[])]);
    fs::remove_dir_all(&bak).unwrap();
    let err = r.unwrap_err();
    assert!(err.contains("copia de seguridad"), "{err}");
    assert_eq!(fs::read_to_string(&file).unwrap(), foreign);
}

#[test]
fn what_display00_writes_is_never_foreign() {
    let ms = with_one_enabled(vec![
        mon("eDP-1", "Laptop \"Ü\"", 1920, 1200, 60.0, 0, &[]),
        mon("DP-1", "Dell, Ext", 2560, 1440, 144.0, 1920, &[]),
    ]);
    for lua in [true, false] {
        let text = render_file(&ms, "", lua)
            + &config::autostart_block(Path::new("/usr/bin/display00d"), lua);
        assert_eq!(
            config::foreign_lines(&text, lua),
            Vec::<String>::new(),
            "lua={lua}"
        );
    }
}

#[test]
fn save_through_symlink_keeps_the_link_and_updates_target() {
    let _g = cfg_lock();
    let dir = reset_cfg(true);
    let dots = dir.parent().unwrap().join("dotfiles");
    fs::create_dir_all(&dots).unwrap();
    fs::write(dots.join("monitors.lua"), "-- old\n").unwrap();
    symlink(dots.join("monitors.lua"), dir.join("monitors.lua")).unwrap();
    let ms = vec![mon("eDP-1", "Laptop", 1920, 1080, 60.0, 0, &[])];
    config::save(&ms).unwrap();
    assert!(
        fs::symlink_metadata(dir.join("monitors.lua"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    let real = fs::read_to_string(dots.join("monitors.lua")).unwrap();
    assert!(real.contains("output = \"desc:Laptop\""), "{real}");
}

#[test]
fn save_through_broken_symlink_keeps_the_link() {
    let _g = cfg_lock();
    let dir = reset_cfg(true);
    let dots = dir.parent().unwrap().join("dotfiles-broken");
    fs::create_dir_all(&dots).unwrap();
    let target = dots.join("monitors.lua"); // todavía no existe
    let _ = fs::remove_file(&target);
    symlink(&target, dir.join("monitors.lua")).unwrap();
    let ms = vec![mon("eDP-1", "Laptop", 1920, 1080, 60.0, 0, &[])];
    config::save(&ms).unwrap();
    assert!(
        fs::symlink_metadata(dir.join("monitors.lua"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(target.exists(), "el destino del enlace debe crearse");
}

// ---------------------------------------------------------------------------
// 5. takeover: restore devuelve exactamente el original
// ---------------------------------------------------------------------------

type Files = Vec<(&'static str, String)>;

fn roundtrip(label: &str, files: Files, expect_conflicts: bool) {
    let t = Tmp::new();
    for (rel, c) in &files {
        t.write(rel, c);
    }
    let conflicts = scan_in(&t.0).unwrap();
    assert_eq!(
        !conflicts.is_empty(),
        expect_conflicts,
        "{label}: {conflicts:?}"
    );
    if conflicts.is_empty() {
        return;
    }
    validate_disable(&conflicts).unwrap();
    disable_in(&t.0, &conflicts).unwrap();
    // Tras desactivar no queda ningún conflicto.
    assert!(
        scan_in(&t.0).unwrap().is_empty(),
        "{label}: aún hay conflictos tras desactivar"
    );
    let n = restore_in(&t.0).unwrap();
    assert!(n >= 1, "{label}: restore no restauró nada");
    for (rel, c) in &files {
        let got = fs::read(t.0.join(rel)).unwrap();
        assert_eq!(
            got,
            c.as_bytes(),
            "{label}: {rel} no vuelve byte a byte\nesperado: {c:?}\nobtenido: {:?}",
            String::from_utf8_lossy(&got)
        );
    }
    assert_eq!(
        restore_in(&t.0).unwrap(),
        0,
        "{label}: restore no es idempotente"
    );
}

#[test]
fn restore_is_exact_lua_crlf() {
    roundtrip(
        "lua crlf",
        vec![("hyprland.lua", "-- cfg\r\nhl.monitor({ output = \"DP-1\", mode = \"1920x1080@60\", position = \"0x0\", scale = 1 })\r\nhl.config({})\r\n".into())],
        true,
    );
}

#[test]
fn restore_is_exact_lua_without_final_newline() {
    roundtrip(
        "lua sin newline final",
        vec![("hyprland.lua", "-- cfg\nhl.monitor({ output = \"DP-1\", mode = \"preferred\", position = \"auto\", scale = 1 })".into())],
        true,
    );
}

#[test]
fn restore_is_exact_lua_multiline_block_with_tricky_strings() {
    roundtrip(
        "lua multilínea",
        vec![(
            "hyprland.lua",
            concat!(
                "local x = 1\n",
                "    hl.monitor({\n",
                "        output = \"desc:Weird }) Monitor\",\n",
                "        mode = \"2560x1440@144\",\n",
                "\t-- comentario con ) y }\n",
                "        position = \"0x0\",\n",
                "        scale = 1.25,\n",
                "    })\n",
                "hl.monitor{ output = \"HDMI-A-1\", disabled = true }\n",
                "print('fin')"
            )
            .into(),
        )],
        true,
    );
}

#[test]
fn restore_is_exact_classic_crlf_and_no_final_newline() {
    roundtrip(
        "clásico crlf",
        vec![("hyprland.conf", "general {\r\n    gaps_in = 5\r\n}\r\nmonitor=DP-1,1920x1080@60,0x0,1\r\n  monitor = HDMI-A-1, disable\r\nbind = SUPER, Q, exec, kitty".into())],
        true,
    );
    roundtrip(
        "clásico sin newline",
        vec![("hyprland.conf", "monitor=DP-1,preferred,auto,1".into())],
        true,
    );
}

#[test]
fn restore_is_exact_monitorv2_block_and_utf8() {
    roundtrip(
        "monitorv2",
        vec![(
            "hyprland.conf",
            "# ñandú ünï 日本語\nmonitorv2 {\n    output = desc:Dell \"U\" Ünï\n    mode = 2560x1440@144\n    position = 0x0\n    scale = 1\n}\nbind = SUPER, Q, exec, kitty\n".into(),
        )],
        true,
    );
}

#[test]
fn restore_is_exact_across_sourced_files() {
    roundtrip(
        "source encadenado",
        vec![
            (
                "hyprland.conf",
                "source = ./a/mon.conf\nsource = ./b.conf\n".into(),
            ),
            (
                "a/mon.conf",
                "monitor=DP-1,preferred,auto,1\r\nmonitor=HDMI-A-1,preferred,auto,1".into(),
            ),
            ("b.conf", "\n\nmonitor = DP-2,disable\n\n".into()),
        ],
        true,
    );
}

#[test]
fn restore_is_exact_through_symlinked_files_and_keeps_links() {
    let t = Tmp::new();
    let dots = t.0.join("dotfiles");
    let cfg = t.0.join("hypr");
    fs::create_dir_all(&dots).unwrap();
    fs::create_dir_all(&cfg).unwrap();
    let main = "hl.require_ok = true\nrequire(\"extra\")\r\n";
    let extra = "hl.monitor({\r\n  output = \"DP-1\",\r\n  mode = \"1920x1080@60\",\r\n  position = \"0x0\",\r\n  scale = 1\r\n})";
    fs::write(dots.join("hyprland.lua"), main).unwrap();
    fs::write(dots.join("extra.lua"), extra).unwrap();
    symlink(dots.join("hyprland.lua"), cfg.join("hyprland.lua")).unwrap();
    symlink(dots.join("extra.lua"), cfg.join("extra.lua")).unwrap();
    let conflicts = scan_in(&cfg).unwrap();
    assert_eq!(conflicts.len(), 1, "{conflicts:?}");
    disable_in(&cfg, &conflicts).unwrap();
    for f in ["hyprland.lua", "extra.lua"] {
        assert!(
            fs::symlink_metadata(cfg.join(f))
                .unwrap()
                .file_type()
                .is_symlink(),
            "{f} dejó de ser enlace"
        );
    }
    assert!(
        fs::read_to_string(dots.join("extra.lua"))
            .unwrap()
            .contains("[Display00] desactivado")
    );
    assert_eq!(
        fs::read_to_string(dots.join("hyprland.lua")).unwrap(),
        main,
        "el principal no debe cambiar"
    );
    restore_in(&cfg).unwrap();
    assert_eq!(fs::read_to_string(dots.join("extra.lua")).unwrap(), extra);
    for f in ["hyprland.lua", "extra.lua"] {
        assert!(
            fs::symlink_metadata(cfg.join(f))
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }
}

#[test]
fn restore_with_config_dir_itself_a_symlink() {
    let t = Tmp::new();
    let real = t.0.join("real-hypr");
    fs::create_dir_all(&real).unwrap();
    let content = "monitor=DP-1,preferred,auto,1\n";
    fs::write(real.join("hyprland.conf"), content).unwrap();
    let link = t.0.join("hypr");
    symlink(&real, &link).unwrap();
    let c = scan_in(&link).unwrap();
    assert_eq!(c.len(), 1);
    disable_in(&link, &c).unwrap();
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    restore_in(&link).unwrap();
    assert_eq!(
        fs::read_to_string(real.join("hyprland.conf")).unwrap(),
        content
    );
}

#[test]
fn broken_symlink_and_cycle_do_not_break_scan() {
    let t = Tmp::new();
    t.write(
        "hyprland.conf",
        "source = ./roto.conf\nsource = ./ciclo.conf\nmonitor=DP-1,preferred,auto,1\n",
    );
    symlink(t.0.join("no-existe.conf"), t.0.join("roto.conf")).unwrap();
    symlink(t.0.join("ciclo.conf"), t.0.join("ciclo.conf")).unwrap();
    let c = scan_in(&t.0).unwrap();
    assert!(c.iter().any(|c| c.text.contains("DP-1")), "{c:?}");
}

#[test]
fn source_cycle_between_files_terminates() {
    let t = Tmp::new();
    t.write("hyprland.conf", "source = ./a.conf\n");
    t.write(
        "a.conf",
        "source = ./hyprland.conf\nmonitor=DP-1,preferred,auto,1\n",
    );
    let c = scan_in(&t.0).unwrap();
    assert_eq!(c.len(), 1, "{c:?}");
}

#[test]
fn disable_aborts_without_touching_anything_if_a_file_changed_after_scan() {
    let t = Tmp::new();
    let a = t.write(
        "hyprland.conf",
        "source = ./b.conf\nmonitor=DP-1,preferred,auto,1\n",
    );
    let b = t.write("b.conf", "monitor=DP-2,preferred,auto,1\n");
    let c = scan_in(&t.0).unwrap();
    assert_eq!(c.len(), 2);
    fs::write(&b, "# editado a mano\nmonitor=DP-3,preferred,auto,1\n").unwrap();
    assert!(disable_in(&t.0, &c).is_err());
    assert_eq!(
        fs::read_to_string(&a).unwrap(),
        "source = ./b.conf\nmonitor=DP-1,preferred,auto,1\n"
    );
    assert_eq!(
        fs::read_to_string(&b).unwrap(),
        "# editado a mano\nmonitor=DP-3,preferred,auto,1\n"
    );
}

#[test]
fn disable_with_a_readonly_file_is_all_or_nothing() {
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let t = Tmp::new();
    let a_src = "source = ./b.conf\nmonitor=DP-1,preferred,auto,1\n";
    let b_src = "monitor=DP-2,preferred,auto,1\n";
    let a = t.write("hyprland.conf", a_src);
    let b = t.write("b.conf", b_src);
    let c = scan_in(&t.0).unwrap();
    fs::set_permissions(&b, fs::Permissions::from_mode(0o444)).unwrap();
    fs::set_permissions(&t.0, fs::Permissions::from_mode(0o555)).unwrap();
    assert!(validate_disable(&c).is_err() || disable_in(&t.0, &c).is_err());
    fs::set_permissions(&t.0, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        fs::read_to_string(&a).unwrap(),
        a_src,
        "el primer fichero quedó a medias"
    );
    assert_eq!(fs::read_to_string(&b).unwrap(), b_src);
}

#[test]
fn non_standalone_lua_rule_is_refused_and_nothing_changes() {
    let t = Tmp::new();
    let src = "if big then hl.monitor({ output = \"DP-1\", mode = \"preferred\", position = \"auto\", scale = 1 }) end\n";
    let f = t.write("hyprland.lua", src);
    let c = scan_in(&t.0).unwrap();
    assert!(disable_in(&t.0, &c).is_err());
    assert_eq!(fs::read_to_string(&f).unwrap(), src);
}

// ---------------------------------------------------------------------------
// 3. Consultas: no abren ni escriben la configuración
// ---------------------------------------------------------------------------

const CONFLICT: &str =
    "hl.monitor({ output = \"DP-1\", mode = \"1920x1080@60\", position = \"0x0\", scale = 1 })\n";

#[test]
fn queries_emit_no_inotify_events_lua_and_classic() {
    for lua in [true, false] {
        let _g = cfg_lock();
        let t = Tmp::new();
        let (main, mon_file) = if lua {
            ("hyprland.lua", "monitors.lua")
        } else {
            ("hyprland.conf", "monitors.conf")
        };
        let main_src = if lua {
            format!("require(\"monitors\")\n{CONFLICT}")
        } else {
            format!(
                "source = {}/{mon_file}\nmonitor=DP-1,preferred,auto,1\n",
                t.0.display()
            )
        };
        t.write(main, &main_src);
        t.write(
            mon_file,
            if lua {
                "-- display00\n"
            } else {
                "# display00\n"
            },
        );
        // Hace que `target_file()` apunte a esta carpeta durante las consultas globales.
        let global = config_hypr();
        let _ = fs::remove_dir_all(&global);
        fs::create_dir_all(global.parent().unwrap()).unwrap();
        symlink(&t.0, &global).unwrap();

        let (m, mf) = (t.0.join(main), t.0.join(mon_file));
        let w = Watch::new(&[&t.0, &m, &mf]);

        let st = include_status_in(&t.0);
        assert_eq!(st.flavor == display00_core::ipc::Flavor::Lua, lua);
        let conflicts = scan_in(&t.0).unwrap();
        let _ = validate_disable(&conflicts);
        let _ = config::include_status();
        let _ = display00_core::takeover::scan();
        let _ = config::target_file();
        let _ = config::can_write(&m);
        let live = vec![mon(
            "DP-1",
            "Dell",
            1920,
            1080,
            60.0,
            0,
            &["1920x1080@60.00Hz"],
        )];
        let _ = render_file(&live, &fs::read_to_string(&mf).unwrap(), lua);
        let _ = config::to_lua(&live);
        let _ = config::to_conf(&live);
        let _ = parse_lua_rules(&fs::read_to_string(&m).unwrap());
        // Planificar y sembrar la base de datos de perfiles solo lee la configuración.
        let mut db = display00_core::profiles::Db::default();
        let _ = display00_core::profiles::plan(&mut db, &live, None);
        let _ = display00_core::profiles::Db::seed(&live);
        let _ = display00_core::lid::state();
        let _ = display00_core::settings::Settings::load();

        assert_eq!(
            w.events(),
            0,
            "lua={lua}: una consulta tocó la configuración"
        );
        assert_eq!(fs::read_to_string(&m).unwrap(), main_src);
        let _ = fs::remove_file(&global);
    }
}

#[test]
fn queries_work_on_a_fully_readonly_tree() {
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let t = Tmp::new();
    t.write(
        "hyprland.lua",
        &format!("require(\"monitors\")\nrequire(\"sub.x\")\n{CONFLICT}"),
    );
    t.write("monitors.lua", "-- display00\n");
    t.write("sub/x.lua", CONFLICT);
    fn lock(p: &Path) {
        if let Ok(rd) = fs::read_dir(p) {
            for e in rd.flatten() {
                let path = e.path();
                if path.is_dir() {
                    lock(&path);
                } else {
                    fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
                }
            }
        }
        fs::set_permissions(p, fs::Permissions::from_mode(0o555)).unwrap();
    }
    lock(&t.0);
    let st = include_status_in(&t.0);
    assert!(st.included);
    assert!(
        !st.writable,
        "solo lectura: no debe figurar como escribible"
    );
    let c = scan_in(&t.0).unwrap();
    assert_eq!(c.len(), 2, "{c:?}");
    assert!(
        validate_disable(&c).is_err(),
        "validar con todo en solo lectura debe fallar sin escribir"
    );
}

#[test]
fn queries_on_missing_or_garbage_config_do_not_panic_or_create_files() {
    let t = Tmp::new();
    let before = fs::read_dir(&t.0).unwrap().count();
    let _ = include_status_in(&t.0);
    let _ = scan_in(&t.0);
    let _ = restore_in(&t.0); // sin nada que restaurar: no debe crear nada
    assert_eq!(
        fs::read_dir(&t.0).unwrap().count(),
        before,
        "una consulta creó ficheros"
    );
    t.write("hyprland.lua", "\u{0}\u{1}binary\u{ff}");
    let _ = include_status_in(&t.0);
    let _ = scan_in(&t.0);
}
