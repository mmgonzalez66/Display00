//! Modos "de PC" en HDMI: evita que la gráfica cambie el rango de color.
//!
//! Por HDMI, los modos que coinciden con un formato de televisión (CTA-861: 1080p a
//! 60/120 Hz exactos, 720p, 4K a 60 Hz…) se envían con rango de color limitado
//! (16-235). Muchos monitores lo muestran como rango completo y el negro se ve gris
//! y lavado; con el modo equivalente "de PC" (p. ej. 119,98 Hz en vez de 120,00) el
//! color es correcto. Por eso, al aplicar un modo en HDMI:
//!
//! 1. si es de televisión y el monitor ofrece uno equivalente de PC (±0,6 Hz), se usa;
//! 2. si no hay equivalente, se genera un modeline CVT con borrado reducido, que no es
//!    un formato de televisión y se envía siempre con rango completo. Solo cuando el
//!    usuario elige el modo en la app (`Monitor::modeline_ok`, con reversión a los 15 s)
//!    o si ya hay uno en uso: algunas teles y proyectores rechazan los modelines y se
//!    quedarían sin señal, así que los caminos automáticos nunca crean uno nuevo.

use crate::monitor::Monitor;

/// Resoluciones con formatos de televisión (CTA-861).
const TV_RESOLUTIONS: &[(u32, u32)] = &[
    (640, 480),
    (720, 480),
    (720, 576),
    (1280, 720),
    (1680, 720),
    (1920, 1080),
    (2560, 1080),
    (3840, 2160),
    (4096, 2160),
    (5120, 2160),
    (7680, 4320),
];

/// Frecuencias de televisión (y sus variantes NTSC ×1000/1001).
const TV_RATES: &[f64] = &[
    24.0, 25.0, 30.0, 48.0, 50.0, 60.0, 100.0, 120.0, 144.0, 200.0, 240.0,
];

fn is_tv_rate(hz: f64) -> bool {
    TV_RATES
        .iter()
        .any(|&r| (hz - r).abs() < 0.01 || (hz - r * 1000.0 / 1001.0).abs() < 0.01)
}

/// ¿Es un formato de televisión (se enviaría con rango limitado por HDMI)?
pub fn is_tv_mode(w: u32, h: u32, hz: f64) -> bool {
    TV_RESOLUTIONS.contains(&(w, h)) && is_tv_rate(hz)
}

pub(crate) fn parse_mode(s: &str) -> Option<(u32, u32, f64)> {
    let (res, hz) = s.trim_end_matches("Hz").split_once('@')?;
    let (w, h) = res.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?, hz.parse().ok()?))
}

/// Modeline CVT con borrado reducido (v1), como `cvt -r`. Hyprland: `modeline <...>`.
pub fn cvt_rb_modeline(w: u32, h: u32, hz: f64) -> String {
    const MIN_VBLANK_US: f64 = 460.0;
    const H_BLANK: u32 = 160; // 48 front porch + 32 sync + 80 back porch
    const V_FRONT: u32 = 3;
    const MIN_V_BACK: u32 = 6;
    let v_sync = match (
        w * 9 == h * 16,
        w * 10 == h * 16,
        w * 3 == h * 4,
        w * 4 == h * 5,
    ) {
        (true, ..) => 5,
        (_, true, ..) => 6,
        (_, _, true, _) => 4,
        (.., true) => 7,
        _ => 10,
    };
    let h_period = (1_000_000.0 / hz - MIN_VBLANK_US) / h as f64;
    let vbi = ((MIN_VBLANK_US / h_period).floor() as u32 + 1).max(V_FRONT + v_sync + MIN_V_BACK);
    let total_v = h + vbi;
    let total_h = w + H_BLANK;
    let clock = ((hz * total_v as f64 * total_h as f64 / 1e6) / 0.25).floor() * 0.25;
    format!(
        "modeline {clock:.2} {w} {} {} {total_h} {h} {} {} {total_v} +hsync -vsync",
        w + 48,
        w + 80,
        h + V_FRONT,
        h + V_FRONT + v_sync,
    )
}

/// Lee un modeline: (ancho, alto, Hz).
pub fn parse_modeline(s: &str) -> Option<(u32, u32, f64)> {
    let f: Vec<&str> = s.strip_prefix("modeline")?.split_whitespace().collect();
    let num = |i: usize| f.get(i)?.parse::<f64>().ok();
    let (clock, w, htotal, h, vtotal) = (num(0)?, num(1)?, num(4)?, num(5)?, num(8)?);
    let hz = clock * 1e6 / (htotal * vtotal);
    hz.is_finite().then_some((w as u32, h as u32, hz))
}

