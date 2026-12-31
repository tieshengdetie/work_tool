#[path = "../../plugins/authenticator/native/host.rs"]
mod authenticator_commands;
mod clipboard;
mod commands;
mod floating;
mod installed_apps;
mod local;
mod models;
#[path = "../../plugins/question-lookup/native/src/contract.rs"]
#[allow(dead_code)]
mod question_contract;
use question_contract as contract;
#[path = "../../plugins/question-lookup/native/src/endpoints.rs"]
mod question_endpoints;
#[path = "../../plugins/question-lookup/native/host.rs"]
mod question_host;
mod registry;
mod runtime;
mod screenshot;
mod shortcut_tap;
mod vocab;
mod windows;
mod worker;

use local::LocalStore;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{Emitter, Manager};
use tokio::sync::Mutex;

pub struct AppContext {
    local: Mutex<LocalStore>,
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
            app.manage(clipboard::Service::new(directory.clone(), &app.config().identifier));
            app.manage(screenshot::Service::default());
            app.manage(screenshot::shortcut::Store::open(&directory));
            app.manage(vocab::Service::new(directory.clone()));
            app.manage(runtime::Runtimes::default());
            app.manage(installed_apps::InstalledApps::default());
            let local = LocalStore::open(directory).map_err(std::io::Error::other)?;
            let preferences = local.preferences();
            app.manage(AppContext {
                local: Mutex::new(local),
                mutation: Mutex::new(()),
                quitting: AtomicBool::new(false),
            });
            windows::setup(app, &preferences)?;
            clipboard::start(app.handle());
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move { screenshot::installation_changed(&handle).await; });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_state,
            commands::question_endpoint_settings,
            commands::save_question_endpoints,
            commands::choose_storage_directory,
            commands::launcher_state,
            installed_apps::list_installed_apps,
            installed_apps::installed_app_icons,
            installed_apps::open_installed_app,
            commands::favorite,
            commands::read_clipboard,
            clipboard::clipboard_shortcuts,
            clipboard::clipboard_settings,
            clipboard::save_clipboard_shortcut,
            screenshot::shortcut::screenshot_shortcut,
            screenshot::shortcut::save_screenshot_shortcut,
            screenshot::screenshot_read,
            screenshot::screenshot_submit,
            commands::save_preferences,
            windows::set_shortcut_recording,
            windows::open_management,
            registry::plugin_catalog,
            registry::plugin_refresh_catalog,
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
                clipboard::forget(window.app_handle(), window.label());
                screenshot::forget_window(window.app_handle(), window.label());
            }
            // Use the event's focus state: querying native focus/minimization in
            // this callback can still return the old state during restoration.
            match event {
                tauri::WindowEvent::Focused(active) => {
                    let _ = window.emit("window:activity", *active);
                    if *active {
                        if runtime::is_clipboard_window(window.app_handle(), window.label()) {
                            clipboard::floating_focused(window.app_handle(), window.label());
                        } else if runtime::accepts_workspace_paste(&window.state(), window.label()) {
                            clipboard::workspace_focused(window.app_handle(), window.label());
                        }
                    }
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
            if matches!(event, tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) | tauri::WindowEvent::ScaleFactorChanged { .. })
                && runtime::is_floating_clipboard(window.app_handle(), window.label())
            {
                clipboard::remember_bounds(window.app_handle(), window.label());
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
