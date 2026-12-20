//! Actualizaciones automáticas: detección del tipo de instalación, consulta de la última
//! versión en GitHub, verificación (firma minisign de `SHA256SUMS` + sha256) e instalación.
//!
//! Sin dependencias HTTP: se usa `curl` (o `wget`). La firma es obligatoria.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::service;

const REPO: &str = "mmgonzalez66/Display00";
const PUBKEY: &str = include_str!("../../../packaging/minisign.pub");
const CHECK_EVERY: u64 = 3600;
/// Error de [`install`] cuando ya no hay nada que instalar (no es un fallo real).
pub const UP_TO_DATE: &str = "ya está al día";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InstallKind {
    Deb,
    Rpm,
    AppImage,
    /// install.sh / tarball en `~/.local` o `/usr/local`.
    Local,
    /// Paquete `display00` o `display00-bin` de pacman (AUR o el `.pkg.tar.zst` de la release).
    Pacman,
    /// Nix sin autoactualización (aarch64, `autoUpdate = false`).
    Nix,
    /// Nix con autoactualización: la versión nueva va a `~/.local/share/display00/nix` y el
    /// lanzador del paquete la usa en lugar de la de la store (ver `flake.nix`).
    NixSelf,
    /// Compilado desde el árbol de fuentes o desconocido.
    Dev,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub current: String,
    pub latest: Option<String>,
    pub available: bool,
    pub kind: InstallKind,
    /// Display00 puede instalar la actualización por sí mismo.
    pub automatic: bool,
    pub instructions: Option<String>,
    pub last_check: Option<u64>,
    pub error: Option<String>,
}

// ---------------------------------------------------------------------------
// Lógica pura
// ---------------------------------------------------------------------------

pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim();
    let s = s.strip_prefix('v').unwrap_or(s);
    let core = s.split(['-', '+']).next()?;
    let mut it = core.split('.');
    let a = it.next()?.parse().ok()?;
    let b = it.next()?.parse().ok()?;
    let c = it.next()?.parse().ok()?;
    it.next().is_none().then_some((a, b, c))
}

/// ¿Lleva sufijo de preversión (`0.5.0-rc.1`)? Una versión final es posterior a sus
/// preversiones.
fn is_prerelease(s: &str) -> bool {
    s.trim()
        .split('+')
        .next()
        .is_some_and(|core| core.contains('-'))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c || (l == c && is_prerelease(current) && !is_prerelease(latest)),
        _ => false,
    }
}

pub fn asset_name(kind: InstallKind, version: &str) -> Option<String> {
    let v = version.trim().trim_start_matches('v');
    match kind {
        InstallKind::Deb => Some(format!("Display00_{v}_amd64.deb")),
        InstallKind::Rpm => Some(format!("Display00-{v}-1.x86_64.rpm")),
        InstallKind::AppImage => Some(format!("Display00_{v}_amd64.AppImage")),
        InstallKind::Local | InstallKind::NixSelf => {
            Some(format!("display00-{v}-linux-x86_64.tar.gz"))
        }
        InstallKind::Pacman => Some(pacman_asset(pacman_pkgname(), v)),
        InstallKind::Nix | InstallKind::Dev => None,
    }
}

/// Paquetes de pacman publicados en cada release (`.pkg.tar.zst`), con el mismo nombre que
/// en AUR: `display00` (compilado con makepkg) y `display00-bin` (binario de AUR). El
/// temporizador instala encima el del mismo nombre: el otro chocaría (`conflicts`).
pub const PACMAN_PKGS: [&str; 2] = ["display00", "display00-bin"];

pub fn pacman_asset(pkgname: &str, version: &str) -> String {
    let v = version.trim().trim_start_matches('v');
    format!("{pkgname}-{v}-1-x86_64.pkg.tar.zst")
}

static PACMAN_PKG: OnceLock<String> = OnceLock::new();

/// Paquete de pacman dueño del ejecutable (lo anota [`detect_install_kind`]).
fn pacman_pkgname() -> &'static str {
    PACMAN_PKG.get().map_or(PACMAN_PKGS[0], String::as_str)
}

/// Líneas `hash  fichero` (con `*` opcional de modo binario).
pub fn parse_sums(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| {
            let (hash, file) = l.trim().split_once(char::is_whitespace)?;
            let file = file.trim_start().trim_start_matches('*');
            (hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) && !file.is_empty())
                .then(|| (file.to_string(), hash.to_ascii_lowercase()))
        })
        .collect()
}

/// Verifica la firma minisign de `sums`. `pubkey` es el contenido del fichero `.pub`
/// (o solo su línea base64).
pub fn verify_sums_signature(sums: &[u8], sig: &str, pubkey: &str) -> Result<(), String> {
    let b64 = pubkey
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty() && !l.starts_with("untrusted comment"))
        .ok_or("clave pública vacía")?;
    let pk = minisign_verify::PublicKey::from_base64(b64)
        .map_err(|e| format!("clave pública no válida: {e}"))?;
    let sig =
        minisign_verify::Signature::decode(sig).map_err(|e| format!("firma no válida: {e}"))?;
    pk.verify(sums, &sig, false)
        .map_err(|e| format!("la firma no coincide: {e}"))
}

/// sha256 que `SHA256SUMS` da para `name`, después de comprobar la firma de `sums` con
/// `pubkey`. El nombre debe figurar una sola vez: con dos sumas no se sabría cuál vale.
pub fn signed_sha256(sums: &[u8], sig: &str, pubkey: &str, name: &str) -> Result<String, String> {
    verify_sums_signature(sums, sig, pubkey)?;
    let mut found = parse_sums(&String::from_utf8_lossy(sums))
        .into_iter()
        .filter(|(f, _)| f == name)
        .map(|(_, h)| h);
    let expected = found
        .next()
        .ok_or_else(|| format!("{name} no figura en SHA256SUMS"))?;
    if found.next().is_some() {
        return Err(format!("{name} figura más de una vez en SHA256SUMS"));
    }
    Ok(expected)
}

/// La descarga `file` debe tener el sha256 `expected` (de [`signed_sha256`]).
pub fn check_sha256(file: &Path, expected: &str) -> Result<(), String> {
    let got = sha256_file(file)?;
    if got == expected {
        Ok(())
    } else {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        Err(format!(
            "el sha256 de {name} no coincide (SHA256SUMS: {expected}, descarga: {got}), no se instala"
        ))
    }
}

fn instructions_for(kind: InstallKind) -> Option<String> {
    match kind {
        InstallKind::Nix => Some(
            "Actualiza con nix flake update y nixos-rebuild (o home-manager switch). \
             En x86_64, programs.display00.autoUpdate = true hace que se actualice sola."
                .into(),
        ),
        InstallKind::Dev => Some(
            "Actualiza con el gestor de paquetes de tu distro, o con git pull y recompilando"
                .into(),
        ),
        _ => None,
    }
}

/// Instrucciones a mostrar cuando Display00 no puede instalar la actualización.
fn instructions(kind: InstallKind, automatic: bool) -> Option<String> {
    instructions_for(kind).or_else(|| {
        (!automatic).then(|| {
            "Los binarios publicados son para x86_64 con glibc: actualiza con el gestor de \
             paquetes de tu distro o compilando desde el código."
                .into()
        })
    })
}

fn is_automatic(kind: InstallKind) -> bool {
    matches!(
        kind,
        InstallKind::Deb
            | InstallKind::Rpm
            | InstallKind::AppImage
            | InstallKind::Local
            | InstallKind::Pacman
            | InstallKind::NixSelf
    ) && std::env::consts::ARCH == "x86_64"
        // Los binarios publicados enlazan con glibc: no funcionarían en musl (Alpine, Void-musl).
        && !cfg!(target_env = "musl")
}

/// glibc mínima de los binarios publicados (se compilan en Ubuntu 22.04).
const MIN_GLIBC: (u32, u32) = (2, 35);

