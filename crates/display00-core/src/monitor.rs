use serde::{Deserialize, Serialize};

/// Monitor tal como lo describe Hyprland (`j/monitors all`), con los campos que usamos.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Monitor {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    #[serde(default, deserialize_with = "lenient_string")]
    pub description: String,
    #[serde(default, deserialize_with = "lenient_string")]
    pub make: String,
    #[serde(default, deserialize_with = "lenient_string")]
    pub model: String,
    #[serde(default, deserialize_with = "lenient_string")]
    pub serial: String,
    pub width: u32,
    pub height: u32,
    pub refresh_rate: f64,
    #[serde(default)]
    pub x: i32,
    #[serde(default)]
    pub y: i32,
    #[serde(default = "one")]
    pub scale: f64,
    #[serde(default)]
    pub transform: u8,
    #[serde(default)]
    pub focused: bool,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default = "yes")]
    pub dpms_status: bool,
    #[serde(default, deserialize_with = "lenient_bool")]
    pub vrr: bool,
    #[serde(default)]
    pub available_modes: Vec<String>,
    #[serde(default, deserialize_with = "lenient_string")]
    pub mirror_of: String,
    /// Pantalla que duplica (nombre del conector, p. ej. `eDP-1`). Hyprland informa del
    /// origen por id en `mirrorOf`; `ipc` lo traduce a nombre.
    #[serde(default)]
    pub mirror: Option<String>,
    /// Otro monitor conectado tiene exactamente la misma descripción (modelos idénticos
    /// sin nº de serie): `desc:` los casaría a los dos, así que se usa el conector.
    /// Lo rellena `ipc` al leer la lista.
    #[serde(skip)]
    pub dup_desc: bool,
    /// Se puede generar un modeline CVT-RB nuevo para este monitor (ver `modes`). Solo lo
    /// activa la app para un modo que el usuario acaba de elegir, que se revierte solo si
    /// no lo confirma: algunas teles y proyectores no muestran imagen con un modeline.
    /// Los caminos automáticos (daemon, recargas) solo regeneran uno que ya esté en uso.
    #[serde(skip)]
    pub modeline_ok: bool,
}

fn yes() -> bool {
    true
}

fn one() -> f64 {
    1.0
}

/// Cadena que acepta `null` y números (p. ej. `mirrorOf` como id numérico).
fn lenient_string<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) => s,
        serde_json::Value::Null => String::new(),
        v => v.to_string(),
    })
}

/// Booleano que acepta `null` y números (versiones que informan `vrr` como 0/1/2).
fn lenient_bool<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::Bool(b) => b,
        serde_json::Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        _ => false,
    })
}

impl Monitor {
    /// Pantalla integrada del portátil (eDP, LVDS o DSI).
    pub fn is_internal(&self) -> bool {
        ["eDP", "LVDS", "DSI"]
            .iter()
            .any(|p| self.name.starts_with(p))
    }

    /// Salidas virtuales (headless, fallback, escritorio remoto...): no tienen conector
    /// físico en `/sys/class/drm`.
    pub fn is_virtual(&self) -> bool {
        self.name.starts_with("HEADLESS")
            || self.name.starts_with("FALLBACK")
            // En los tests no se consulta el hardware de la máquina.
            || (!cfg!(test) && !connector_exists(&self.name))
    }

    /// Identificador estable para reglas de monitor (como nwg-displays): `desc:<descripción>`.
    pub fn output_id(&self) -> String {
        // Las reglas clásicas separan por comas (y `--batch` por `;`; `#` abre un
        // comentario): una descripción con ellos no se puede expresar, así que se usa el
        // nombre del conector (igual si dos monitores comparten descripción: una regla
        // `desc:` se aplicaría a ambos).
        if self.description.is_empty()
            || self.dup_desc
            || self.description.contains([',', ';', '#'])
            || self.description.contains(char::is_control)
            || self.description.trim() != self.description
        {
            self.name.clone()
        } else {
            format!("desc:{}", self.description)
        }
    }

    pub fn mode(&self) -> String {
        format!("{}x{}@{:.2}", self.width, self.height, self.refresh_rate)
    }

    /// Escala que Hyprland acepta: finita y mayor que 0.
    pub fn scale_ok(scale: f64) -> bool {
        scale.is_finite() && scale > 0.0
    }

    /// Refresco que se puede pedir: finito y mayor que 0. Con 0 (o negativo) no se pide
    /// ninguno: Hyprland elige el modo (`preferred`, ver `modes::output_mode`).
    pub fn refresh_ok(hz: f64) -> bool {
        hz.is_finite() && hz > 0.0
    }

    /// Rotación de Hyprland (`transform`): 0-7.
    pub fn transform_ok(transform: u8) -> bool {
        transform <= 7
    }

    /// Valores numéricos que irían a la regla de una pantalla activa: escala, rotación y
    /// refresco (uno no finito saldría como `@inf` o `@NaN`). Son las mismas reglas que
    /// usa el planificador al recuperar lo recordado ([`Self::scale_ok`]...).
    pub fn check_numeric(&self) -> Result<(), String> {
        if self.disabled {
            return Ok(());
        }
        let name = &self.name;
        if !Self::scale_ok(self.scale) {
            return Err(format!("Escala no válida en {name}: {}", self.scale));
        }
        if !Self::transform_ok(self.transform) {
            return Err(format!("Rotación no válida en {name}: {}", self.transform));
        }
        if !self.refresh_rate.is_finite() {
            return Err(format!(
                "Refresco no válido en {name}: {}",
                self.refresh_rate
            ));
        }
        Ok(())
    }
}

