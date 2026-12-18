//! Ajustes de Display00 (`~/.config/display00/settings.json`), compartidos entre la app
//! y el daemon. El daemon los relee cuando los necesita, así que los cambios se aplican
//! sin reiniciarlo.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::SystemTime;

type Stamp = Option<(SystemTime, u64)>;

/// Última versión leída, con la marca (mtime, tamaño) del fichero del que salió.
static CACHE: Mutex<Option<(Stamp, Settings)>> = Mutex::new(None);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Modo tapa: desactivar la pantalla interna al cerrar la tapa con un externo.
    pub lid_mode: bool,
    /// Recordar la configuración de cada monitor y aplicar la mejor a los nuevos.
    pub auto_configure: bool,
    /// Bloquear la sesión al cerrar la tapa sin monitor externo (o si este desaparece
    /// con la tapa cerrada).
    pub lock_on_lid_close: bool,
    /// Comando de bloqueo (se ejecuta con `sh -c`).
    pub lock_command: String,
    /// Actualizarse automáticamente a las versiones nuevas.
    pub auto_update: bool,
    /// Claves desconocidas (de una versión más nueva): se conservan al guardar.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lid_mode: false,
            auto_configure: true,
            lock_on_lid_close: true,
            lock_command: "loginctl lock-session".into(),
            auto_update: true,
            extra: serde_json::Map::new(),
        }
    }
}

fn path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_default();
    base.join("display00").join("settings.json")
}

impl Settings {
    /// ¿Existe ya el fichero de ajustes? (si no, es la primera ejecución)
    pub fn exists() -> bool {
        path().exists()
    }

    /// El daemon siempre está activo (en reposo es casi gratis si no hay nada que hacer).
    pub fn needs_daemon(&self) -> bool {
        true
    }

    /// Lee los ajustes. Solo se vuelve a leer y parsear el fichero si ha cambiado
    /// (mtime/tamaño). Si está corrupto o a medio escribir, se conserva el último valor
    /// bueno (así un fichero roto no desactiva funciones por sorpresa).
    pub fn load() -> Self {
        let p = path();
        let stamp: Stamp = std::fs::metadata(&p)
            .ok()
            .and_then(|m| Some((m.modified().ok()?, m.len())));
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((s, v)) = cache.as_ref()
            && *s == stamp
        {
            return v.clone();
        }
        let parsed: Option<Self> = read(&p).unwrap_or_else(|e| {
            crate::clamshell::log(&e);
            None
        });
        let parsed = parsed.map(Self::normalized);
        let value = match (parsed, stamp) {
            (Some(v), _) => v,
            (None, Some(_)) => cache.as_ref().map(|(_, v)| v.clone()).unwrap_or_default(),
            (None, None) => Self::default(),
        };
        *cache = Some((stamp, value.clone()));
        value
    }

    /// Un comando de bloqueo vacío vuelve al valor por defecto.
    fn normalized(mut self) -> Self {
        if self.lock_command.trim().is_empty() {
            self.lock_command = Self::default().lock_command;
        }
        self
    }

    pub fn save(&self) -> Result<(), String> {
        let p = path();
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        // Si es un enlace (dotfiles), se escribe el destino: `rename` sustituiría el enlace.
        let p = std::fs::canonicalize(&p).unwrap_or(p);
        keep_corrupt(&p)?;
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        // Nombre temporal propio: la app y el daemon pueden guardar a la vez.
        let tmp = p.with_extension(format!("json.{}.new", std::process::id()));
        crate::config::write_synced(&tmp, json.as_bytes())
            .and_then(|()| std::fs::rename(&tmp, p))
            .map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                e.to_string()
            })
    }
}

/// `settings.json` tal como está en disco: `None` si no existe.
fn read(p: &std::path::Path) -> Result<Option<Settings>, String> {
    match std::fs::read(p) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| format!("{} no es válido: {e}", p.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("No se pudo leer {}: {e}", p.display())),
    }
}

/// Por qué no se puede leer `settings.json` (existe pero está ilegible o roto), si es así.
pub fn problem() -> Option<String> {
    read(&path()).err()
}

/// Antes de sobrescribir un `settings.json` que no se puede leer (una errata al editarlo a
/// mano), se guarda una copia junto a él: quien lo lee sin caché usa los valores por
/// defecto y lo que se guarde después los reemplazaría.
fn keep_corrupt(p: &std::path::Path) -> Result<(), String> {
    if read(p).is_ok() {
        return Ok(());
    }
    let ts = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let dest = p.with_extension(format!("json.corrupt-{ts}"));
    std::fs::copy(p, &dest)
        .map_err(|e| format!("No se pudo guardar una copia de {}: {e}", p.display()))?;
    crate::clamshell::log(&format!(
        "{} no era válido; se guarda una copia en {}",
        p.display(),
        dest.display()
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conserva_claves_desconocidas() {
        let s: Settings = serde_json::from_str(r#"{"lidMode":true,"futuro":{"a":1}}"#).unwrap();
        let out = serde_json::to_string(&s).unwrap();
        assert!(out.contains(r#""futuro":{"a":1}"#), "{out}");
        assert!(out.contains(r#""lidMode":true"#));
    }

    #[test]
    fn comando_vacio_vuelve_al_defecto() {
        let s: Settings = serde_json::from_str(r#"{"lockCommand":"  "}"#).unwrap();
        assert_eq!(s.normalized().lock_command, "loginctl lock-session");
    }
}
