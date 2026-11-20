use crate::{
    commands::settings_only,
    floating::{self, Rect, Screen},
    models::{
        assert_plugin, is_json_window, AppResult, LocalPreferences, Position, JSON_PLUGIN_ID,
    },
    AppContext,
};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex,
    },
};
use tauri::{
    image::Image,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

struct DragSession {
    id: u64,
    cursor: PhysicalPosition<f64>,
    anchor: (f64, f64),
    screens: Vec<Screen>,
    moved: bool,
}
#[derive(Default)]
struct WindowState {
    json_windows: JsonWindows,
    shortcut_recording: AtomicBool,
    drag: Mutex<Option<DragSession>>,
    suppress_click: AtomicBool,
    snap_generation: AtomicU64,
    launcher_generation: AtomicU64,
    launcher_loading: AtomicBool,
    screen: Mutex<Option<(i32, i32)>>,
}
#[derive(Default)]
struct JsonWindows {
    sequence: AtomicU64,
    inputs: Mutex<BTreeMap<String, String>>,
}
impl JsonWindows {
    fn prepare(&self, input: Option<String>) -> String {
        let serial = self.sequence.fetch_add(1, Ordering::Relaxed) + 1;
        let label = format!("plugin-json-tools-{serial}");
        if let Some(input) = input {
            self.inputs.lock().unwrap().insert(label.clone(), input);
        }
        label
    }
    fn take(&self, label: &str) -> Option<String> {
        self.inputs.lock().unwrap().remove(label)
    }
}
fn show_json_window(app: &AppHandle, input: Option<String>) -> AppResult<()> {
    let state = app.state::<WindowState>();
    let label = state.json_windows.prepare(input);
    let result = (|| {
        let window = build(app, &label, "view=plugin&plugin=json-tools", false)
            .map_err(|_| "无法创建 JSON 工具窗口")?;
        if window.center().and_then(|_| window.show()).is_err() {
            let _ = window.destroy();
            return Err("无法显示 JSON 工具窗口".into());
        }
        Ok(())
    })();
    if result.is_err() {
        state.json_windows.take(&label);
    }
    result
}
pub fn forget_json_window(app: &AppHandle, label: &str) {
    if is_json_window(label) {
        app.state::<WindowState>().json_windows.take(label);
    }
}

fn build(
    app: &AppHandle,
    label: &str,
    query: &str,
    floating: bool,
) -> tauri::Result<WebviewWindow> {
    let launcher = label == "launcher";
    let origin = if cfg!(dev) {
        "http://127.0.0.1:1420"
    } else if cfg!(windows) {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    };
    WebviewWindowBuilder::new(
        app,
        label,
        WebviewUrl::App(format!("index.html?{query}").into()),
    )
    .title(if is_json_window(label) {
        "JSON 工具"
    } else {
        "桌面工具"
    })
    .inner_size(
        if floating {
            64.0
        } else if launcher {
            796.0
        } else {
            1080.0
        },
        if floating {
            64.0
        } else if launcher {
            416.0
        } else {
            740.0
        },
    )
    .min_inner_size(
        if floating {
            64.0
        } else if launcher {
            480.0
        } else {
            820.0
        },
        if floating {
            64.0
        } else if launcher {
            320.0
        } else {
            580.0
        },
    )
    .decorations(!floating && !launcher)
    .transparent(floating || launcher)
    .always_on_top(floating || launcher)
    .skip_taskbar(floating || launcher)
    .resizable(!floating && !launcher)
    .maximizable(!floating && !launcher)
    .shadow(!floating)
    .focused(!floating && !launcher)
    .visible(false)
    .visible_on_all_workspaces(floating)
    .on_navigation(move |url| url.as_str().starts_with(&format!("{origin}/")))
    .build()
}
pub fn show_panel(app: &AppHandle, page: Option<&str>) {
    let handle = app.clone();
    let page = page.map(str::to_owned);
    let _ = app.run_on_main_thread(move || {
        dismiss_launcher(&handle);
        let existing = handle.get_webview_window("main");
        let created = existing.is_none();
        let query = match page.as_deref() {
            Some("settings") => "view=panel&page=settings".to_owned(),
            Some(page) if page.starts_with("plugin:") && assert_plugin(&page[7..]).is_ok() => {
                format!("view=panel&plugin={}", &page[7..])
            }
            _ => "view=panel".to_owned(),
        };
        let window = existing.or_else(|| build(&handle, "main", &query, false).ok());
        if let Some(window) = window {
            if created {
                let _ = window.center();
            }
            let _ = ensure_visible(&window);
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
            if let Some(page) = page.filter(|_| !created) {
                let _ = window.emit("app:navigate", page);
            }
        }
    });
}
pub fn show_launcher(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || show_launcher_now(&handle));
}
fn show_launcher_now(app: &AppHandle) {
    app.state::<WindowState>()
        .launcher_generation
        .fetch_add(1, Ordering::Relaxed);
    let existing = app.get_webview_window("launcher");
    let created = existing.is_none();
    if created {
        app.state::<WindowState>()
            .launcher_loading
            .store(true, Ordering::Relaxed);
    }
    let Some(window) = existing.or_else(|| build(app, "launcher", "view=launcher", false).ok())
    else {
        return;
    };
    if created {
        let _ = window.center();
    }
    if let Some(floating) = app.get_webview_window("floating") {
        if let (Ok(position), Ok(size), Ok(Some(monitor))) = (
            floating.outer_position(),
            floating.outer_size(),
            floating.current_monitor(),
        ) {
            let area = monitor.work_area();
            let scale = monitor.scale_factor();
            let logical_width = 796.0_f64.min(area.size.width as f64 / scale);
            let logical_height = 416.0_f64.min(area.size.height as f64 / scale);
            let _ = window.set_size(LogicalSize::new(logical_width, logical_height));
            // Include Windows' invisible frame and account for a popup currently
            // on a monitor with a different scale factor.
            let current_scale = window.scale_factor().unwrap_or(scale);
            let outer = window.outer_size().unwrap_or(tauri::PhysicalSize::new(
                (logical_width * current_scale).round() as u32,
                (logical_height * current_scale).round() as u32,
            ));
            let width = (outer.width as f64 / current_scale * scale).round() as u32;
            let height = (outer.height as f64 / current_scale * scale).round() as u32;
            let gap = (10.0 * scale).round() as i32;
            let x = if position.x + (size.width / 2) as i32
                > area.position.x + (area.size.width / 2) as i32
            {
                position.x - width as i32 - gap
            } else {
                position.x + size.width as i32 + gap
            };
            let x = x.clamp(
                area.position.x,
                area.position.x + area.size.width.saturating_sub(width) as i32,
            );
            let y = (position.y - (height / 2) as i32).clamp(
                area.position.y,
                area.position.y + area.size.height.saturating_sub(height) as i32,
            );
            let _ = window.set_position(PhysicalPosition::new(x, y));
        }
    }
    let _ = ensure_visible(&window);
    // A freshly created popup is shown by launcher_ready after Vue has mounted.
    if app
        .state::<WindowState>()
        .launcher_loading
        .load(Ordering::Relaxed)
    {
        return;
    }
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    let _ = window.emit("launcher:shown", ());
}
pub fn launcher_blurred(app: &AppHandle) {
    if !app
        .state::<WindowState>()
        .launcher_loading
        .load(Ordering::Relaxed)
    {
        if let Some(window) = app.get_webview_window("launcher") {
            if !window.is_focused().unwrap_or(false) {
                dismiss_launcher(app);
            }
        }
    }
}
#[tauri::command]
pub async fn launcher_ready(app: AppHandle, window: WebviewWindow) -> AppResult<()> {
    if window.label() != "launcher" {
        return Err("不允许的窗口操作".into());
    }
    app.state::<WindowState>()
        .launcher_generation
        .fetch_add(1, Ordering::Relaxed);
    window.show().map_err(|_| "无法显示应用列表")?;
    window.set_focus().map_err(|_| "无法激活应用列表")?;
    app.state::<WindowState>()
        .launcher_loading
        .store(false, Ordering::Relaxed);
    let _ = window.emit("window:activity", true);
    Ok(())
}
// Allow the initiating IPC response to finish, then release the popup's WebView.
// Reopening invalidates this dismissal so a rapid second hotkey stays open.
pub fn dismiss_launcher(app: &AppHandle) {
    let Some(window) = app.get_webview_window("launcher") else {
        return;
    };
    let generation = app
        .state::<WindowState>()
        .launcher_generation
        .fetch_add(1, Ordering::Relaxed)
        + 1;
    let _ = window.emit("window:activity", false);
    let _ = window.hide();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if handle
                .state::<WindowState>()
                .launcher_generation
                .load(Ordering::Relaxed)
                == generation
                && !window.is_visible().unwrap_or(false)
            {
                let _ = window.destroy();
            }
        });
    });
}
pub fn set_floating(app: &AppHandle, preferences: &LocalPreferences) -> tauri::Result<()> {
    if !preferences.floating {
        if let Some(window) = app.get_webview_window("floating") {
            let state = app.state::<WindowState>();
            state.snap_generation.fetch_add(1, Ordering::Relaxed);
            *state.drag.lock().unwrap() = None;
            window.destroy()?;
        }
        return Ok(());
    }
    if let Some(window) = app.get_webview_window("floating") {
        return window.show();
    }
    let floating = build(app, "floating", "view=floating", true)?;
    floating.set_size(LogicalSize::new(64.0, 64.0))?;
    if let Some(position) = &preferences.position {
        floating.set_position(PhysicalPosition::new(position.x, position.y))?;
    } else if let Some(monitor) = floating.primary_monitor()? {
        let area = monitor.work_area();
        let size = floating.outer_size()?;
        floating.set_position(PhysicalPosition::new(
            area.position.x + area.size.width as i32 - size.width as i32,
            area.position.y + (area.size.height as f64 * 0.6) as i32,
        ))?;
    }
    let _ = snap(app);
    floating.show()
}
fn ensure_visible(window: &WebviewWindow) -> tauri::Result<()> {
    let position = window.outer_position()?;
    let size = window.outer_size()?;
    let monitors = window.available_monitors()?;
    let visible = monitors.iter().any(|monitor| {
        let area = monitor.work_area();
        position.x + size.width as i32 > area.position.x + 80
            && position.x < area.position.x + area.size.width as i32 - 80
            && position.y + size.height as i32 > area.position.y + 80
            && position.y < area.position.y + area.size.height as i32 - 80
    });
    if !visible {
        window.center()?;
    }
    Ok(())
}
pub fn register_shortcut(app: &AppHandle, shortcut: &str) -> AppResult<()> {
    let label = shortcut.to_owned();
    app.global_shortcut()
        .on_shortcut(shortcut, move |app, _, event| {
            if event.state == ShortcutState::Pressed {
                // Windows consumes registered key combinations before the WebView sees them.
                // During recording, deliver the existing combination to the input instead.
                if let Some(main) = app.get_webview_window("main") {
                    if app
                        .state::<WindowState>()
                        .shortcut_recording
                        .load(Ordering::Relaxed)
                        && main.is_focused().unwrap_or(false)
                    {
                        let _ = main.emit("shortcut:captured", &label);
                        return;
                    }
                }
                show_launcher(app);
            }
        })
        .map_err(|_error| {
            #[cfg(debug_assertions)]
            eprintln!("快捷键注册失败: {_error}");
            "快捷键无效或已被其他应用占用，请换一个组合".into()
        })
}
pub fn parse_shortcut(value: &str) -> AppResult<Shortcut> {
    value
        .parse()
        .map_err(|_| "快捷键格式不正确，请重新按下组合键".into())
}
pub fn stop_shortcut_recording(app: &AppHandle) {
    app.state::<WindowState>()
        .shortcut_recording
        .store(false, Ordering::Relaxed);
}
#[tauri::command]
pub fn set_shortcut_recording(
    app: AppHandle,
    window: WebviewWindow,
    active: bool,
) -> AppResult<()> {
    settings_only(&window)?;
    let active = active && window.is_focused().map_err(|_| "无法读取窗口焦点")?;
    app.state::<WindowState>()
        .shortcut_recording
        .store(active, Ordering::Relaxed);
    Ok(())
}
pub fn setup(
    app: &tauri::App,
    preferences: &LocalPreferences,
) -> Result<(), Box<dyn std::error::Error>> {
    app.manage(WindowState::default());
    set_floating(app.handle(), preferences)?;
    show_panel(app.handle(), None);
    let open = MenuItem::with_id(app, "open", "打开主界面", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "管理中心", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出桌面工具", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &settings, &quit])?;
    let icon = Image::from_bytes(include_bytes!("../icons/icon.png"))?;
    TrayIconBuilder::new()
        .icon(icon)
        .tooltip("桌面工具")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_panel(app, None),
            "settings" => show_panel(app, Some("settings")),
            "quit" => {
                app.state::<AppContext>()
                    .quitting
                    .store(true, Ordering::Relaxed);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                show_panel(tray.app_handle(), None);
            }
        })
        .build(app)?;
    // 即使快捷键注册失败，应用和设置页仍应可用。
    if register_shortcut(app.handle(), &preferences.shortcut).is_err() {
        let handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            let _ = handle.emit("app:notice", "快捷键未注册，请到本机偏好中修改");
        });
    }
    Ok(())
}
#[tauri::command]
pub async fn open_plugin(app: AppHandle, window: WebviewWindow, id: String) -> AppResult<()> {
    settings_only(&window)?;
    assert_plugin(&id)?;
    if id == JSON_PLUGIN_ID {
        return show_json_window(&app, None);
    }
    show_plugin_window(&app, &id)
}
fn show_plugin_window(app: &AppHandle, id: &str) -> AppResult<()> {
    let label = format!("plugin-{id}");
    if let Some(existing) = app.get_webview_window(&label) {
        let _ = existing.unminimize();
        existing.show().map_err(|_| "无法显示工具窗口")?;
        existing.set_focus().map_err(|_| "无法激活工具窗口")?;
        let _ = existing.emit("plugin:activated", &id);
    } else {
        let plugin = build(app, &label, &format!("view=plugin&plugin={id}"), false)
            .map_err(|_| "无法创建工具窗口")?;
        plugin.center().map_err(|_| "无法定位工具窗口")?;
        plugin.show().map_err(|_| "无法显示工具窗口")?;
    }
    Ok(())
}
#[tauri::command]
pub async fn hide_window(app: AppHandle, window: WebviewWindow) -> AppResult<()> {
    if window.label() == "launcher" {
        dismiss_launcher(&app);
        return Ok(());
    }
    window.close().map_err(|_| "无法关闭当前窗口".into())
}
#[tauri::command]
pub fn window_activity(window: WebviewWindow) -> bool {
    window.is_visible().unwrap_or(false)
        && !window.is_minimized().unwrap_or(true)
        && window.is_focused().unwrap_or(false)
}
#[tauri::command]
pub async fn toggle_panel(app: AppHandle, window: WebviewWindow) -> AppResult<()> {
    if window.label() != "floating" {
        return Err("不允许的窗口操作".into());
    }
    if app
        .state::<WindowState>()
        .suppress_click
        .swap(false, Ordering::Relaxed)
    {
        return Ok(());
    }
    show_launcher(&app);
    Ok(())
}
#[tauri::command]
pub async fn launch_application(
    app: AppHandle,
    window: WebviewWindow,
    id: String,
    text: Option<String>,
) -> AppResult<()> {
    if window.label() != "launcher" {
        return Err("请从应用列表打开应用".into());
    }
    let page = if id == "management" {
        "settings".to_owned()
    } else {
        assert_plugin(&id)?;
        format!("plugin:{id}")
    };
    let input = validated_json_launch_input(&id, text)?;
    if id == JSON_PLUGIN_ID {
        show_json_window(&app, input)?;
        dismiss_launcher(&app);
        return Ok(());
    }
    dismiss_launcher(&app);
    show_panel(&app, Some(&page));
    Ok(())
}
fn validated_json_launch_input(id: &str, text: Option<String>) -> AppResult<Option<String>> {
    if let Some(value) = &text {
        if id != JSON_PLUGIN_ID {
            return Err("只有 JSON 工具支持传入文本".into());
        }
        if value.len() > 1024 * 1024 {
            return Err("JSON 内容不能超过 1 兆字节".into());
        }
    }
    Ok(text)
}
#[tauri::command]
pub async fn take_json_input(app: AppHandle, window: WebviewWindow) -> AppResult<Option<String>> {
    if !is_json_window(window.label()) {
        return Err("请在 JSON 工具窗口中读取内容".into());
    }
    Ok(app.state::<WindowState>().json_windows.take(window.label()))
}
#[cfg(test)]
mod json_launch_tests {
    use super::*;
    #[test]
    fn json_windows_keep_separate_inputs_and_deliver_only_once() {
        let windows = JsonWindows::default();
        let first = windows.prepare(Some("{\"first\":18446744073709551615}".into()));
        let second = windows.prepare(Some("{\"second\":2}".into()));
        let empty = windows.prepare(None);
        assert_ne!(first, second);
        assert_ne!(first, empty);
        assert!(is_json_window(&first));
        assert!(is_json_window(&second));
        assert_eq!(windows.take(&second).as_deref(), Some("{\"second\":2}"));
        assert_eq!(
            windows.take(&first).as_deref(),
            Some("{\"first\":18446744073709551615}")
        );
        assert_eq!(windows.take(&first), None);
        assert_eq!(windows.take(&empty), None);
        let closed = windows.prepare(Some("{}".into()));
        windows.take(&closed);
        assert!(windows.inputs.lock().unwrap().is_empty());
        for label in [
            "main",
            "plugin-question-lookup",
            "plugin-json-tools-",
            "plugin-json-tools-fake",
        ] {
            assert!(!is_json_window(label));
        }
    }
    #[test]
    fn launch_text_is_ephemeral_verbatim_and_limited_to_json_plugin() {
        let text = "{\"id\":18446744073709551615,\n\"text\":\"中文\"}".to_owned();
        assert_eq!(
            validated_json_launch_input(JSON_PLUGIN_ID, Some(text.clone())).unwrap(),
            Some(text)
        );
        assert!(validated_json_launch_input("calendar", Some("{}".into())).is_err());
        assert!(validated_json_launch_input(JSON_PLUGIN_ID, Some("中".repeat(400_000))).is_err());
        assert_eq!(validated_json_launch_input("calendar", None).unwrap(), None);
    }
}
fn screens(window: &WebviewWindow) -> tauri::Result<Vec<Screen>> {
    Ok(window
        .available_monitors()?
        .iter()
        .map(|m| {
            let area = m.work_area();
            Screen {
                bounds: Rect {
                    x: m.position().x,
                    y: m.position().y,
                    width: m.size().width,
                    height: m.size().height,
                },
                work: Rect {
                    x: area.position.x,
                    y: area.position.y,
                    width: area.size.width,
                    height: area.size.height,
                },
                scale: m.scale_factor(),
            }
        })
        .collect())
}