/// Versión de glibc de `getconf GNU_LIBC_VERSION` (`glibc 2.39`).
fn parse_glibc(text: &str) -> Option<(u32, u32)> {
    let v = text.trim().strip_prefix("glibc")?.trim();
    let mut it = v.split('.');
    Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
}

/// Falla si el sistema tiene una glibc demasiado antigua para los binarios publicados:
/// instalarlos dejaría la app sin arrancar. Si no se puede averiguar, se continúa.
fn check_glibc() -> Result<(), String> {
    let out = Command::new("getconf")
        .arg("GNU_LIBC_VERSION")
        .stdin(Stdio::null())
        .output()
        .ok();
    let found = out
        .and_then(|o| parse_glibc(&String::from_utf8_lossy(&o.stdout)))
        .filter(|&g| g < MIN_GLIBC);
    match found {
        Some((a, b)) => Err(format!(
            "glibc {a}.{b} es demasiado antigua (se necesita {}.{} o superior): \
             no se instala la actualización",
            MIN_GLIBC.0, MIN_GLIBC.1
        )),
        None => Ok(()),
    }
}

fn build_status(
    kind: InstallKind,
    latest: Option<String>,
    last_check: Option<u64>,
    error: Option<String>,
) -> UpdateStatus {
    let available = latest.as_deref().is_some_and(|l| is_newer(l, CURRENT));
    UpdateStatus {
        current: CURRENT.into(),
        available,
        latest,
        kind,
        automatic: is_automatic(kind),
        instructions: instructions(kind, is_automatic(kind)),
        last_check,
        error,
    }
}

// ---------------------------------------------------------------------------
// Detección
// ---------------------------------------------------------------------------

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// Ruta del ejecutable actual. Si el fichero fue sustituido mientras corría (paquete
/// actualizado), Linux añade " (deleted)": se quita para poder seguir identificándolo.
fn current_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(strip_deleted(&exe))
}

fn strip_deleted(p: &Path) -> PathBuf {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    p.as_os_str()
        .as_bytes()
        .strip_suffix(b" (deleted)")
        .map_or_else(
            || p.to_path_buf(),
            |b| PathBuf::from(std::ffi::OsString::from_vec(b.to_vec())),
        )
}

/// Salida estándar (recortada) de un comando que termina bien.
fn output(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Paquete de Nix con autoactualización. Su lanzador (`flake.nix`) indica dónde dejar la
/// versión nueva y con qué cargador y librerías de la store prepararla (patchelf): los
/// binarios de la release esperan un sistema FHS y en NixOS no arrancarían tal cual.
#[derive(Debug, Clone)]
pub struct NixSelf {
    /// `~/.local/share/display00/nix`
    pub overlay: PathBuf,
    /// `bin/` del paquete, con los lanzadores.
    pub bin: PathBuf,
    interp: String,
    rpath: String,
    patchelf: PathBuf,
}

impl NixSelf {
    /// Cambia al instalarse una versión nueva: lo vigilan la app y el daemon para reiniciarse.
    pub fn version_file(&self) -> PathBuf {
        self.overlay.join("version")
    }

    /// Lanzador del paquete (elige la versión de la store o la actualizada).
    pub fn launcher(&self, name: &str) -> PathBuf {
        self.bin.join(name)
    }

    /// Lo que comprueba el lanzador antes de usar la versión actualizada: que se preparó
    /// para estas mismas rutas de la store (tras un `nixos-rebuild` pueden cambiar).
    fn libs_stamp(&self) -> String {
        format!("{} {}\n", self.interp, self.rpath)
    }
}

/// [`nix_self`] solo si esta instalación es de Nix (las variables podrían heredarse).
pub fn nix_self_active() -> Option<NixSelf> {
    (detect_install_kind() == InstallKind::NixSelf)
        .then(nix_self)
        .flatten()
}

pub fn nix_self() -> Option<NixSelf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
    let n = NixSelf {
        overlay: var("DISPLAY00_NIX_OVERLAY")?.into(),
        bin: var("DISPLAY00_NIX_BIN")?.into(),
        interp: var("DISPLAY00_NIX_INTERP")?.into_string().ok()?,
        rpath: var("DISPLAY00_NIX_RPATH")?.into_string().ok()?,
        patchelf: var("DISPLAY00_NIX_PATCHELF")?.into(),
    };
    (n.overlay.is_absolute() && n.bin.is_absolute() && n.patchelf.is_absolute()).then_some(n)
}

fn ok(cmd: &str, args: &[&str]) -> bool {
    Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Contenido del marcador `share/display00/install-kind`: `local` (install.sh con
/// binarios) o `appimage` (install.sh --appimage). Solo `local` es una instalación
/// actualizable con el tarball; un AppImage nunca debe recibirlo.
pub fn marker_kind(text: &str) -> Option<InstallKind> {
    match text.trim() {
        "local" => Some(InstallKind::Local),
        "appimage" => Some(InstallKind::AppImage),
        _ => None,
    }
}

/// Prefijo de una instalación `local` entre `candidates` (marcador `local`).
fn local_prefix_in(
    candidates: &[PathBuf],
    user: &Path,
    exe: &Path,
    copy: &Path,
) -> Option<PathBuf> {
    candidates.iter().find_map(|p| {
        let kind = std::fs::read_to_string(p.join("share/display00/install-kind"))
            .ok()
            .and_then(|t| marker_kind(&t));
        // El binario en marcha llega con los enlaces resueltos: el prefijo, también.
        let inside = exe.starts_with(p) || p.canonicalize().is_ok_and(|c| exe.starts_with(c));
        (kind == Some(InstallKind::Local) && (inside || (p == user && exe == copy)))
            .then(|| p.clone())
    })
}

fn local_prefix() -> Option<PathBuf> {
    let exe = current_exe()?;
    let user = home().join(".local");
    local_prefix_in(
        &[user.clone(), PathBuf::from("/usr/local")],
        &user,
        &exe,
        &service::installed_binary(),
    )
}

/// `$APPIMAGE`, solo si este proceso corre de verdad dentro de ese AppImage (su binario
/// está bajo `$APPDIR`, el montaje que fija el runtime). Un programa lanzado desde otro
/// AppImage (terminal, lanzador...) hereda su `APPIMAGE`: creérselo haría que la
/// actualización sobrescribiera el AppImage de esa otra aplicación.
pub fn own_appimage() -> Option<PathBuf> {
    let img = std::env::var_os("APPIMAGE").filter(|v| !v.is_empty())?;
    let appdir = std::env::var_os("APPDIR").filter(|v| !v.is_empty())?;
    let appdir = std::fs::canonicalize(&appdir).unwrap_or_else(|_| PathBuf::from(appdir));
    let exe = std::fs::canonicalize(std::env::current_exe().ok()?).ok()?;
    let img = PathBuf::from(img);
    (exe.starts_with(&appdir) && img.is_file()).then_some(img)
}

/// AppImage en uso: [`own_appimage`], o (para el daemon copiado) el que dejó anotado la app.
fn appimage_path() -> Option<PathBuf> {
    if let Some(p) = own_appimage() {
        return Some(p);
    }
    if current_exe()? != service::installed_binary() {
        return None;
    }
    let p = PathBuf::from(
        std::fs::read_to_string(service::appimage_marker())
            .ok()?
            .trim(),
    );
    p.is_file().then_some(p)
}

pub fn detect_install_kind() -> InstallKind {
    if appimage_path().is_some() {
        return InstallKind::AppImage;
    }
    let Some(exe) = current_exe() else {
        return InstallKind::Dev;
    };
    let nix = nix_self();
    if exe.starts_with("/nix/store") || nix.as_ref().is_some_and(|n| exe.starts_with(&n.overlay)) {
        return if nix.is_some() {
            InstallKind::NixSelf
        } else {
            InstallKind::Nix
        };
    }
    if local_prefix().is_some() {
        return InstallKind::Local;
    }
    // `dpkg -S` / `rpm -qf` son lentos y el resultado no cambia mientras corre el proceso.
    static PKG: OnceLock<InstallKind> = OnceLock::new();
    *PKG.get_or_init(|| {
        let e = exe.to_string_lossy();
        if ok("dpkg", &["-S", &e]) {
            InstallKind::Deb
        } else if ok("rpm", &["-qf", &e]) {
            InstallKind::Rpm
        } else if let Some(owner) = output("pacman", &["-Qqo", &e]) {
            // display00-git (o cualquier otro) se compila desde git: no hay paquete
            // publicado que instalar encima.
            if PACMAN_PKGS.contains(&owner.as_str()) {
                let _ = PACMAN_PKG.set(owner);
                InstallKind::Pacman
            } else {
                InstallKind::Dev
            }
        } else {
            InstallKind::Dev
        }
    })
}

/// ¿La instalación `local` vive en `/usr/local` (requiere root)?
pub fn local_is_system() -> bool {
    local_prefix().is_some_and(|p| p == Path::new("/usr/local"))
}

fn is_root() -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").is_ok_and(|m| m.uid() == 0)
}

// ---------------------------------------------------------------------------
// Estado en disco (limita las consultas a una por hora)
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct State {
    last_check: Option<u64>,
    latest: Option<String>,
    /// Último intento fallido y su motivo: evita machacar la API de GitHub (límite de
    /// consultas) o la red caída reintentando en cada llamada.
    last_error_at: Option<u64>,
    last_error: Option<String>,
}

/// Espera tras un intento fallido antes de volver a consultar.
const RETRY_AFTER_ERROR: u64 = 900;

fn state_path() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/state"))
        .join("display00/update.json")
}

