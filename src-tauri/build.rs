/// Comandos de la app (los de `generate_handler!` en `src/lib.rs`). Declararlos genera un
/// permiso `allow-<comando>` para cada uno, y la ventana solo puede usar los que le concede
/// `capabilities/default.json` (un test de `lib.rs` comprueba que las tres listas coinciden).
const COMMANDS: &[&str] = &[
    "get_monitors",
    "preview_config",
    "lid_status",
    "set_lid_mode",
    "get_settings",
    "save_settings",
    "apply_monitors",
    "confirm_apply",
    "revert_apply",
    "set_auto_configure",
    "known_monitors",
    "forget_monitor",
    "system_info",
    "add_include",
    "scan_conflicts",
    "takeover",
    "restore_previous_config",
    "auto_plan",
    "complete_onboarding",
    "update_status",
    "check_updates",
    "install_update",
    "relaunch_app",
    "open_repo",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("error en tauri-build");
}