// The caller holds the drag lock, so an old tick cannot undo the final snap.
fn move_drag(
    window: &WebviewWindow,
    state: &WindowState,
    session: &mut DragSession,
) -> tauri::Result<()> {
    let cursor = window.cursor_position()?;
    if (cursor.x - session.cursor.x).hypot(cursor.y - session.cursor.y) > 5.0 {
        session.moved = true;
    }
    if session.moved {
        if let Some(index) = floating::cursor_screen(&session.screens, cursor.x, cursor.y) {
            let screen = session.screens[index];
            *state.screen.lock().unwrap() = Some(screen.key());
            let (x, y) = floating::drag_position(screen, (cursor.x, cursor.y), session.anchor);
            window.set_position(PhysicalPosition::new(x, y))?;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn drag_start(app: AppHandle, window: WebviewWindow) -> AppResult<()> {
    if window.label() != "floating" {
        return Err("不允许的窗口操作".into());
    }
    let cursor = window.cursor_position().map_err(|_| "无法读取鼠标位置")?;
    let origin = window.outer_position().map_err(|_| "无法读取窗口位置")?;
    let size = window.outer_size().map_err(|_| "无法读取窗口大小")?;
    let screens = screens(&window).map_err(|_| "无法读取显示器信息")?;
    let state = app.state::<WindowState>();
    let id = {
        let mut drag = state.drag.lock().unwrap();
        if drag.is_some() {
            return Ok(());
        }
        let id = state.snap_generation.fetch_add(1, Ordering::Relaxed) + 1;
        *drag = Some(DragSession {
            id,
            cursor,
            screens,
            anchor: (
                ((cursor.x - origin.x as f64) / size.width.max(1) as f64).clamp(0.0, 1.0),
                ((cursor.y - origin.y as f64) / size.height.max(1) as f64).clamp(0.0, 1.0),
            ),
            moved: false,
        });
        id
    };
    state.suppress_click.store(false, Ordering::Relaxed);
    std::thread::spawn(move || {
        let started = std::time::Instant::now();
        loop {
            std::thread::sleep(std::time::Duration::from_millis(16));
            let state = app.state::<WindowState>();
            let mut drag = state.drag.lock().unwrap();
            let Some(session) = drag.as_mut().filter(|s| s.id == id) else {
                break;
            };
            if started.elapsed().as_secs() > 30 || move_drag(&window, &state, session).is_err() {
                state.suppress_click.store(session.moved, Ordering::Relaxed);
                *drag = None;
                drop(drag);
                queue_snap(&app);
                break;
            }
        }
    });
    Ok(())
}
#[tauri::command]
pub async fn drag_end(app: AppHandle, window: WebviewWindow) -> AppResult<()> {
    if window.label() != "floating" {
        return Err("不允许的窗口操作".into());
    }
    let position = {
        let state = app.state::<WindowState>();
        let mut drag = state.drag.lock().unwrap();
        let Some(mut session) = drag.take() else {
            return Ok(());
        };
        // Sample release too, including a drag shorter than one polling interval.
        if let Ok(current) = screens(&window) {
            session.screens = current;
        }
        let _ = move_drag(&window, &state, &mut session);
        state.suppress_click.store(session.moved, Ordering::Relaxed);
        snap_locked(&app, &state).map_err(|_| "无法调整悬浮按钮位置")?
    };
    let context = app.state::<AppContext>();
    let mut local = context.local.lock().await;
    let mut preferences = local.preferences();
    preferences.position = Some(position);
    local.set_preferences(preferences)
}
fn snap(app: &AppHandle) -> tauri::Result<Position> {
    let state = app.state::<WindowState>();
    let drag = state.drag.lock().unwrap();
    if drag.is_some() {
        let position = app
            .get_webview_window("floating")
            .ok_or(tauri::Error::WindowNotFound)?
            .outer_position()?;
        return Ok(Position {
            x: position.x,
            y: position.y,
        });
    }
    snap_locked(app, &state)
}
fn snap_locked(app: &AppHandle, state: &WindowState) -> tauri::Result<Position> {
    let window = app
        .get_webview_window("floating")
        .ok_or(tauri::Error::WindowNotFound)?;
    let position = window.outer_position()?;
    let size = window.outer_size()?;
    let screens = screens(&window)?;
    let preferred = *state.screen.lock().unwrap();
    let Some(index) = floating::window_screen(
        &screens,
        Rect {
            x: position.x,
            y: position.y,
            width: size.width,
            height: size.height,
        },
        preferred,
    ) else {
        return Ok(Position {
            x: position.x,
            y: position.y,
        });
    };
    let screen = screens[index];
    *state.screen.lock().unwrap() = Some(screen.key());
    let (x, y) = floating::snap_position(screen, position.x, position.y);
    if position.x != x || position.y != y {
        window.set_position(PhysicalPosition::new(x, y))?;
    }
    Ok(Position { x, y })
}
pub fn queue_snap(app: &AppHandle) {
    let state = app.state::<WindowState>();
    // set_position can dispatch window events while its caller holds the lock.
    // The UI thread must never wait for that caller.
    let Ok(drag) = state.drag.try_lock() else {
        return;
    };
    if drag.is_some() {
        return;
    }
    drop(drag);
    let generation = state.snap_generation.fetch_add(1, Ordering::Relaxed) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let position = {
            let state = app.state::<WindowState>();
            let drag = state.drag.lock().unwrap();
            if state.snap_generation.load(Ordering::Relaxed) != generation || drag.is_some() {
                return;
            }
            snap_locked(&app, &state)
        };
        if let Ok(position) = position {
            let context = app.state::<AppContext>();
            let mut local = context.local.lock().await;
            let old = local.preferences();
            if old
                .position
                .as_ref()
                .is_none_or(|p| p.x != position.x || p.y != position.y)
            {
                let mut next = old;
                next.position = Some(position);
                let _ = local.set_preferences(next);
            }
        }
    });
}
