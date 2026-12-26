use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/clipboard/macos.m");
        println!("cargo:rerun-if-changed=src/screenshot/macos.m");
        println!("cargo:rerun-if-changed=src/floating_macos.m");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=ApplicationServices");
        println!("cargo:rustc-link-lib=framework=QuartzCore");
        cc::Build::new()
            .file("src/clipboard/macos.m")
            .file("src/screenshot/macos.m")
            .file("src/floating_macos.m")
            .flag("-fobjc-arc")
            .compile("worktool_clipboard_macos");
    }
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
    let packages: Vec<_> = entries
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|name| catalog.join(name))
        .collect();
    let mut source = String::new();
    for path in &packages {
        let raw = fs::read(path).unwrap();
        let digest: [u8; 32] = Sha256::digest(&raw).into();
        let envelope: Value = serde_json::from_slice(&raw).unwrap();
        let files = envelope["files"].as_object().unwrap();
        let manifest_b64 = files["manifest.json"]["data"].as_str().unwrap();
        let manifest_bytes = STANDARD.decode(manifest_b64).unwrap();
        let manifest_str = std::str::from_utf8(&manifest_bytes).unwrap();
        let manifest_val: Value = serde_json::from_slice(&manifest_bytes).unwrap();
        let icon_name = manifest_val["icon"].as_str().unwrap();
        let icon_b64 = files[icon_name]["data"].as_str().unwrap();
        let icon_url = format!("data:image/png;base64,{icon_b64}");
        source.push_str(&format!(
            "BundledOfficial {{\n    manifest: {manifest_str:?},\n    icon: {icon_url:?},\n    digest: {digest:?},\n    raw: include_bytes!({path:?}),\n}},\n"
        ));
    }
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("official.rs"),
        format!("&[{source}]"),
    )
    .unwrap();
    const COMMANDS: &[&str] = &[
        "app_state",
        "choose_storage_directory",
        "clipboard_shortcuts",
        "clipboard_settings",
        "save_clipboard_shortcut",
        "screenshot_shortcut",
        "save_screenshot_shortcut",
        "screenshot_read",
        "screenshot_submit",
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
        "toggle_panel",
        "window_activity",
    ];
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest)).unwrap();
}