/// Modo que se escribe en la regla de Hyprland para este monitor.
pub fn output_mode(m: &Monitor) -> String {
    // Sin modo (monitor desactivado o recién conectado): que Hyprland elija.
    if m.width == 0 || m.height == 0 || m.refresh_rate <= 0.0 || m.refresh_rate.is_nan() {
        return "preferred".into();
    }
    let (w, h, mut hz) = (m.width, m.height, m.refresh_rate);
    if !m.name.starts_with("HDMI") {
        return m.mode();
    }
    // Un modeline propio (p. ej. el CVT-RB de 60 Hz) se informa con un refresco que no
    // está en la lista de modos (~59,7): se vuelve a su frecuencia de televisión
    // nominal para regenerar el mismo modeline en vez de pedir un modo inexistente.
    let listed = m
        .available_modes
        .iter()
        .filter_map(|s| parse_mode(s))
        .any(|(mw, mh, mhz)| mw == w && mh == h && (mhz - hz).abs() < 0.015);
    if !listed
        && !m.available_modes.is_empty()
        && let Some(&r) = TV_RATES.iter().find(|&&r| (hz - r).abs() < 0.5)
    {
        hz = r;
    }
    if !is_tv_mode(w, h, hz) {
        return m.mode();
    }
    let pc = m
        .available_modes
        .iter()
        .filter_map(|s| parse_mode(s))
        .filter(|&(mw, mh, mhz)| mw == w && mh == h && (mhz - hz).abs() < 0.6)
        .filter(|&(mw, mh, mhz)| !is_tv_mode(mw, mh, mhz))
        .min_by(|a, b| (a.2 - hz).abs().total_cmp(&(b.2 - hz).abs()));
    if let Some((_, _, pc_hz)) = pc {
        return format!("{w}x{h}@{pc_hz:.2}");
    }
    let modeline = cvt_rb_modeline(w, h, hz);
    // Ya en uso: Hyprland informa un refresco que no está en la lista (~59,72) o el
    // exacto del CVT (59,934 para 60 Hz, a solo 0,006 del 59,94 anunciado).
    let running = (!listed && !m.available_modes.is_empty())
        || parse_modeline(&modeline).is_some_and(|(_, _, c)| (c - m.refresh_rate).abs() < 0.003);
    if m.modeline_ok || running {
        modeline
    } else {
        // Modo de televisión anunciado por el monitor: se usa tal cual.
        m.mode()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hdmi(name: &str, hz: f64) -> Monitor {
        serde_json::from_value(serde_json::json!({
            "id": 1, "name": name, "description": "AOC 25G3ZM X", "make": "AOC",
            "model": "25G3ZM", "serial": "X", "width": 1920, "height": 1080,
            "refreshRate": hz, "x": 0, "y": 0, "scale": 1.0, "transform": 0,
            "focused": true, "disabled": false, "vrr": false, "mirrorOf": "none",
            "availableModes": ["1920x1080@60.00Hz", "1920x1080@120.00Hz", "1920x1080@119.88Hz",
                "1920x1080@119.98Hz", "1920x1080@59.94Hz", "1920x1080@50.00Hz", "1280x1024@75.03Hz"]
        }))
        .unwrap()
    }

    #[test]
    fn tv_modes() {
        assert!(is_tv_mode(1920, 1080, 120.0));
        assert!(is_tv_mode(1920, 1080, 119.88));
        assert!(is_tv_mode(1920, 1080, 59.94));
        assert!(!is_tv_mode(1920, 1080, 119.98));
        assert!(!is_tv_mode(2560, 1440, 60.0));
        assert!(!is_tv_mode(1920, 1080, 165.0));
    }

    #[test]
    fn hdmi_prefers_pc_equivalent() {
        assert_eq!(output_mode(&hdmi("HDMI-A-1", 120.0)), "1920x1080@119.98");
        assert_eq!(output_mode(&hdmi("HDMI-A-1", 119.98)), "1920x1080@119.98");
        // Sin equivalente de PC, elegido en la app: modeline CVT-RB (el mismo que
        // `cvt -r 1920 1080 60`).
        let mut chosen = hdmi("HDMI-A-1", 60.0);
        chosen.modeline_ok = true;
        assert_eq!(
            output_mode(&chosen),
            "modeline 138.50 1920 1968 2000 2080 1080 1083 1088 1111 +hsync -vsync"
        );
        // En un camino automático no se crea: el modo de televisión anunciado tal cual.
        assert_eq!(output_mode(&hdmi("HDMI-A-1", 60.0)), "1920x1080@60.00");
        // Otros modos y conectores no se tocan.
        assert_eq!(output_mode(&hdmi("DP-1", 120.0)), "1920x1080@120.00");
        let mut sxga = hdmi("HDMI-A-1", 75.03);
        (sxga.width, sxga.height) = (1280, 1024);
        assert_eq!(output_mode(&sxga), "1280x1024@75.03");
    }

    #[test]
    fn modeline_informado_con_refresco_aproximado_se_regenera() {
        // Hyprland informa ~59,72 Hz tras aplicar el modeline de 60: no debe escribirse
        // "1920x1080@59.72", que no existe.
        assert_eq!(
            output_mode(&hdmi("HDMI-A-1", 59.72)),
            "modeline 138.50 1920 1968 2000 2080 1080 1083 1088 1111 +hsync -vsync"
        );
        // Un modo listado no se toca.
        assert_eq!(output_mode(&hdmi("HDMI-A-1", 119.98)), "1920x1080@119.98");
    }

    #[test]
    fn cvt_matches_edid_timing() {
        // El DTD "de PC" del AOC a 119,98 Hz es exactamente CVT-RB a 120 Hz.
        assert_eq!(
            cvt_rb_modeline(1920, 1080, 120.0),
            "modeline 285.50 1920 1968 2000 2080 1080 1083 1088 1144 +hsync -vsync"
        );
        let (w, h, hz) = parse_modeline(&cvt_rb_modeline(1920, 1080, 60.0)).unwrap();
        assert_eq!((w, h), (1920, 1080));
        assert!((hz - 59.93).abs() < 0.01, "{hz}");
    }
}
