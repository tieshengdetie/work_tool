mod authenticator;
mod authenticator_commands;
mod calendar_schedule;
mod commands;
mod database;
mod floating;
mod local;
mod machine_judge;
mod models;
mod query;
mod student_images;
mod task_queries;
mod windows;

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
            windows::show_panel(app, None);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let directory = app.path().app_config_dir()?;
            // 桌面自动验收可隔离配置，避免写入开发者真实的本机连接。
            #[cfg(debug_assertions)]
            let directory = std::env::var_os("WORKTOOL_TEST_CONFIG_DIR")
                .map(std::path::PathBuf::from)
                .unwrap_or(directory);
            app.manage(authenticator_commands::AuthenticatorContext(
                std::sync::Mutex::new(authenticator::AuthenticatorStore::new(directory.clone())),
            ));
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
                    let scopes = std::iter::once("app".to_owned())
                        .chain(models::PLUGIN_IDS.iter().map(|id| format!("plugin:{id}")))
                        .chain(std::iter::once(
                            models::QueryEnvironment::Production
                                .database_scope()
                                .to_owned(),
                        ));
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
            authenticator_commands::authenticator_snapshot,
            authenticator_commands::authenticator_add,
            authenticator_commands::authenticator_import_uri,
            authenticator_commands::authenticator_import_qr,
            authenticator_commands::authenticator_cancel_migration,
            authenticator_commands::authenticator_update,
            authenticator_commands::authenticator_delete,
            authenticator_commands::authenticator_copy,
            authenticator_commands::authenticator_backup,
            authenticator_commands::authenticator_restore,
            commands::app_state,
            commands::test_database,
            commands::save_database,
            commands::remove_database,
            commands::reconnect,
            commands::shared_state,
            commands::launcher_state,
            commands::favorite,
            commands::record,
            commands::plugin_get,
            calendar_schedule::calendar_update_schedule,
            commands::plugin_set,
            commands::plugin_query,
            commands::question_query,
            student_images::student_api_profile,
            student_images::save_student_api,
            student_images::student_image_query,
            task_queries::task_base_info,
            task_queries::task_grade_detail,
            task_queries::task_resources,
            task_queries::task_study_report,
            machine_judge::machine_judge,
            commands::read_clipboard,
            commands::plugin_connection,
            commands::save_preferences,
            windows::set_shortcut_recording,
            windows::open_plugin,
            windows::hide_window,
            windows::window_activity,
            windows::launcher_ready,
            windows::toggle_panel,
            windows::launch_application,
            windows::take_json_input,
            windows::drag_start,
            windows::drag_end
        ])
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Focused(false)) && window.label() == "main" {
                windows::stop_shortcut_recording(window.app_handle());
            }
            if matches!(event, tauri::WindowEvent::Destroyed) {
                if window.label() == "main" { windows::stop_shortcut_recording(window.app_handle()); }
                windows::forget_json_window(window.app_handle(), window.label());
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
        tauri::RunEvent::Reopen { .. } => windows::show_panel(app, None),
        _ => {}
    });
}
