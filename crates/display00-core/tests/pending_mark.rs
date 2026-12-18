//! Marca de cambio pendiente (la prueba de 15 s de la app). Fichero propio: cambia
//! `XDG_RUNTIME_DIR` del proceso.
mod common;
use common::isolate_env;
use display00_core::profiles;

/// Regresión: si la marca no se podía crear (carpeta de ejecución inaccesible), el fallo
/// se descartaba y la prueba de 15 s corría sin ella: el daemon podía aprender el estado de
/// prueba o volver a aplicar el perfil y deshacer el cambio del usuario.
#[test]
fn a_pending_mark_that_cannot_be_written_is_an_error() {
    isolate_env();
    let dir = std::env::temp_dir()
        .join(format!("display00-pending-{}", std::process::id()))
        .join("falta");
    // SAFETY: único test de este binario; nada más lee la variable a la vez.
    unsafe { std::env::set_var("XDG_RUNTIME_DIR", &dir) };
    assert!(profiles::mark_pending(true).is_err());
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(profiles::mark_pending(true), Ok(()));
    assert!(dir.join("display00-pending").exists());
    assert_eq!(profiles::mark_pending(false), Ok(()));
    assert!(!dir.join("display00-pending").exists());
    // Quitar una marca que no está no es un error.
    assert_eq!(profiles::mark_pending(false), Ok(()));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}
