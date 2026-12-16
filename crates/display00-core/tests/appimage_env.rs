//! `$APPIMAGE` heredado de otro AppImage (terminal, lanzador...) no debe tomarse como el
//! nuestro: la actualización sobrescribiría el fichero de esa otra aplicación.
//! Proceso propio: los tests cambian variables de entorno.
use display00_core::update::own_appimage;

#[test]
fn appimage_is_trusted_only_when_running_inside_its_mount() {
    let d = std::env::temp_dir().join(format!("display00-appimage-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let other = d.join("OtraApp.AppImage");
    std::fs::write(&other, b"no es Display00").unwrap();
    let exe_dir = std::env::current_exe().unwrap();
    let exe_dir = exe_dir.parent().unwrap();
    // SAFETY: único test de este binario; nadie más lee el entorno a la vez.
    unsafe {
        std::env::set_var("APPIMAGE", &other);
        std::env::remove_var("APPDIR");
    }
    assert_eq!(own_appimage(), None, "sin APPDIR");
    unsafe { std::env::set_var("APPDIR", &d) };
    assert_eq!(
        own_appimage(),
        None,
        "heredado: este binario no está bajo APPDIR"
    );
    unsafe { std::env::set_var("APPDIR", exe_dir) };
    assert_eq!(own_appimage(), Some(other.clone()), "dentro de su montaje");
    unsafe { std::env::set_var("APPIMAGE", d.join("no-existe.AppImage")) };
    assert_eq!(own_appimage(), None, "APPIMAGE que no existe");
    let _ = std::fs::remove_dir_all(&d);
}