/// Marca `dup_desc` en los monitores cuya descripción comparte otro de la lista (ver
/// [`Monitor::output_id`]). Solo añade la marca: una lista parcial no debe quitársela a un
/// monitor que la recibió de `ipc::monitors` con la lista completa.
pub fn mark_twins(list: &mut [Monitor]) {
    let descs: Vec<String> = list.iter().map(|m| m.description.clone()).collect();
    for m in list.iter_mut() {
        m.dup_desc |=
            !m.description.is_empty() && descs.iter().filter(|d| **d == m.description).count() > 1;
    }
}

/// Nº de serie numérico del EDID del conector (bytes 12-15), si lo tiene (no 0). Sirve
/// para distinguir monitores idénticos cuya descripción no lleva nº de serie.
pub fn edid_serial(name: &str) -> Option<u32> {
    // En los tests no se consulta el hardware de la máquina.
    if cfg!(test) || std::env::var_os("DISPLAY00_ASSUME_CONNECTORS").is_some() {
        return None;
    }
    let dir = std::fs::read_dir("/sys/class/drm").ok()?;
    dir.flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .and_then(|f| f.split_once('-'))
                .is_some_and(|(card, conn)| card.starts_with("card") && conn == name)
        })
        .find_map(|e| serial_from_edid(&std::fs::read(e.path().join("edid")).ok()?))
}

/// Nº de serie de la cabecera EDID (little-endian en los bytes 12-15); 0 es "sin serie".
pub(crate) fn serial_from_edid(edid: &[u8]) -> Option<u32> {
    const HEADER: [u8; 8] = [0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0];
    if edid.len() < 128 || edid[..8] != HEADER {
        return None;
    }
    let serial = u32::from_le_bytes(edid[12..16].try_into().ok()?);
    (serial != 0).then_some(serial)
}

/// ¿Existe un conector DRM físico con este nombre (`/sys/class/drm/cardN-<nombre>`)?
/// Si no se puede leer sysfs, se asume que sí (mejor no ignorar un monitor real).
fn connector_exists(name: &str) -> bool {
    // Solo para tests de integración: no consultar el hardware de la máquina.
    if std::env::var_os("DISPLAY00_ASSUME_CONNECTORS").is_some() {
        return true;
    }
    let Ok(dir) = std::fs::read_dir("/sys/class/drm") else {
        return true;
    };
    dir.flatten().any(|e| {
        e.file_name()
            .to_str()
            .and_then(|f| f.split_once('-'))
            .is_some_and(|(card, conn)| card.starts_with("card") && conn == name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serie_del_edid() {
        let mut edid = vec![0u8; 128];
        edid[..8].copy_from_slice(&[0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0]);
        assert_eq!(serial_from_edid(&edid), None); // serie 0: sin serie
        edid[12..16].copy_from_slice(&0x0102_0304u32.to_le_bytes());
        assert_eq!(serial_from_edid(&edid), Some(0x0102_0304));
        assert_eq!(serial_from_edid(&edid[..100]), None);
        edid[0] = 1;
        assert_eq!(serial_from_edid(&edid), None);
    }

    fn active(scale: f64, transform: u8, hz: f64) -> Monitor {
        let mut m: Monitor = serde_json::from_value(serde_json::json!({
            "name": "DP-1", "width": 1920, "height": 1080, "refreshRate": 60.0
        }))
        .unwrap();
        (m.scale, m.transform, m.refresh_rate) = (scale, transform, hz);
        m
    }

    #[test]
    fn comprobacion_numerica() {
        assert_eq!(active(1.25, 7, 59.94).check_numeric(), Ok(()));
        // Sin refresco (0): Hyprland elige el modo («preferred»).
        assert_eq!(active(1.0, 0, 0.0).check_numeric(), Ok(()));
        for bad in [
            active(0.0, 0, 60.0),
            active(-1.0, 0, 60.0),
            active(f64::NAN, 0, 60.0),
            active(f64::INFINITY, 0, 60.0),
            active(1.0, 8, 60.0),
            active(1.0, 0, f64::NAN),
            active(1.0, 0, f64::INFINITY),
        ] {
            let e = bad.check_numeric().unwrap_err();
            assert!(e.contains("DP-1"), "{e}");
        }
        // Una pantalla desactivada no lleva modo ni escala en la regla.
        let mut off = active(f64::NAN, 9, f64::NAN);
        off.disabled = true;
        assert_eq!(off.check_numeric(), Ok(()));
    }

    #[test]
    fn json_tolerante() {
        let m: Monitor = serde_json::from_value(serde_json::json!({
            "id": 1, "name": "DP-1", "description": null, "width": 1, "height": 1,
            "refreshRate": 60.0, "x": 0, "y": 0, "scale": 1.0, "vrr": 1,
            "mirrorOf": 0, "campoNuevo": [1, 2]
        }))
        .unwrap();
        assert!(m.vrr);
        assert_eq!((m.description.as_str(), m.mirror_of.as_str()), ("", "0"));
    }
}
