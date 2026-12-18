//! `service::enable` con systemd, contra un `systemctl` de mentira que anota las órdenes y
//! recuerda si la unidad está activada y en marcha. Fichero propio (proceso aparte):
//! `has_systemd` se calcula una vez por proceso, y aquí debe ver este `systemctl`.
//!
//! Los otros dos modos no se prueban aquí: el gestionado necesita una unidad del paquete
//! en las carpetas del sistema (`/usr/lib/systemd/user`...), y el modo sin systemd, al
//! cambiar el binario, termina todos los `display00d` del usuario (incluido el de verdad).
mod common;
use common::isolate_env;
use display00_core::service;
use std::path::{Path, PathBuf};

struct FakeSystemd {
    dir: PathBuf,
}

impl FakeSystemd {
    /// `systemctl --user <orden> [unidad]`: `is-enabled` / `is-active` responden según lo
    /// que hayan hecho `enable` y `restart`/`start`; el resto solo se anota.
    fn install() -> Self {
        isolate_env();
        let dir = PathBuf::from(std::env::var_os("HOME").unwrap()).join("fake-systemd");
        assert!(dir.starts_with(std::env::temp_dir()), "{}", dir.display());
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let script = format!(
            r#"#!/bin/sh
d='{}'
[ "$1" = --user ] && shift
printf '%s\n' "$*" >> "$d/log"
case "$1" in
    is-enabled|is-active) [ -e "$d/$1" ] || exit 3; echo yes ;;
    enable) touch "$d/is-enabled"; [ "$2" = --now ] && touch "$d/is-active" ;;
    restart|start) touch "$d/is-active" ;;
    stop) rm -f "$d/is-active" ;;
    disable) rm -f "$d/is-enabled" ;;
esac
exit 0
"#,
            dir.display()
        );
        let p = bin.join("systemctl");
        std::fs::write(&p, script).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
        // SAFETY: único test del proceso; nadie más lee el entorno a la vez.
        unsafe { std::env::set_var("PATH", path) };
        Self { dir }
    }

    /// Órdenes (sin las consultas `is-*`) desde la última llamada.
    fn actions(&self) -> Vec<String> {
        let log = self.dir.join("log");
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        let _ = std::fs::remove_file(&log);
        text.lines()
            .filter(|l| !l.starts_with("is-") && *l != "show-environment")
            .map(String::from)
            .collect()
    }

    fn stop(&self) {
        let _ = std::fs::remove_file(self.dir.join("is-active"));
    }
}

fn daemon_binary(dir: &Path, content: &str) -> PathBuf {
    let p = dir.join("display00d");
    std::fs::write(&p, content).unwrap();
    p
}

/// Activar una opción vuelve a llamar a `enable`: si nada cambió no debe reiniciar el
/// daemon (soltaría el inhibidor de la tapa y perdería su estado), y `daemon-reload` solo
/// cuando cambia la unidad.
#[test]
fn systemd_enable_restarts_only_when_something_changed() {
    let sd = FakeSystemd::install();
    if service::packaged_unit().is_some() {
        eprintln!(
            "omitido: hay una unidad display00d del paquete en este equipo (modo gestionado)"
        );
        return;
    }
    let src_dir = sd.dir.join("compilado");
    std::fs::create_dir_all(&src_dir).unwrap();
    let src = daemon_binary(&src_dir, "#!/bin/sh\n# v1\n");
    let unit = PathBuf::from(std::env::var_os("XDG_CONFIG_HOME").unwrap())
        .join("systemd/user/display00d.service");
    let restart = "restart display00d.service".to_string();
    let enable = "enable display00d.service".to_string();
    let reload = "daemon-reload".to_string();

    // Primera vez: instala el binario y la unidad, recarga, activa y arranca.
    service::enable(Some(&src)).unwrap();
    assert!(service::has_systemd());
    assert_eq!(
        sd.actions(),
        [reload.clone(), enable.clone(), restart.clone()]
    );
    let installed = service::installed_binary();
    assert_eq!(
        std::fs::read_to_string(&installed).unwrap(),
        "#!/bin/sh\n# v1\n"
    );
    let unit_text = std::fs::read_to_string(&unit).unwrap();
    assert!(
        unit_text.contains(&format!("ExecStart={}", installed.display())),
        "{unit_text}"
    );

    // Todo al día y en marcha: nada.
    service::enable(Some(&src)).unwrap();
    service::sync(Some(&src)).unwrap();
    assert_eq!(sd.actions(), Vec::<String>::new());

    // Binario nuevo: se reinicia, sin recargar el gestor (la unidad es la misma).
    let src = daemon_binary(&src_dir, "#!/bin/sh\n# v2\n");
    service::enable(Some(&src)).unwrap();
    assert_eq!(sd.actions(), [enable.clone(), restart.clone()]);
    assert_eq!(
        std::fs::read_to_string(&installed).unwrap(),
        "#!/bin/sh\n# v2\n"
    );

    // Parado (lo paró el usuario o murió): se arranca.
    sd.stop();
    service::enable(Some(&src)).unwrap();
    assert_eq!(sd.actions(), [enable.clone(), restart.clone()]);

    // Unidad cambiada a mano: se reescribe y se recarga.
    std::fs::write(&unit, "[Unit]\nDescription=otra\n").unwrap();
    service::enable(Some(&src)).unwrap();
    assert_eq!(sd.actions(), [reload, enable, restart]);
    assert_eq!(std::fs::read_to_string(&unit).unwrap(), unit_text);
}
