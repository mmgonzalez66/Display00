//! Estado real del arranque con Hyprland sin systemd. Fichero propio: escribe en el HOME
//! temporal del proceso.
mod common;
use common::isolate_env;
use display00_core::{config, service};

/// Regresión: Ajustes decía «Sin systemd: arranca con Hyprland» solo porque el include
/// estaba activo, aunque no se hubiera podido escribir el bloque de arranque.
#[test]
fn autostart_is_reported_only_when_the_monitors_file_starts_the_daemon() {
    isolate_env();
    let bin = service::installed_binary();
    let marker = bin.with_file_name("hyprland-autostart");
    let monitors = config::target_file();
    std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
    std::fs::create_dir_all(monitors.parent().unwrap()).unwrap();
    std::fs::write(&bin, b"#!/bin/sh\n").unwrap();
    std::fs::write(&monitors, "monitor = , preferred, auto, 1\n").unwrap();

    // Sin la marca del modo sin systemd no hay arranque.
    assert!(!config::autostart_programmed());
    // Con la marca pero sin el bloque en el fichero, tampoco.
    std::fs::write(&marker, bin.to_string_lossy().as_bytes()).unwrap();
    assert!(!config::autostart_programmed());
    // Con el bloque escrito, sí.
    config::sync_autostart().unwrap();
    assert!(config::autostart_programmed());
    // Sin fichero de monitores, no.
    std::fs::remove_file(&monitors).unwrap();
    assert!(!config::autostart_programmed());
    // Sin fichero no hay nada que poner al día (se añadirá al crearlo)...
    assert_eq!(config::sync_autostart(), Ok(()));
    // ...pero uno que no se puede leer es un error, no un éxito.
    std::fs::create_dir(&monitors).unwrap();
    assert!(config::sync_autostart().is_err());
    std::fs::remove_dir(&monitors).unwrap();
}
