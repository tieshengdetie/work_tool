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
    let default_catalog_url = env::var("WORKTOOL_PLUGIN_CATALOG_URL").unwrap_or_else(|_| {
        "https://github.com/tieshengdetie/work_tool/releases/download/plugins-latest/catalog.json"
            .to_owned()
    });
    let default_base_url = env::var("WORKTOOL_PLUGIN_BASE_URL").unwrap_or_else(|_| {
        "https://github.com/tieshengdetie/work_tool/releases/download/plugins-latest".to_owned()
    });
    let default_base_url = default_base_url.trim_end_matches('/');
    let bundle_all_official = env::var("WORKTOOL_BUNDLE_OFFICIAL").as_deref() == Ok("1");
    println!("cargo:rustc-env=WORKTOOL_PLUGIN_CATALOG_URL={default_catalog_url}");
    println!("cargo:rerun-if-env-changed=WORKTOOL_PLUGIN_SIGNING_PUBLIC_KEY");
    println!("cargo:rerun-if-env-changed=WORKTOOL_PLUGIN_CATALOG_URL");
    println!("cargo:rerun-if-env-changed=WORKTOOL_PLUGIN_BASE_URL");
    println!("cargo:rerun-if-env-changed=WORKTOOL_BUNDLE_OFFICIAL");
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
        let sha8: String = digest.iter().take(4).map(|b| format!("{b:02x}")).collect();
        let envelope: Value = serde_json::from_slice(&raw).unwrap();
        let files = envelope["files"].as_object().unwrap();
        let manifest_b64 = files["manifest.json"]["data"].as_str().unwrap();
        let manifest_bytes = STANDARD.decode(manifest_b64).unwrap();
        let manifest_str = std::str::from_utf8(&manifest_bytes).unwrap();
        let manifest_val: Value = serde_json::from_slice(&manifest_bytes).unwrap();
        let plugin_id = manifest_val["id"].as_str().unwrap();
        let plugin_ver = manifest_val["version"].as_str().unwrap();
        let worker_target = manifest_val
            .get("worker")
            .and_then(|w| w.get("target"))
            .and_then(Value::as_str);
        let asset_name = match worker_target {
            Some(target) => format!("{plugin_id}-{plugin_ver}-{target}-{sha8}.wtplugin.zst"),
            None => format!("{plugin_id}-{plugin_ver}-{sha8}.wtplugin.zst"),
        };
        let compressed_path = catalog.join(&asset_name);
        let size = fs::metadata(&compressed_path)
            .map(|m| m.len())
            .unwrap_or(raw.len() as u64);
        let asset_url = format!("{default_base_url}/{asset_name}");
        let icon_name = manifest_val["icon"].as_str().unwrap();
        let icon_b64 = files[icon_name]["data"].as_str().unwrap();
        let icon_url = format!("data:image/png;base64,{icon_b64}");
        // 默认仅内置极小的基础启动插件 json-tools；其余官方插件按需从 GitHub Releases 远程拉取安装
        let raw_expr = if bundle_all_official || plugin_id == "json-tools" {
            format!("Some(include_bytes!({path:?}))")
        } else {
            "None".to_owned()
        };
        source.push_str(&format!(
            "BundledOfficial {{\n    manifest: {manifest_str:?},\n    icon: {icon_url:?},\n    digest: {digest:?},\n    size: {size},\n    url: {asset_url:?},\n    raw: {raw_expr},\n}},\n"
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
        "plugin_refresh_catalog",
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
