#[path = "../../plugins/authenticator/native/host.rs"]
mod authenticator_commands;
mod commands;
mod database;
#[path = "../../plugins/sdk/native/database_config.rs"]
mod database_config;
mod floating;
mod installed_apps;
mod local;
mod models;
#[path = "../../plugins/sdk/native/mysql.rs"]
mod mysql;
mod query;
#[path = "../../plugins/question-lookup/native/src/contract.rs"]
#[allow(dead_code)]
mod question_contract;
#[path = "../../plugins/question-lookup/native/host.rs"]
mod question_host;
mod registry;
mod runtime;
mod windows;
mod worker;

use database::DatabaseManager;
use local::LocalStore;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{Emitter, Manager};
use tokio::sync::Mutex;

pub struct AppContext {
    local: Mutex<LocalStore>,
    databases: Mutex<DatabaseManager>,
    mutation: Mutex<()>,
    quitting: AtomicBool,
}

pub fn changed(app: &tauri::AppHandle) {
    let _ = app.emit("app:changed", ());
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            windows::show_launcher(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_clipboard_manager::init())
        .register_uri_scheme_protocol("wtplugin", runtime::protocol)
        .setup(|app| {
            let directory = app.path().app_config_dir()?;
            // 桌面自动验收可隔离配置，避免写入开发者真实的本机连接。
            #[cfg(debug_assertions)]
            let directory = std::env::var_os("WORKTOOL_TEST_CONFIG_DIR")
                .map(std::path::PathBuf::from)
                .unwrap_or(directory);
            app.manage(worker::Workers::new(directory.clone()));
            app.manage(registry::Registry::open(&directory).map_err(std::io::Error::other)?);
            app.manage(runtime::Runtimes::default());
            app.manage(installed_apps::InstalledApps::default());
            let local = LocalStore::open(directory).map_err(std::io::Error::other)?;
            let preferences = local.preferences();
            app.manage(AppContext {
                local: Mutex::new(local),
                databases: Mutex::new(DatabaseManager::default()),
                mutation: Mutex::new(()),
                quitting: AtomicBool::new(false),
            });
            windows::setup(app, &preferences)?;
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let context = handle.state::<AppContext>();
                {
                    let _guard = context.mutation.lock().await;
                    let scopes = context.local.lock().await.stored_connections();
                    for scope in scopes {
                        if let Err(message) = commands::connect_saved(&context, &scope).await {
                            if scope == "app" {
                                let mut db = context.databases.lock().await;
                                db.status.connected = false;
                                db.status.message = message;
                            }
                        }
                    }
                }
                changed(&handle);
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(15)).await;
                    let mut databases = context.databases.lock().await;
                    let before = databases.status.connected;
                    let _ = databases.check().await;
                    let after = databases.status.connected;
                    drop(databases);
                    if before != after {
                        changed(&handle);
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_state,
            commands::test_database,
            commands::save_database,
            commands::remove_database,
            commands::reconnect,
            commands::shared_state,
            commands::launcher_state,
            installed_apps::list_installed_apps,
            installed_apps::installed_app_icons,
            installed_apps::open_installed_app,
            commands::favorite,
            commands::read_clipboard,
            commands::save_preferences,
            windows::set_shortcut_recording,
            windows::open_plugin,
            windows::open_management,
            registry::plugin_catalog,
            registry::plugin_install,
            registry::plugin_inspect,
            registry::plugin_manage,
            registry::plugin_clear_data,
            runtime::runtime_initialize,
            runtime::runtime_request,
            runtime::runtime_window,
            windows::hide_window,
            windows::window_activity,
            windows::launcher_ready,
            windows::toggle_panel,
            windows::launch_application,
            windows::drag_start,
            windows::drag_end
        ])
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Focused(false)) && window.label() == "main" {
                windows::stop_shortcut_recording(window.app_handle());
            }
            if matches!(event, tauri::WindowEvent::Destroyed) {
                if window.label() == "main" {
                    windows::stop_shortcut_recording(window.app_handle());
                }
                runtime::forget_window(window.app_handle(), window.label());
            }
            // Use the event's focus state: querying native focus/minimization in
            // this callback can still return the old state during restoration.
            match event {
                tauri::WindowEvent::Focused(active) => {
                    let _ = window.emit("window:activity", *active);
                }
                tauri::WindowEvent::Resized(size) if size.width == 0 || size.height == 0 => {
                    let _ = window.emit("window:activity", false);
                }
                _ => {}
            }
            if matches!(event, tauri::WindowEvent::Focused(false)) && window.label() == "launcher" {
                windows::launcher_blurred(window.app_handle());
            }
            if matches!(
                event,
                tauri::WindowEvent::Moved(_) | tauri::WindowEvent::ScaleFactorChanged { .. }
            ) {
                if window.label() == "floating" {
                    windows::queue_snap(window.app_handle());
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("无法初始化桌面工具，请检查系统环境与本机配置目录");
    app.run(|app, event| match event {
        tauri::RunEvent::ExitRequested { api, .. } => {
            if !app.state::<AppContext>().quitting.load(Ordering::Relaxed) {
                api.prevent_exit();
            }
        }
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { .. } => windows::show_launcher(app),
        _ => {}
    });
}
