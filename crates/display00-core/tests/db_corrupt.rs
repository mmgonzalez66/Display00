//! `monitors.json` corrupto: se aparta sin perderlo y sin romper un enlace de dotfiles.
//! Fichero propio: los tests de un mismo proceso comparten la carpeta de configuración.
mod common;
use common::isolate_env;
use display00_core::profiles::Db;

#[test]
fn corrupt_db_behind_a_symlink_keeps_the_link() {
    isolate_env();
    let cfg = std::path::PathBuf::from(std::env::var_os("XDG_CONFIG_HOME").unwrap());
    assert!(cfg.starts_with(std::env::temp_dir()));
    let dots = cfg.parent().unwrap().join("dotfiles");
    std::fs::create_dir_all(&dots).unwrap();
    std::fs::create_dir_all(cfg.join("display00")).unwrap();
    let target = dots.join("monitors.json");
    let link = cfg.join("display00/monitors.json");
    let _ = std::fs::remove_file(&link);
    std::fs::write(&target, "{ roto").unwrap();
    std::os::unix::fs::symlink(&target, &link).unwrap();

    assert!(Db::load().unwrap().is_none());
    // El enlace sigue y la copia del contenido corrupto está junto al destino.
    assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
    let copies: Vec<_> = std::fs::read_dir(&dots)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".corrupt-"))
        .collect();
    assert_eq!(copies.len(), 1);
    assert_eq!(std::fs::read_to_string(copies[0].path()).unwrap(), "{ roto");
    // Al guardar se escribe a través del enlace.
    Db::default().save().unwrap();
    assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
    assert!(Db::load().unwrap().is_some());

    // Fichero normal: se aparta (rename) como siempre.
    std::fs::remove_file(&link).unwrap();
    std::fs::write(&link, "{ roto").unwrap();
    assert!(Db::load().unwrap().is_none());
    assert!(!link.exists());
    assert!(
        std::fs::read_dir(cfg.join("display00"))
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains(".corrupt-"))
    );
}
