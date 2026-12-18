//! Contrato entre el backend y los tipos de la interfaz (`src/lib/types.ts`), sin
//! dependencias de generación de tipos: este test escribe en `src/lib/contract.ts` muestras
//! reales de lo que devuelve cada comando (una por variante de cada enum, y con los campos
//! opcionales a `null` y con valor), cada una con `satisfies <Tipo>`. `tsc` (`pnpm build`)
//! comprueba que encajan: falla si falta un campo, sobra uno o un valor no cabe en su tipo.
//!
//! El test falla si el fichero no coincide con lo que genera: tras cambiar un DTO,
//! `DISPLAY00_UPDATE_CONTRACT=1 cargo test -p display00 contract` lo regenera.

use super::*;
use display00_core::takeover::{Conflict, ConflictKind};
use display00_core::update::InstallKind;
use serde_json::{Value, json};

const FILE: &str = "../src/lib/contract.ts";

/// Campos que el backend envía y la interfaz no declara a propósito: `(tipo, campo)`.
const NOT_IN_TS: &[(&str, &str)] = &[
    // Valor crudo de Hyprland, ya traducido a `mirror`.
    ("Monitor", "mirrorOf"),
];

fn flavors() -> Vec<Flavor> {
    let all = vec![Flavor::Lua, Flavor::Classic];
    // Una variante nueva no compila aquí hasta que se añade a la lista.
    all.iter().for_each(|f| match f {
        Flavor::Lua | Flavor::Classic => {}
    });
    all
}

fn lids() -> Vec<Option<lid::Lid>> {
    let all = vec![Some(lid::Lid::Open), Some(lid::Lid::Closed), None];
    all.iter().flatten().for_each(|l| match l {
        lid::Lid::Open | lid::Lid::Closed => {}
    });
    all
}

fn install_kinds() -> Vec<InstallKind> {
    use InstallKind::*;
    let all = vec![Deb, Rpm, AppImage, Local, Pacman, Nix, NixSelf, Dev];
    all.iter().for_each(|k| match k {
        Deb | Rpm | AppImage | Local | Pacman | Nix | NixSelf | Dev => {}
    });
    all
}

fn conflict_kinds() -> Vec<ConflictKind> {
    use ConflictKind::*;
    let all = vec![MonitorRule, MonitorV2Block, LuaMonitor, SourceMonitors];
    all.iter().for_each(|k| match k {
        MonitorRule | MonitorV2Block | LuaMonitor | SourceMonitors => {}
    });
    all
}

fn monitors() -> Vec<Monitor> {
    let mut lap: Monitor = serde_json::from_value(json!({
        "id": 0, "name": "eDP-1", "description": "BOE 0x0BCA", "make": "BOE",
        "model": "0x0BCA", "serial": "", "width": 1920, "height": 1200,
        "refreshRate": 60.001, "x": 0, "y": 0, "scale": 1.25, "transform": 0,
        "focused": true, "disabled": false, "dpmsStatus": true, "vrr": false,
        "availableModes": ["1920x1200@60.00Hz", "1920x1200@48.00Hz"], "mirrorOf": "none"
    }))
    .unwrap();
    let mut ext = lap.clone();
    (ext.id, ext.name, ext.transform, ext.focused, ext.vrr) = (1, "DP-1".into(), 1, false, true);
    lap.mirror = None;
    ext.mirror = Some("eDP-1".into());
    vec![lap, ext]
}

fn update_statuses() -> Vec<UpdateStatus> {
    install_kinds()
        .into_iter()
        .enumerate()
        .map(|(i, kind)| {
            let some = i % 2 == 0;
            UpdateStatus {
                current: "0.6.1".into(),
                latest: some.then(|| "0.7.0".into()),
                available: some,
                kind,
                automatic: !some,
                instructions: some.then(|| "sudo pacman -Syu display00".into()),
                last_check: some.then_some(1_796_911_838),
                error: some.then(|| "sin conexión".into()),
            }
        })
        .collect()
}

fn system_infos() -> Vec<SystemInfo> {
    let modes = [
        service::Mode::Managed,
        service::Mode::Systemd,
        service::Mode::Autostart,
    ];
    // Una variante nueva no compila aquí hasta que se añade a la lista.
    modes.iter().for_each(|m| match m {
        service::Mode::Managed | service::Mode::Systemd | service::Mode::Autostart => {}
    });
    let flavors = flavors();
    modes
        .into_iter()
        .enumerate()
        .map(|(i, service_mode)| {
            let flavor = flavors[i % flavors.len()];
            let some = i % 2 == 0;
            SystemInfo {
                flavor,
                hyprland_version: "0.55.0".into(),
                include: config::IncludeStatus {
                    flavor,
                    file: "/home/u/.config/hypr/monitors.lua".into(),
                    main: "/home/u/.config/hypr/hyprland.lua".into(),
                    included: some,
                    writable: !some,
                    line: "require(\"monitors\")".into(),
                },
                lid_available: some,
                service_mode,
                lock_command: "loginctl lock-session".into(),
                hyprland_running: some,
                first_run: !some,
                daemon_running: !some,
                daemon_error: some.then(|| "no se encontró display00d".into()),
                hyprland_autostart: some,
                settings_error: some.then(|| "JSON no válido".into()),
            }
        })
        .collect()
}

