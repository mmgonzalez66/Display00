//! `settings.json` corrupto: al guardar no se pierde lo que había.
//! Fichero propio: los tests de un mismo proceso comparten la carpeta de configuración.
mod common;
use common::isolate_env;
use display00_core::settings::{self, Settings};

/// Regresión: con un `settings.json` roto (una errata al editarlo a mano), un proceso
/// recién arrancado usaba los valores por defecto sin avisar y el primer cambio desde la
/// app lo sobrescribía: se perdían los ajustes del usuario.
#[test]
fn saving_over_a_corrupt_settings_file_keeps_a_copy() {
    isolate_env();
    let cfg = std::path::PathBuf::from(std::env::var_os("XDG_CONFIG_HOME").unwrap());
    assert!(cfg.starts_with(std::env::temp_dir()));
    let dir = cfg.join("display00");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let broken = r#"{"lidMode": true, "lockCommand": "swaylock -f" "#;
    std::fs::write(&file, broken).unwrap();

    let s = Settings::load();
    assert!(!s.lid_mode, "sin caché, valores por defecto");
    // La interfaz puede avisar de que se están usando los valores por defecto.
    assert!(settings::problem().is_some());
    s.save().unwrap();
    assert_eq!(settings::problem(), None);

    let copies: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".corrupt-"))
        .collect();
    assert_eq!(copies.len(), 1, "debe quedar una copia del fichero roto");
    assert_eq!(std::fs::read_to_string(copies[0].path()).unwrap(), broken);
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(
        serde_json::from_str::<serde_json::Value>(&saved).is_ok(),
        "{saved}"
    );

    // Guardar sobre un fichero válido no deja copias.
    Settings::load().save().unwrap();
    let copies = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".corrupt-"))
        .count();
    assert_eq!(copies, 1);

    // Regresión: un fichero que no es UTF-8 (editado en Latin-1) no se copiaba.
    std::thread::sleep(std::time::Duration::from_millis(1100)); // otro nombre de copia
    let latin1 = b"{\"lockCommand\": \"bloqueo \xf1\"}";
    std::fs::write(&file, latin1).unwrap();
    assert!(settings::problem().is_some());
    Settings::load().save().unwrap();
    let kept = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".corrupt-"))
        .any(|e| std::fs::read(e.path()).unwrap() == latin1);
    assert!(kept, "debe quedar una copia del fichero que no es UTF-8");
}