fn load_state() -> State {
    std::fs::read_to_string(state_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_state(s: &State) {
    let p = state_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(json) = serde_json::to_string_pretty(s) {
        // Escritura atómica (app y daemon pueden coincidir; nombre temporal propio).
        let tmp = p.with_extension(format!("json.{}.new", std::process::id()));
        if std::fs::write(&tmp, json).is_ok() && std::fs::rename(&tmp, &p).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Estado según lo último consultado, sin red. `None` si nunca se ha consultado.
pub fn cached() -> Option<UpdateStatus> {
    let s = load_state();
    s.last_check?;
    Some(build_status(
        detect_install_kind(),
        s.latest,
        s.last_check,
        None,
    ))
}

/// ¿Una consulta hecha en `last` sigue vigente en `now`? Una marca en el futuro (reloj
/// desajustado) no cuenta: si no, no se volvería a consultar hasta alcanzarla.
fn is_fresh(last: u64, now: u64) -> bool {
    last <= now && now - last < CHECK_EVERY
}

/// Consulta como mucho cada hora; entre medias devuelve lo guardado.
pub fn check() -> Result<UpdateStatus, String> {
    let s = load_state();
    if s.last_check.is_some_and(|t| is_fresh(t, now()))
        && let Some(c) = cached()
    {
        return Ok(c);
    }
    let t = now();
    if let (Some(at), Some(err)) = (s.last_error_at, s.last_error.clone())
        && at <= t
        && t - at < RETRY_AFTER_ERROR
    {
        return Ok(build_status(
            detect_install_kind(),
            s.latest,
            s.last_check,
            Some(err),
        ));
    }
    check_now()
}

/// Consulta a GitHub ahora mismo. Un fallo de red no es un `Err`: queda en `error`.
pub fn check_now() -> Result<UpdateStatus, String> {
    let kind = detect_install_kind();
    match latest_release() {
        // Publicada pero aún sin todos los ficheros: se ignora hasta la próxima consulta.
        Ok(rel) if !rel.is_complete() => {
            let s = load_state();
            let t = now();
            save_state(&State {
                last_check: Some(t),
                latest: s.latest.clone(),
                ..State::default()
            });
            Ok(build_status(kind, s.latest, Some(t), None))
        }
        Ok(rel) => {
            let v = rel.version();
            let t = now();
            save_state(&State {
                last_check: Some(t),
                latest: Some(v.clone()),
                ..State::default()
            });
            Ok(build_status(kind, Some(v), Some(t), None))
        }
        Err(e) => {
            let s = load_state();
            save_state(&State {
                last_error_at: Some(now()),
                last_error: Some(e.clone()),
                ..s
            });
            let s = load_state();
            Ok(build_status(kind, s.latest, s.last_check, Some(e)))
        }
    }
}

// ---------------------------------------------------------------------------
// Red
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

impl Release {
    /// Versión canónica `X.Y.Z` (nunca texto libre del tag: acaba en rutas y nombres).
    fn version(&self) -> String {
        parse_version(&self.tag_name).map_or_else(String::new, |(a, b, c)| format!("{a}.{b}.{c}"))
    }
    /// ¿Ya están subidos la suma y su firma? Mientras el flujo de publicación sube los
    /// ficheros, la versión existe pero aún no es instalable.
    fn is_complete(&self) -> bool {
        self.url("SHA256SUMS").is_some() && self.url("SHA256SUMS.minisig").is_some()
    }
    fn url(&self, name: &str) -> Option<&str> {
        self.assets
            .iter()
            .find(|a| a.name == name)
            .map(|a| a.browser_download_url.as_str())
    }
}

fn run_ok(mut c: Command) -> bool {
    c.stdin(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Texto de error para un código HTTP de GitHub.
fn http_error(code: u32, url: &str) -> String {
    match code {
        403 | 429 => "GitHub limita las consultas desde esta red (límite de la API); \
                      se reintentará más tarde"
            .into(),
        404 => format!("no existe {url} (¿aún no hay versiones publicadas?)"),
        c => format!("GitHub respondió HTTP {c} para {url}"),
    }
}

const NET_HINT: &str = "¿sin red, proxy sin configurar (https_proxy), reloj desajustado \
                        o sin curl/wget?";

/// Solo URLs `https://`: la URL de un asset viene de la respuesta de la API y se pasa a
/// curl/wget como argumento (una que empezara por `-` se leería como una opción).
fn require_https(url: &str) -> Result<(), String> {
    if url.starts_with("https://") {
        Ok(())
    } else {
        Err(format!("URL de descarga no válida: {url}"))
    }
}

fn http_get(url: &str) -> Result<Vec<u8>, String> {
    require_https(url)?;
    // `-q` (primero): ignora ~/.curlrc. Se pide el código HTTP para distinguir el límite de
    // consultas de GitHub de una caída de red.
    let curl = Command::new("curl")
        .args([
            "-q",
            "-sSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "10",
            "--max-time",
            "30",
            "--max-filesize",
            "10485760",
            "-A",
            "Display00-updater",
            "-H",
            "Cache-Control: no-cache",
            "-w",
            "\n%{http_code}",
            url,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    let curl_ran = curl.is_ok();
    if let Ok(mut o) = curl
        && let Some(nl) = o.stdout.iter().rposition(|&b| b == b'\n')
    {
        let code: u32 = String::from_utf8_lossy(&o.stdout[nl + 1..])
            .trim()
            .parse()
            .unwrap_or(0);
        if o.status.success() && (200..300).contains(&code) {
            o.stdout.truncate(nl);
            return Ok(o.stdout);
        }
        if code >= 400 {
            return Err(http_error(code, url));
        }
    }
    // wget solo si no hay curl: si curl falló (red, tamaño máximo superado...), wget no
    // aporta nada y no tiene límite de tamaño (todo el cuerpo acabaría en memoria).
    if curl_ran {
        return Err(format!("no se pudo descargar {url} ({NET_HINT})"));
    }
    let wget = Command::new("wget")
        .args([
            "-qO-",
            "-T",
            "30",
            "--https-only",
            "-U",
            "Display00-updater",
            "--header=Cache-Control: no-cache",
            url,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match wget {
        Ok(o) if o.status.success() => Ok(o.stdout),
        _ => Err(format!("no se pudo descargar {url} ({NET_HINT})")),
    }
}

fn download(url: &str, dest: &Path) -> Result<(), String> {
    require_https(url)?;
    let mut c = Command::new("curl");
    c.args([
        "-q",
        "-fsSL",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "15",
        "--retry",
        "2",
        // Conexiones lentas pero vivas pueden tardar; solo se aborta si se atasca.
        "--speed-limit",
        "1024",
        "--speed-time",
        "60",
        "--max-time",
        "3600",
        "-A",
        "Display00-updater",
        "-o",
    ])
    .arg(dest)
    .arg(url);
    if run_ok(c) {
        return Ok(());
    }
    let mut w = Command::new("wget");
    w.args([
        "-q",
        "-T",
        "60",
        "--https-only",
        "-U",
        "Display00-updater",
        "-O",
    ])
    .arg(dest)
    .arg(url);
    if run_ok(w) {
        Ok(())
    } else {
        Err(format!("no se pudo descargar {url} ({NET_HINT})"))
    }
}

/// Versión canónica del tag al que redirige `github.com/<repo>/releases/latest`
/// (`.../releases/tag/v0.5.3`). `None` si no apunta a un tag (sin versiones publicadas).
pub fn version_from_release_url(url: &str) -> Option<String> {
    let tag = url.trim().split("/releases/tag/").nth(1)?;
    let tag = tag.split(['?', '#', '/']).next()?;
    parse_version(tag).map(|(a, b, c)| format!("{a}.{b}.{c}"))
}

/// Última versión publicada, consultada de forma barata: una petición HEAD a la página web
/// `releases/latest` (sigue la redirección hasta el tag). No gasta el cupo de la API de
/// GitHub (60 consultas/hora sin autenticar), así que se puede llamar cada minuto. Igual
/// que la API, nunca devuelve borradores: la versión ya tiene todos sus ficheros.
pub fn latest_version_quick() -> Result<String, String> {
    let url = format!("https://github.com/{REPO}/releases/latest");
    let out = Command::new("curl")
        .args([
            "-q",
            "-sSIL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "5",
            "--connect-timeout",
            "10",
            "--max-time",
            "15",
            "-A",
            "Display00-updater",
            "-o",
            "/dev/null",
            "-w",
            "%{http_code} %{url_effective}",
            &url,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let (code, effective) = text.trim().split_once(' ').unwrap_or(("0", ""));
    let code: u32 = code.parse().unwrap_or(0);
    if !out.status.success() || !(200..300).contains(&code) {
        return Err(if code >= 400 {
            http_error(code, &url)
        } else {
            format!("no se pudo consultar {url} ({NET_HINT})")
        });
    }
    version_from_release_url(effective).ok_or_else(|| format!("{url} no apunta a ninguna versión"))
}

fn latest_release() -> Result<Release, String> {
    let body = http_get(&format!(
        "https://api.github.com/repos/{REPO}/releases/latest"
    ))?;
    let rel: Release = serde_json::from_slice(&body).map_err(|e| {
        format!("respuesta de GitHub no válida ({e}); ¿portal cautivo o proxy que devuelve HTML?")
    })?;
    parse_version(&rel.tag_name).ok_or("etiqueta de versión no válida")?;
    Ok(rel)
}

// ---------------------------------------------------------------------------
// Instalación
// ---------------------------------------------------------------------------

fn sha256_file(p: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn work_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache"))
        .join("display00/update")
}

/// Borra lo que dejaron instalaciones anteriores (el `install.sh` de una instalación local
/// reinicia el daemon que lo lanzó, así que su limpieza final nunca llega a ejecutarse).
/// Se llama con el bloqueo tomado: no hay otra instalación usando estas carpetas.
fn clean_work_dir(root: &Path) {
    for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Crea (vacío) un directorio solo accesible por el usuario actual.
fn private_dir(dir: &Path) -> Result<PathBuf, String> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let _ = std::fs::remove_dir_all(dir);
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|e| format!("no se pudo crear {}: {e}", dir.display()))?;
    // `recursive` con modo ya existente en los padres: asegurar el directorio final y su padre.
    for d in [dir, dir.parent().unwrap_or(dir)] {
        let _ = std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700));
    }
    Ok(dir.to_path_buf())
}

fn run(mut c: Command, what: &str) -> Result<(), String> {
    let out = c
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{what}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{what} falló: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// Ejecuta como root: directamente si ya lo somos, con `pkexec` si no. `None` si haría
/// falta `pkexec` y no se permite (el daemon nunca pide contraseña).
fn as_root(prog: &str, args: &[&str], prompt: bool) -> Option<Command> {
    Some(if is_root() {
        let mut c = Command::new(prog);
        c.args(args).env("DEBIAN_FRONTEND", "noninteractive");
        c
    } else {
        if !prompt {
            return None;
        }
        // pkexec limpia el entorno: `env` fija el modo no interactivo de apt/debconf.
        let mut c = Command::new("pkexec");
        c.args(["env", "DEBIAN_FRONTEND=noninteractive", prog])
            .args(args);
        c
    })
}

/// Instalación como root de un fichero ya verificado. El fichero está en un directorio del
/// usuario: cualquier proceso suyo podría cambiarlo entre la comprobación y la instalación
/// con `pkexec`. Por eso, ya como root, se copia (desde la entrada estándar, abierta por
/// nosotros sin seguir enlaces, y con tamaño máximo) a un directorio propio de root, se
/// vuelve a comprobar su sha256 allí y solo entonces se instala esa copia.
/// `$1` carpeta base (no en `/var/tmp`, que puede ser `noexec`), `$2` nombre, `$3` sha256,
/// `$4` modo (`pkg`: ejecuta el resto con la copia como último argumento; `tar`: la extrae
/// y ejecuta su `install.sh` con el resto de argumentos).
const ROOT_STAGE: &str = r#"set -eu
export HOME="${HOME:-/root}"
base=$1; name=$2; sum=$3; mode=$4; shift 4
mkdir -p -m 700 "$base"
d=$(mktemp -d "$base/update.XXXXXX")
trap 'rm -rf "$d"' EXIT
f="$d/$(basename "$name")"
head -c 536870912 > "$f"
[ "$(sha256sum "$f" | cut -d' ' -f1)" = "$sum" ] || { echo "el sha256 no coincide; no se instala" >&2; exit 1; }
if [ "$mode" = pkg ]; then "$@" "$f"; exit; fi
mkdir "$d/x"
tar --no-same-owner -xzf "$f" -C "$d/x"
if [ -f "$d/x/install.sh" ]; then s="$d/x/install.sh"; else s=$(ls "$d"/x/*/install.sh 2>/dev/null | head -n 1); fi
[ -n "$s" ] || { echo "el paquete no contiene install.sh" >&2; exit 1; }
bash "$s" "$@"
"#;

/// Carpeta de root donde se preparan las actualizaciones.
const ROOT_STAGE_BASE: &str = "/var/cache/display00";

fn stage_command(base: &str, file: &Path, sha: &str, mode: &str, cmd: &[&str]) -> Vec<String> {
    let name = file
        .file_name()
        .map_or_else(|| "paquete".into(), |n| n.to_string_lossy().into_owned());
    ["-c", ROOT_STAGE, "display00-update", base, &name, sha, mode]
        .into_iter()
        .chain(cmd.iter().copied())
        .map(str::to_owned)
        .collect()
}

/// Abre el fichero verificado sin seguir enlaces y solo si es un fichero normal.
fn open_verified(file: &Path) -> Result<std::fs::File, String> {
    use std::os::unix::fs::OpenOptionsExt;
    let f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(file)
        .map_err(|e| format!("no se pudo abrir {}: {e}", file.display()))?;
    if !f.metadata().is_ok_and(|m| m.is_file()) {
        return Err(format!("{} no es un fichero normal", file.display()));
    }
    Ok(f)
}

fn run_staged_as_root(
    file: &Path,
    sha: &str,
    mode: &str,
    cmd: &[&str],
    prompt: bool,
) -> Result<(), String> {
    let args = stage_command(ROOT_STAGE_BASE, file, sha, mode, cmd);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let label = if mode == "tar" {
        "install.sh"
    } else {
        cmd.first().copied().unwrap_or("instalador")
    };
    let mut c = as_root("sh", &refs, prompt)
        .ok_or("se necesitan permisos de administrador (actualiza desde la aplicación)")?;
    if !is_root() && service::which("pkexec").is_none() {
        return Err("falta pkexec (polkit): instala polkit o actualiza a mano con sudo".into());
    }
    let out = c
        .stdin(open_verified(file)?)
        .output()
        .map_err(|e| format!("{label}: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let e = format!(
        "{label} falló: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    );
    Err(if is_root() {
        e
    } else {
        format!("{e} (¿hay un agente de polkit en ejecución? Si no, actualiza a mano con sudo)")
    })
}

fn install_package(kind: InstallKind, file: &Path, sha: &str, prompt: bool) -> Result<(), String> {
    let run = |cmd: &[&str]| run_staged_as_root(file, sha, "pkg", cmd, prompt);
    if kind == InstallKind::Deb {
        // Con apt-get no se recurre a `dpkg -i`: sin las dependencias dejaría el paquete a
        // medio configurar.
        if service::which("apt-get").is_some() {
            return run(&["apt-get", "install", "-y"]);
        }
        return run(&["dpkg", "-i"]);
    }
    if kind == InstallKind::Pacman {
        // `pacman -U` resuelve las dependencias desde los repositorios, como un -S.
        return run(&["pacman", "-U", "--noconfirm"]);
    }
    if service::which("dnf").is_some() {
        run(&["dnf", "install", "-y"])
    } else if service::which("zypper").is_some() {
        // El rpm no está firmado por GPG: su integridad ya la garantiza la firma minisign
        // de SHA256SUMS + el sha256 comprobado antes.
        run(&[
            "zypper",
            "--non-interactive",
            "install",
            "--allow-unsigned-rpm",
        ])
    } else {
        run(&["rpm", "-U"])
    }
}

fn install_appimage(file: &Path, version: &str) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let target = appimage_path().ok_or("no se conoce la ruta del AppImage")?;
    let tmp = target.with_extension("AppImage.new");
    // Sin las variables del AppImage actual: las pone el runtime del nuevo.
    let appimage = |extract: bool| {
        let mut c = Command::new(&tmp);
        for v in ["APPIMAGE", "APPDIR", "ARGV0", "OWD"] {
            c.env_remove(v);
        }
        if extract {
            c.env("APPIMAGE_EXTRACT_AND_RUN", "1");
        }
        c
    };
    let staged = std::fs::copy(file, &tmp)
        .map_err(|e| format!("no se pudo copiar el AppImage: {e}"))
        .and_then(|_| {
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| e.to_string())
        })
        // Sin FUSE el AppImage solo arranca extrayéndose: se prueba también así.
        .and_then(|()| {
            smoke_test(|| appimage(false), "display00", version)
                .or_else(|_| smoke_test(|| appimage(true), "display00", version))
        })
        .and_then(|()| std::fs::rename(&tmp, &target).map_err(|e| e.to_string()));
    if let Err(e) = staged {
        // Disco lleno, sin permisos...: no dejar un AppImage a medias.
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    // El daemon instalado es una copia: que la app nueva la refresque y lo reinicie. Si eso
    // falla, el servicio sigue con la versión anterior hasta que se abra la app: se registra.
    // Su stderr es el del daemon (el registro): una tubería leída por este daemon se
    // rompería al reiniciarlo, a mitad de la tarea del hijo.
    let warn = |e: &str| {
        crate::clamshell::log(&format!(
            "AppImage actualizado, pero no se pudo actualizar el servicio: {e}"
        ));
    };
    match Command::new(&target)
        .arg("--install-daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
    {
        // Se espera en otro hilo (recoge al hijo: sin zombis), porque reinicia este daemon.
        Ok(mut child) => {
            std::thread::spawn(move || match child.wait() {
                Ok(st) if !st.success() => warn(&format!("--install-daemon terminó con {st}")),
                Ok(_) => {}
                Err(e) => warn(&e.to_string()),
            });
        }
        Err(e) => warn(&e.to_string()),
    }
    Ok(())
}

/// Ejecuta `cmd --version` (como mucho `timeout`) y devuelve su salida si terminó bien.
fn version_output(mut cmd: Command, timeout: std::time::Duration) -> Option<String> {
    use std::io::Read;
    cmd.arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().ok()?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) if st.success() => {
                let mut out = String::new();
                child.stdout.take()?.read_to_string(&mut out).ok()?;
                return Some(out.trim().to_string());
            }
            Ok(None) if start.elapsed() < timeout => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Ok(Some(_)) => return None,
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// ¿`out` es lo que imprime `name --version` en `version`? Una preversión puede llevar el
/// número sin el sufijo (`0.6.0` para `0.6.0-rc1`).
pub fn version_matches(out: &str, name: &str, version: &str) -> bool {
    let base = version.split('-').next().unwrap_or(version);
    [version, base].iter().any(|v| out == format!("{name} {v}"))
}

/// Comprueba que un binario nuevo arranca antes de sustituir al que funciona: una versión
/// que ni arranca (librería que falta, binario roto) dejaría la app y el daemon en bucle.
fn smoke_test(cmd: impl Fn() -> Command, name: &str, version: &str) -> Result<(), String> {
    let out = version_output(cmd(), std::time::Duration::from_secs(60));
    if out.is_some_and(|o| version_matches(&o, name, version)) {
        Ok(())
    } else {
        Err(format!(
            "{name} {version} no arranca en este sistema; se conserva la versión actual"
        ))
    }
}

/// Prueba de arranque de los binarios extraídos de un tar.gz (en `src`).
fn smoke_test_dir(src: &Path, version: &str) -> Result<(), String> {
    for b in ["display00d", "display00"] {
        smoke_test(|| Command::new(src.join(b)), b, version)?;
    }
    Ok(())
}

/// Extrae el tar.gz en `dir/extract` y devuelve la carpeta que contiene `name`.
fn extract_tarball(tarball: &Path, dir: &Path, name: &str) -> Result<PathBuf, String> {
    let out = dir.join("extract");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mut tar = Command::new("tar");
    tar.args(["--no-same-owner", "-xzf"])
        .arg(tarball)
        .arg("-C")
        .arg(&out);
    run(tar, "tar")?;
    [out.clone()]
        .into_iter()
        .chain(
            std::fs::read_dir(&out)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path()),
        )
        .find(|d| d.join(name).is_file())
        .ok_or_else(|| format!("el paquete no contiene {name}"))
}

/// Nix: prepara los binarios de la release para las librerías de la store (patchelf),
/// comprueba que arrancan y los deja en `overlay`; el fichero `version` se escribe al
/// final, así el lanzador nunca elige una versión a medio instalar.
fn install_nix(n: &NixSelf, tarball: &Path, dir: &Path, version: &str) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    // Ya instalada para estas librerías: no reescribir `version` (reiniciaría app y daemon
    // en bucle si el lanzador no la elige).
    let same = |f: PathBuf, want: String| std::fs::read_to_string(f).is_ok_and(|t| t == want);
    if same(n.version_file(), format!("{version}\n"))
        && same(n.overlay.join("libs"), n.libs_stamp())
        && ["display00", "display00d"]
            .iter()
            .all(|b| n.overlay.join("bin").join(b).is_file())
    {
        return Ok(());
    }
    let src = extract_tarball(tarball, dir, "display00d")?;
    let stage = private_dir(&dir.join("nix"))?;
    for b in ["display00", "display00d"] {
        let to = stage.join(b);
        std::fs::copy(src.join(b), &to).map_err(|e| format!("no se pudo copiar {b}: {e}"))?;
        std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
        let mut c = Command::new(&n.patchelf);
        c.args(["--set-interpreter", &n.interp, "--set-rpath", &n.rpath])
            .arg(&to);
        run(c, "patchelf")?;
        // Una versión que necesite librerías que este paquete no trae no arrancaría:
        // mejor seguir con la de la store y que la traiga un nixos-rebuild.
        let got = Command::new(&to)
            .arg("--version")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        if got != format!("{b} {version}") {
            return Err(format!(
                "{b} {version} no arranca con las librerías de este paquete de Nix; \
                 actualiza con nix flake update"
            ));
        }
    }
    std::fs::write(stage.join("libs"), n.libs_stamp()).map_err(|e| e.to_string())?;
    std::fs::write(stage.join("version"), format!("{version}\n")).map_err(|e| e.to_string())?;
    let bin = n.overlay.join("bin");
    std::fs::create_dir_all(&bin)
        .map_err(|e| format!("no se pudo crear {}: {e}", bin.display()))?;
    // Mismo sistema de ficheros (~/.cache y ~/.local suelen estarlo); si no, se copia.
    let place = |from: PathBuf, to: PathBuf| -> Result<(), String> {
        if std::fs::rename(&from, &to).is_ok() {
            return Ok(());
        }
        let tmp = to.with_extension("new");
        std::fs::copy(&from, &tmp)
            .and_then(|_| std::fs::rename(&tmp, &to))
            .map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                format!("no se pudo instalar {}: {e}", to.display())
            })
    };
    for b in ["display00", "display00d"] {
        place(stage.join(b), bin.join(b))?;
    }
    place(stage.join("libs"), n.overlay.join("libs"))?;
    place(stage.join("version"), n.version_file())
}

fn install_local(
    tarball: &Path,
    dir: &Path,
    sha: &str,
    version: &str,
    prompt: bool,
) -> Result<(), String> {
    let src = extract_tarball(tarball, dir, "install.sh")?;
    smoke_test_dir(&src, version)?;
    // Instalación de sistema: se extrae y ejecuta ya como root (ver `ROOT_STAGE`).
    if local_is_system() {
        return run_staged_as_root(
            tarball,
            sha,
            "tar",
            &["--system", "--yes", "--no-deps"],
            prompt,
        );
    }
    let script = src.join("install.sh");
    let mut args = vec![script.to_string_lossy().into_owned()];
    if local_is_system() {
        args.push("--system".into());
    }
    args.extend(["--yes".into(), "--no-deps".into()]);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run(
        {
            let mut c = Command::new("bash");
            c.args(&refs);
            c
        },
        "install.sh",
    )
}

/// Bloqueo entre instalaciones (app y daemon pueden actualizar a la vez y se pisarían el
/// directorio de trabajo). Fichero con el pid; uno huérfano (proceso muerto) se recupera.
struct InstallLock(PathBuf);

impl InstallLock {
    fn acquire(dir: &Path) -> Result<Self, String> {
        use std::io::Write;
        let _ = std::fs::create_dir_all(dir);
        let path = dir.join("install.lock");
        for _ in 0..2 {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut f) => {
                    let _ = write!(f, "{}", std::process::id());
                    return Ok(Self(path));
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    // Vivo = el pid existe, es de Display00 (no un pid reutilizado por otro
                    // programa) y el bloqueo no es de hace horas.
                    let old = std::fs::metadata(&path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.elapsed().ok())
                        .is_some_and(|d| d.as_secs() > 3 * 3600);
                    let alive = !old
                        && std::fs::read_to_string(&path)
                            .ok()
                            .and_then(|t| t.trim().parse::<u32>().ok())
                            .is_some_and(|pid| {
                                std::fs::read_to_string(format!("/proc/{pid}/comm"))
                                    .is_ok_and(|c| c.trim_start().starts_with("display00"))
                            });
                    if alive {
                        return Err("ya hay otra actualización en curso".into());
                    }
                    let _ = std::fs::remove_file(&path);
                }
                Err(e) => return Err(format!("no se pudo bloquear la actualización: {e}")),
            }
        }
        Err("ya hay otra actualización en curso".into())
    }
}

impl Drop for InstallLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Descarga, verifica (firma + sha256) e instala la última versión. `prompt`: permitir
/// pedir permisos con `pkexec` (solo cuando lo inicia el usuario desde la interfaz).
pub fn install(status: &UpdateStatus, prompt: bool) -> Result<(), String> {
    let kind = status.kind;
    if let Some(i) = instructions(kind, is_automatic(kind)) {
        return Err(i);
    }
    check_glibc()?;
    let rel = latest_release()?;
    let version = rel.version();
    if version.is_empty() {
        return Err("etiqueta de versión no válida".into());
    }
    if !is_newer(&version, CURRENT) {
        return Err(UP_TO_DATE.into());
    }
    let name = asset_name(kind, &version).ok_or("tipo de instalación no actualizable")?;
    let asset_url = rel
        .url(&name)
        .ok_or_else(|| format!("la versión {version} no incluye {name}"))?;
    let sums_url = rel
        .url("SHA256SUMS")
        .ok_or("la versión no incluye SHA256SUMS")?;
    let sig_url = rel
        .url("SHA256SUMS.minisig")
        .ok_or("versión sin firma, no se instala")?;

    let _lock = InstallLock::acquire(&work_dir())?;
    clean_work_dir(&work_dir());
    let dir = private_dir(&work_dir().join(&version))?;
    let result = (|| {
        let sums = http_get(sums_url)?;
        let sig = String::from_utf8(http_get(sig_url)?).map_err(|_| "firma no válida")?;
        // Firma de las sumas antes de descargar nada; después, el sha de la descarga.
        let expected = signed_sha256(&sums, &sig, PUBKEY, &name)?;
        let file = dir.join(&name);
        download(asset_url, &file)?;
        check_sha256(&file, &expected)?;
        match kind {
            InstallKind::AppImage => install_appimage(&file, &version),
            InstallKind::Local => install_local(&file, &dir, &expected, &version, prompt),
            InstallKind::NixSelf => {
                let n = nix_self().ok_or("faltan los datos del lanzador de Nix")?;
                install_nix(&n, &file, &dir, &version)
            }
            _ => install_package(kind, &file, &expected, prompt),
        }
    })();
    // El AppImage nuevo ya está movido; el resto se limpia siempre.
    let _ = std::fs::remove_dir_all(&dir);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mientras la publicación sube los ficheros, una versión sin la firma de las sumas no
    /// es instalable (y `install` diría «versión sin firma»).
    #[test]
    fn una_version_sin_firma_no_esta_completa() {
        let rel = |names: &[&str]| -> Release {
            let assets: Vec<_> = names
                .iter()
                .map(|n| serde_json::json!({"name": n, "browser_download_url": format!("https://x/{n}")}))
                .collect();
            serde_json::from_value(serde_json::json!({"tag_name": "v9.9.9", "assets": assets}))
                .unwrap()
        };
        assert!(rel(&["SHA256SUMS", "SHA256SUMS.minisig"]).is_complete());
        assert!(!rel(&["SHA256SUMS"]).is_complete());
        assert!(!rel(&["SHA256SUMS.minisig"]).is_complete());
        assert!(!rel(&[]).is_complete());
    }

    /// Regresión: sin actualización automática por arquitectura o libc (aarch64, musl), un
    /// .deb o un pacman no traían instrucciones y la interfaz no explicaba qué hacer.
    #[test]
    fn sin_actualizacion_automatica_hay_instrucciones() {
        assert!(instructions(InstallKind::Deb, false).is_some());
        assert!(instructions(InstallKind::Pacman, false).is_some());
        assert_eq!(instructions(InstallKind::Deb, true), None);
        assert_eq!(
            instructions(InstallKind::Nix, false),
            instructions_for(InstallKind::Nix)
        );
    }

    #[test]
    fn prueba_de_arranque_antes_de_sustituir() {
        let root = std::env::temp_dir().join(format!("d00-smoke-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // Binarios que arrancan y dicen la versión esperada: pasa.
        let good = fake_release(&root.join("good"), "0.9.0", "0.9.0");
        let src = extract_tarball(&good, &root.join("good"), "display00d").unwrap();
        assert!(smoke_test_dir(&src, "0.9.0").is_ok());
        // Otra versión (paquete equivocado) o un binario que no arranca: no se instala.
        assert!(smoke_test_dir(&src, "0.9.1").is_err());
        std::fs::write(src.join("display00"), "#!/bin/sh\nexit 127\n").unwrap();
        assert!(smoke_test_dir(&src, "0.9.0").is_err());
        std::fs::remove_file(src.join("display00d")).unwrap();
        assert!(smoke_test_dir(&src, "0.9.0").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn prueba_de_arranque_con_tiempo_limite() {
        let mut c = Command::new("sh");
        c.args(["-c", "sleep 5", "x"]);
        let t = std::time::Instant::now();
        assert_eq!(
            version_output(c, std::time::Duration::from_millis(200)),
            None
        );
        assert!(t.elapsed() < std::time::Duration::from_secs(3));
    }

    #[test]
    fn version_de_la_prueba_de_arranque() {
        assert!(version_matches("display00d 0.5.9", "display00d", "0.5.9"));
        assert!(version_matches("display00 0.6.0", "display00", "0.6.0-rc1"));
        assert!(!version_matches("display00 0.5.8", "display00", "0.5.9"));
        assert!(!version_matches("display00d 0.5.9", "display00", "0.5.9"));
    }

    /// tar.gz como el de la release, con binarios falsos que dicen ser `version`.
    fn fake_release(root: &Path, version: &str, reported: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let t = root.join(format!("display00-{version}-linux-x86_64"));
        std::fs::create_dir_all(&t).unwrap();
        for b in ["display00", "display00d"] {
            let p = t.join(b);
            std::fs::write(&p, format!("#!/bin/sh\necho '{b} {reported}'\n")).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let tarball = root.join("rel.tar.gz");
        let ok = Command::new("tar")
            .arg("-czf")
            .arg(&tarball)
            .arg("-C")
            .arg(root)
            .arg(t.file_name().unwrap())
            .status()
            .unwrap();
        assert!(ok.success());
        tarball
    }

    #[test]
    fn nix_prepara_y_coloca_la_version_nueva() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("d00-nix-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // patchelf falso: anota sus argumentos.
        let log = root.join("patchelf.log");
        let patchelf = root.join("patchelf");
        std::fs::write(
            &patchelf,
            format!("#!/bin/sh\necho \"$@\" >> '{}'\n", log.display()),
        )
        .unwrap();
        std::fs::set_permissions(&patchelf, std::fs::Permissions::from_mode(0o755)).unwrap();
        let n = NixSelf {
            overlay: root.join("overlay"),
            bin: root.join("store/bin"),
            interp: "/nix/store/x-glibc/lib/ld-linux-x86-64.so.2".into(),
            rpath: "/nix/store/a/lib:/nix/store/b/lib".into(),
            patchelf,
        };

        // Una versión que no arranca (o no es la anunciada) no se instala.
        let bad = fake_release(&root.join("bad"), "0.9.0", "0.8.0");
        let e = install_nix(&n, &bad, &root.join("w1"), "0.9.0").unwrap_err();
        assert!(e.contains("no arranca"), "{e}");
        assert!(!n.version_file().exists());

        let good = fake_release(&root.join("good"), "0.9.0", "0.9.0");
        install_nix(&n, &good, &root.join("w2"), "0.9.0").unwrap();
        assert_eq!(
            std::fs::read_to_string(n.version_file()).unwrap(),
            "0.9.0\n"
        );
        assert_eq!(
            std::fs::read_to_string(n.overlay.join("libs")).unwrap(),
            "/nix/store/x-glibc/lib/ld-linux-x86-64.so.2 /nix/store/a/lib:/nix/store/b/lib\n"
        );
        for b in ["display00", "display00d"] {
            let out = Command::new(n.overlay.join("bin").join(b))
                .arg("--version")
                .output()
                .unwrap();
            assert_eq!(
                String::from_utf8_lossy(&out.stdout).trim(),
                format!("{b} 0.9.0")
            );
        }
        let log = std::fs::read_to_string(&log).unwrap();
        assert!(log.contains("--set-interpreter /nix/store/x-glibc/lib/ld-linux-x86-64.so.2 --set-rpath /nix/store/a/lib:/nix/store/b/lib"), "{log}");
        // Sin restos de la preparación dentro del overlay.
        let mut left: Vec<String> = std::fs::read_dir(&n.overlay)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["bin", "libs", "version"]);
        // Misma versión otra vez: no se reescribe (evita reinicios en bucle).
        let stamp = |p: PathBuf| {
            use std::os::unix::fs::MetadataExt;
            let m = std::fs::metadata(p).unwrap();
            (m.ino(), m.mtime_nsec())
        };
        let before = stamp(n.version_file());
        install_nix(&n, &good, &root.join("w3"), "0.9.0").unwrap();
        assert_eq!(stamp(n.version_file()), before);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn limpia_restos_de_instalaciones_anteriores() {
        let root = std::env::temp_dir().join(format!("d00-upd-clean-{}", std::process::id()));
        for v in ["0.4.1/extract", "0.4.2"] {
            std::fs::create_dir_all(root.join(v)).unwrap();
        }
        std::fs::write(root.join("0.4.1/x.tar.gz"), "x").unwrap();
        std::fs::write(root.join("install.lock"), "1").unwrap();
        clean_work_dir(&root);
        let left: Vec<String> = std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, ["install.lock"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn version_de_la_redireccion() {
        let base = "https://github.com/mmgonzalez66/Display00/releases";
        assert_eq!(
            version_from_release_url(&format!("{base}/tag/v0.5.3")).as_deref(),
            Some("0.5.3")
        );
        assert_eq!(
            version_from_release_url(&format!("{base}/tag/0.6.0?x=1")).as_deref(),
            Some("0.6.0")
        );
        assert_eq!(
            version_from_release_url(&format!("{base}/tag/v1.2.3-rc.1")).as_deref(),
            Some("1.2.3")
        );
        // Sin versiones publicadas GitHub redirige a la lista.
        assert_eq!(version_from_release_url(base), None);
        assert_eq!(
            version_from_release_url(&format!("{base}/tag/basura")),
            None
        );
    }

    #[test]
    fn versiones() {
        assert_eq!(parse_version("v0.3.0"), Some((0, 3, 0)));
        assert_eq!(parse_version("1.20.3"), Some((1, 20, 3)));
        assert_eq!(parse_version("1.2"), None);
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(!is_newer("0.3.0", "0.3.0"));
        assert!(!is_newer("basura", "0.3.0"));
    }

    #[test]
    fn preversiones() {
        assert!(is_newer("0.5.0", "0.5.0-rc.1"));
        assert!(!is_newer("0.5.0-rc.2", "0.5.0"));
        assert!(!is_newer("0.5.0-rc.2", "0.5.0-rc.1"));
        assert!(is_newer("0.5.1", "0.5.0-rc.1"));
    }

    #[test]
    fn glibc() {
        assert_eq!(parse_glibc("glibc 2.39\n"), Some((2, 39)));
        assert_eq!(parse_glibc("musl"), None);
        assert!(parse_glibc("glibc 2.31").is_some_and(|g| g < MIN_GLIBC));
    }

    #[test]
    fn staging_de_root_recomprueba_el_sha_y_usa_la_copia() {
        let dir = std::env::temp_dir().join(format!("d00-stage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("pkg/inner")).unwrap();
        let base = dir.join("root");
        let base_s = base.to_string_lossy().into_owned();
        let out = dir.join("out");
        let stage = |file: &Path, sha: &str, mode: &str, cmd: &[&str]| {
            Command::new("sh")
                .args(stage_command(&base_s, file, sha, mode, cmd))
                // Como el temporizador de root: sin HOME.
                .env_remove("HOME")
                .stdin(open_verified(file).unwrap())
                .status()
                .unwrap()
                .success()
        };
        // pkg: el instalador recibe la copia (en la carpeta de root, no la del usuario).
        let deb = dir.join("a.deb");
        std::fs::write(&deb, b"paquete").unwrap();
        let sha = sha256_file(&deb).unwrap();
        let copy_to = format!(
            "printf '%s' \"$0\" > '{0}.path'; cp -- \"$0\" '{0}'",
            out.display()
        );
        assert!(stage(&deb, &sha, "pkg", &["sh", "-c", &copy_to]));
        assert_eq!(std::fs::read(&out).unwrap(), b"paquete");
        let used = std::fs::read_to_string(format!("{}.path", out.display())).unwrap();
        assert!(
            used.starts_with(&base_s) && used.ends_with("/a.deb"),
            "{used}"
        );
        // Cambiado tras verificar: no se ejecuta nada.
        let _ = std::fs::remove_file(&out);
        assert!(!stage(
            &deb,
            &"0".repeat(64),
            "pkg",
            &["sh", "-c", &copy_to]
        ));
        assert!(!out.exists());
        // Un enlace en lugar del paquete no se abre.
        let link = dir.join("b.deb");
        std::os::unix::fs::symlink(&deb, &link).unwrap();
        assert!(open_verified(&link).is_err());
        // tar: extrae y ejecuta su install.sh con los argumentos.
        std::fs::write(
            dir.join("pkg/inner/install.sh"),
            format!(
                "set -u\nprintf '%s ' \"$@\" > '{0}'\nprintf '%s' \"$HOME\" > '{0}.home'\n",
                out.display()
            ),
        )
        .unwrap();
        let tgz = dir.join("p.tar.gz");
        assert!(
            Command::new("tar")
                .arg("-czf")
                .arg(&tgz)
                .arg("-C")
                .arg(dir.join("pkg"))
                .arg("inner")
                .status()
                .unwrap()
                .success()
        );
        let sha = sha256_file(&tgz).unwrap();
        assert!(stage(&tgz, &sha, "tar", &["--system", "--yes"]));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), "--system --yes ");
        // install.sh usa `set -u` y $HOME: el staging lo define aunque systemd no lo haga.
        let home = std::fs::read_to_string(format!("{}.home", out.display())).unwrap();
        assert_eq!(home, "/root");
        // Sin restos en la carpeta de root.
        assert_eq!(std::fs::read_dir(&base).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn solo_se_descargan_urls_https() {
        assert!(require_https("https://github.com/x").is_ok());
        assert!(require_https("-o/etc/passwd").is_err());
        assert!(require_https("http://github.com/x").is_err());
        assert!(http_get("--config=/tmp/x").is_err());
    }

    #[test]
    fn errores_http() {
        assert!(http_error(403, "u").contains("límite"));
        assert!(http_error(404, "u").contains("publicadas"));
        assert!(http_error(500, "u").contains("500"));
    }

    #[test]
    fn nombres() {
        assert_eq!(
            asset_name(InstallKind::Rpm, "v0.3.1").as_deref(),
            Some("Display00-0.3.1-1.x86_64.rpm")
        );
        assert_eq!(
            asset_name(InstallKind::Local, "0.3.1").as_deref(),
            Some("display00-0.3.1-linux-x86_64.tar.gz")
        );
        assert_eq!(asset_name(InstallKind::Nix, "0.3.1"), None);
        assert_eq!(
            asset_name(InstallKind::NixSelf, "0.3.1").as_deref(),
            Some("display00-0.3.1-linux-x86_64.tar.gz")
        );
        assert_eq!(
            asset_name(InstallKind::Pacman, "v0.3.1").as_deref(),
            Some("display00-0.3.1-1-x86_64.pkg.tar.zst")
        );
        assert_eq!(
            pacman_asset("display00-bin", "v0.3.1"),
            "display00-bin-0.3.1-1-x86_64.pkg.tar.zst"
        );
    }

    #[test]
    fn sumas() {
        let h = "a".repeat(64);
        let t = format!("{h}  x.deb\n{}  *y.rpm\nmal  z\n", "B".repeat(64));
        let v = parse_sums(&t);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0], ("x.deb".into(), h));
        assert_eq!(v[1], ("y.rpm".into(), "b".repeat(64)));
    }

    #[test]
    fn firma_invalida() {
        assert!(verify_sums_signature(b"x", "no es firma", PUBKEY).is_err());
    }

    #[test]
    fn version_del_tag_es_canonica() {
        let r = Release {
            tag_name: "v0.5.0-../../etc".into(),
            assets: vec![],
        };
        assert_eq!(r.version(), "0.5.0");
        let r = Release {
            tag_name: "basura".into(),
            assets: vec![],
        };
        assert_eq!(r.version(), "");
    }

    /// Regresión: en Fedora Atomic `/usr/local` es un enlace a `/var/usrlocal` (y hay HOME
    /// enlazados); el binario en marcha llega ya resuelto y no casaba con el prefijo.
    #[test]
    fn prefijo_local_tras_un_enlace_simbolico() {
        let d = std::env::temp_dir().join(format!("d00-prefix-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let real = d.join("var/usrlocal");
        std::fs::create_dir_all(real.join("share/display00")).unwrap();
        std::fs::write(real.join("share/display00/install-kind"), "local\n").unwrap();
        let link = d.join("usr-local");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let exe = real.canonicalize().unwrap().join("bin/display00");
        let none = PathBuf::from("/nonexistent");
        assert_eq!(
            local_prefix_in(std::slice::from_ref(&link), &none, &exe, &none),
            Some(link.clone())
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn marcador_appimage_no_es_local() {
        assert_eq!(marker_kind("local\n"), Some(InstallKind::Local));
        assert_eq!(marker_kind("appimage\n"), Some(InstallKind::AppImage));
        assert_eq!(marker_kind("otro"), None);
        let d = std::env::temp_dir().join(format!("d00-marker-{}", std::process::id()));
        let p = d.join("share/display00");
        std::fs::create_dir_all(&p).unwrap();
        let exe = d.join("bin/display00");
        let none = PathBuf::from("/nonexistent");
        std::fs::write(p.join("install-kind"), "appimage\n").unwrap();
        assert_eq!(
            local_prefix_in(std::slice::from_ref(&d), &none, &exe, &none),
            None
        );
        std::fs::write(p.join("install-kind"), "local\n").unwrap();
        assert_eq!(
            local_prefix_in(std::slice::from_ref(&d), &none, &exe, &none),
            Some(d.clone())
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn exe_borrado() {
        assert_eq!(
            strip_deleted(Path::new("/usr/bin/display00d (deleted)")),
            PathBuf::from("/usr/bin/display00d")
        );
        assert_eq!(
            strip_deleted(Path::new("/usr/bin/display00d")),
            PathBuf::from("/usr/bin/display00d")
        );
    }

    #[test]
    fn frescura() {
        assert!(is_fresh(1000, 1000 + CHECK_EVERY - 1));
        assert!(!is_fresh(1000, 1000 + CHECK_EVERY));
        // Marca en el futuro (reloj desajustado): no vale.
        assert!(!is_fresh(5000, 1000));
    }

    #[test]
    fn release_completa() {
        let a = |n: &str| Asset {
            name: n.into(),
            browser_download_url: format!("https://x/{n}"),
        };
        let mut r = Release {
            tag_name: "v1.0.0".into(),
            assets: vec![a("SHA256SUMS")],
        };
        assert!(!r.is_complete());
        r.assets.push(a("SHA256SUMS.minisig"));
        assert!(r.is_complete());
    }

    #[test]
    fn bloqueo_exclusivo_y_huerfano() {
        let d = std::env::temp_dir().join(format!("d00-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let l = InstallLock::acquire(&d).unwrap();
        assert!(InstallLock::acquire(&d).is_err());
        drop(l);
        assert!(InstallLock::acquire(&d).is_ok());
        // Bloqueo de un proceso que ya no existe: se recupera.
        std::fs::write(d.join("install.lock"), "4194999").unwrap();
        assert!(InstallLock::acquire(&d).is_ok());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn clave_embebida_valida() {
        assert!(minisign_verify::PublicKey::from_base64(PUBKEY.lines().nth(1).unwrap()).is_ok());
    }
}