fn v(x: impl Serialize) -> Value {
    serde_json::to_value(x).unwrap()
}

/// `(nombre, tipo TS, muestras)` de cada respuesta de los comandos.
fn samples() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("monitors", "Monitor[]", v(monitors())),
        (
            "lidStatus",
            "LidStatus[]",
            v(lids()
                .into_iter()
                .map(|lid| LidStatus {
                    internal: lid.map(|_| "eDP-1".into()),
                    lid,
                    enabled: lid.is_some(),
                    active: lid == Some(lid::Lid::Closed),
                    conflict: lid.is_none(),
                })
                .collect::<Vec<_>>()),
        ),
        (
            "configPreview",
            "ConfigPreview",
            v(ConfigPreview {
                lua: "hl.monitor({ output = \"eDP-1\" })\n".into(),
                conf: "monitor=eDP-1,preferred,auto,1\n".into(),
            }),
        ),
        ("settings", "Settings", v(Settings::default())),
        ("updateStatus", "UpdateStatus[]", v(update_statuses())),
        (
            "knownMonitors",
            "KnownMonitor[]",
            v([true, false].map(|connected| KnownMonitor {
                id: "Dell Inc. DELL U2720Q ABC123".into(),
                conf: profiles::MonitorConf {
                    width: 3840,
                    height: 2160,
                    refresh: 59.997,
                    scale: 1.5,
                    transform: 0,
                    vrr: false,
                },
                position: connected.then_some(profiles::Position { x: 1920, y: -120 }),
                connected,
                profiles: 2,
            })),
        ),
        ("systemInfo", "SystemInfo[]", v(system_infos())),
        (
            "conflicts",
            "Conflict[]",
            v(conflict_kinds()
                .into_iter()
                .map(|kind| Conflict {
                    file: "/home/u/.config/hypr/hyprland.conf".into(),
                    start_line: 3,
                    end_line: 5,
                    text: "monitor=DP-1,preferred,auto,1".into(),
                    kind,
                })
                .collect::<Vec<_>>()),
        ),
        (
            "takeoverReport",
            "TakeoverReport[]",
            v([true, false].map(|ok| TakeoverReport {
                disabled: 2,
                files: vec!["/home/u/.config/hypr/hyprland.conf".into()],
                backups: vec!["/home/u/.config/hypr/hyprland.conf.bak".into()],
                include_added: ok,
                monitors_file: "/home/u/.config/hypr/monitors.conf".into(),
                auto_configure: ok,
                warning: (!ok).then(|| "No se pudo activar la autoconfiguración.".into()),
            })),
        ),
        (
            "applyStarted",
            "ApplyStarted",
            v(ApplyStarted {
                revert_in: REVERT_SECS,
            }),
        ),
    ]
}

/// Quita de las muestras de `ty` (o de sus listas) los campos de [`NOT_IN_TS`].
fn strip(ty: &str, value: &mut Value) {
    let base = ty.trim_end_matches("[]");
    let items: Vec<&mut Value> = match value {
        Value::Array(a) => a.iter_mut().collect(),
        v => vec![v],
    };
    for item in items {
        if let Value::Object(o) = item {
            for (_, field) in NOT_IN_TS.iter().filter(|(t, _)| *t == base) {
                assert!(o.remove(*field).is_some(), "{base}.{field} ya no existe");
            }
        }
    }
}

fn render() -> String {
    let samples = samples();
    let mut types: Vec<&str> = samples
        .iter()
        .map(|(_, ty, _)| ty.trim_end_matches("[]"))
        .collect();
    types.sort_unstable();
    types.dedup();
    let mut out = String::from(
        "// Generado por `cargo test -p display00 contract` (src-tauri/src/contract.rs): no lo\n\
         // edites a mano. Muestras de lo que devuelven los comandos del backend; `tsc` comprueba\n\
         // que encajan en los tipos de types.ts.\n",
    );
    out += &format!("import type {{ {} }} from \"./types\";\n", types.join(", "));
    for (name, ty, mut value) in samples {
        strip(ty, &mut value);
        let json = serde_json::to_string_pretty(&value).unwrap();
        out += &format!("\nexport const {name} = {json} satisfies {ty};\n");
    }
    out
}

#[test]
fn el_contrato_de_tipos_esta_al_dia() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(FILE);
    let want = render();
    if std::env::var_os("DISPLAY00_UPDATE_CONTRACT").is_some() {
        // En el CI regenerarlo haría que este test no fallara nunca.
        assert!(
            std::env::var_os("CI").is_none(),
            "DISPLAY00_UPDATE_CONTRACT no se usa en el CI"
        );
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        have == want,
        "src/lib/contract.ts no corresponde a los DTO del backend: regenéralo con \
         `DISPLAY00_UPDATE_CONTRACT=1 cargo test -p display00 contract` y pasa `pnpm build`"
    );
}
