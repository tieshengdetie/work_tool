use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("..");
    let catalog = root.join(".worktool-packages/official");
    if !catalog.join("index.txt").is_file() {
        let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
        let status = Command::new(npm)
            .args(["run", "plugins:official"])
            .current_dir(&root)
            .status();
        assert!(
            status.is_ok_and(|status| status.success()),
            "Run npm ci and npm run plugins:official before building the desktop host"
        );
    }
    println!("cargo:rerun-if-changed={}", catalog.display());
    println!(
        "cargo:rustc-env=WORKTOOL_TARGET={}",
        env::var("TARGET").unwrap()
    );
    println!("cargo:rerun-if-env-changed=WORKTOOL_PLUGIN_SIGNING_PUBLIC_KEY");
    let entries = fs::read_to_string(catalog.join("index.txt")).unwrap();
    let packages: Vec<_> = entries.lines().map(|name| catalog.join(name)).collect();
    let source = packages
        .iter()
        .map(|path| format!("include_bytes!({:?}) as &[u8],\n", path))
        .collect::<String>();
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("official.rs"),
        format!("&[{source}]"),
    )
    .unwrap();
    const COMMANDS: &[&str] = &[
        "app_state",
        "choose_storage_directory",
        "drag_end",
        "drag_start",
        "favorite",
        "hide_window",
        "installed_app_icons",
        "launch_application",
        "launcher_ready",
        "launcher_state",
        "list_installed_apps",
        "open_installed_app",
        "open_management",
        "open_plugin",
        "plugin_catalog",
        "plugin_clear_data",
        "plugin_inspect",
        "plugin_install",
        "plugin_manage",
        "read_clipboard",
        "question_endpoint_settings",
        "save_question_endpoints",
        "runtime_initialize",
        "runtime_request",
        "runtime_window",
        "save_preferences",
        "set_shortcut_recording",
        "shared_state",
        "toggle_panel",
        "window_activity",
    ];
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest)).unwrap();
}
