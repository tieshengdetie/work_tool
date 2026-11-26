use crate::models::AppResult;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use tauri::AppHandle;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TapKey {
    Control,
    Shift,
    Alt,
    Meta,
}

#[derive(Clone, Copy)]
pub enum TapDestination {
    Launcher,
    Clipboard,
}

#[derive(Default)]
pub struct Bindings {
    launcher: Option<TapKey>,
    clipboard: Option<TapKey>,
}

impl Bindings {
    fn destination(&self, key: TapKey) -> Option<TapDestination> {
        if self.launcher == Some(key) {
            Some(TapDestination::Launcher)
        } else if self.clipboard == Some(key) {
            Some(TapDestination::Clipboard)
        } else {
            None
        }
    }

    #[cfg(any(target_os = "macos", windows, test))]
    fn update(
        &self,
        gesture: &mut gesture::DoubleTap,
        event: Option<(TapKey, u16, bool)>,
        now: std::time::Instant,
    ) -> Option<TapDestination> {
        let key = event.map(|(key, _, _)| key);
        let destination = key.and_then(|key| self.destination(key));
        gesture
            .update(destination.and(key), event, now)
            .then_some(destination)
            .flatten()
    }
}

#[derive(Default)]
pub struct ShortcutTap {
    bindings: Arc<Mutex<Bindings>>,
    started: Mutex<bool>,
}

impl ShortcutTap {
    pub fn prepare(
        &self,
        app: &AppHandle,
        key: Option<TapKey>,
        interactive: bool,
    ) -> AppResult<()> {
        if key.is_none() {
            return Ok(());
        }
        let mut started = self.started.lock().unwrap();
        if !*started {
            platform::start(app.clone(), Arc::clone(&self.bindings), interactive)?;
            *started = true;
        }
        Ok(())
    }

    pub fn set_launcher(&self, key: Option<TapKey>) {
        self.bindings.lock().unwrap().launcher = key;
    }

    pub fn set_clipboard(&self, key: Option<TapKey>) {
        self.bindings.lock().unwrap().clipboard = key;
    }

    pub fn launcher_key(&self) -> Option<TapKey> {
        self.bindings.lock().unwrap().launcher
    }
}

#[cfg(any(target_os = "macos", windows))]
fn dispatch(app: &AppHandle, destination: TapDestination) {
    match destination {
        TapDestination::Launcher => crate::windows::show_launcher_from_double_tap(app),
        TapDestination::Clipboard => crate::clipboard::dispatch_double_tap(app, None),
    }
}

#[cfg(any(target_os = "macos", windows, test))]
mod gesture {
    use super::TapKey;
    use std::time::{Duration, Instant};

    #[derive(Default)]
    pub struct DoubleTap {
        key: Option<TapKey>,
        pressed: Option<(u16, Instant)>,
        released: Option<(u16, Instant)>,
    }

    impl DoubleTap {
        pub fn update(
            &mut self,
            selected: Option<TapKey>,
            event: Option<(TapKey, u16, bool)>,
            now: Instant,
        ) -> bool {
            if self.key != selected {
                *self = Self {
                    key: selected,
                    ..Self::default()
                };
            }
            let Some((_, code, down)) = event.filter(|(key, _, _)| Some(*key) == selected) else {
                self.pressed = None;
                self.released = None;
                return false;
            };
            if down {
                match self.pressed {
                    None => self.pressed = Some((code, now)),
                    Some((held, _)) if held != code => {
                        self.pressed = None;
                        self.released = None;
                    }
                    _ => {}
                }
                return false;
            }
            let Some((pressed_code, pressed_at)) = self.pressed.take() else {
                return false;
            };
            if pressed_code != code || now.duration_since(pressed_at) > Duration::from_millis(300) {
                self.released = None;
                return false;
            }
            if self.released.is_some_and(|(previous, timestamp)| {
                previous == code && now.duration_since(timestamp) <= Duration::from_millis(420)
            }) {
                self.released = None;
                return true;
            }
            self.released = Some((code, now));
            false
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn fires_once_on_the_second_release_of_the_same_key() {
            let mut gesture = DoubleTap::default();
            let start = Instant::now();
            for (offset, down, expected) in [
                (0, true, false),
                (40, false, false),
                (160, true, false),
                (190, true, false),
                (200, false, true),
                (240, true, false),
                (280, false, false),
            ] {
                assert_eq!(
                    gesture.update(
                        Some(TapKey::Control),
                        Some((TapKey::Control, 1, down)),
                        start + Duration::from_millis(offset)
                    ),
                    expected
                );
            }
        }

        #[test]
        fn ignores_chords_slow_taps_and_alternating_sides() {
            let mut gesture = DoubleTap::default();
            let start = Instant::now();
            for (offset, input) in [
                (0, Some((TapKey::Shift, 1, true))),
                (40, Some((TapKey::Shift, 1, false))),
                (100, None),
                (150, Some((TapKey::Shift, 1, true))),
                (200, Some((TapKey::Shift, 1, false))),
                (300, Some((TapKey::Shift, 2, true))),
                (350, Some((TapKey::Shift, 2, false))),
                (600, Some((TapKey::Shift, 2, true))),
                (950, Some((TapKey::Shift, 2, false))),
            ] {
                assert!(!gesture.update(
                    Some(TapKey::Shift),
                    input,
                    start + Duration::from_millis(offset)
                ));
            }
        }

        #[test]
        fn routes_launcher_and_clipboard_gestures_independently() {
            use super::super::{Bindings, TapDestination};
            let bindings = Bindings {
                launcher: Some(TapKey::Alt),
                clipboard: Some(TapKey::Control),
            };
            let mut gesture = DoubleTap::default();
            let start = Instant::now();
            let mut update = |offset, key, down| {
                bindings.update(
                    &mut gesture,
                    Some((key, 1, down)),
                    start + Duration::from_millis(offset),
                )
            };
            assert!(update(0, TapKey::Control, true).is_none());
            assert!(update(20, TapKey::Control, false).is_none());
            assert!(update(40, TapKey::Alt, true).is_none());
            assert!(update(60, TapKey::Alt, false).is_none());
            assert!(update(80, TapKey::Alt, true).is_none());
            assert!(matches!(
                update(100, TapKey::Alt, false),
                Some(TapDestination::Launcher)
            ));
            assert!(update(120, TapKey::Control, true).is_none());
            assert!(update(140, TapKey::Control, false).is_none());
            assert!(update(160, TapKey::Control, true).is_none());
            assert!(matches!(
                update(180, TapKey::Control, false),
                Some(TapDestination::Clipboard)
            ));
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{gesture::DoubleTap, *};
    use core_foundation::runloop::CFRunLoop;
    use core_graphics::event::{
        CGEventFlags as Flags, CGEventTap, CGEventTapLocation, CGEventTapOptions,
        CGEventTapPlacement, CGEventType, CallbackResult, EventField, KeyCode,
    };
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGPreflightListenEventAccess() -> bool;
        fn CGRequestListenEventAccess() -> bool;
    }

    pub fn start(
        app: AppHandle,
        bindings: Arc<Mutex<Bindings>>,
        interactive: bool,
    ) -> AppResult<()> {
        if !unsafe { CGPreflightListenEventAccess() }
            && (!interactive || !unsafe { CGRequestListenEventAccess() })
        {
            return Err(
                "请在 macOS「隐私与安全性 → 输入监控」中允许 WorkTool，然后重新打开应用并保存设置"
                    .into(),
            );
        }
        let (ready, result) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("worktool-double-tap".into())
            .spawn(move || {
                let gesture = Mutex::new(DoubleTap::default());
                let tap = CGEventTap::new(
                    CGEventTapLocation::Session,
                    CGEventTapPlacement::TailAppendEventTap,
                    CGEventTapOptions::ListenOnly,
                    vec![CGEventType::FlagsChanged, CGEventType::KeyDown],
                    move |_, kind, event| {
                        let key_event = if matches!(kind, CGEventType::FlagsChanged) {
                            modifier(
                                event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE)
                                    as u16,
                                event.get_flags(),
                            )
                        } else {
                            None
                        };
                        let destination = bindings.lock().unwrap().update(
                            &mut gesture.lock().unwrap(),
                            key_event,
                            Instant::now(),
                        );
                        if let Some(destination) = destination {
                            dispatch(&app, destination);
                        }
                        CallbackResult::Keep
                    },
                );
                let Ok(tap) = tap else { return };
                let Ok(source) = tap.mach_port().create_runloop_source(0) else {
                    return;
                };
                CFRunLoop::get_current().add_source(&source, unsafe {
                    core_foundation::runloop::kCFRunLoopCommonModes
                });
                tap.enable();
                if ready.send(()).is_ok() {
                    CFRunLoop::run_current();
                }
            })
            .map_err(|_| "无法启动双击快捷键监听")?;
        result
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| "无法启动双击快捷键，请检查输入监控权限".into())
    }

    fn modifier(code: u16, flags: Flags) -> Option<(TapKey, u16, bool)> {
        let (key, group) = match code {
            KeyCode::CONTROL | KeyCode::RIGHT_CONTROL => {
                (TapKey::Control, Flags::CGEventFlagControl)
            }
            KeyCode::SHIFT | KeyCode::RIGHT_SHIFT => (TapKey::Shift, Flags::CGEventFlagShift),
            KeyCode::OPTION | KeyCode::RIGHT_OPTION => (TapKey::Alt, Flags::CGEventFlagAlternate),
            KeyCode::COMMAND | KeyCode::RIGHT_COMMAND => (TapKey::Meta, Flags::CGEventFlagCommand),
            _ => return None,
        };
        let modifiers = Flags::CGEventFlagControl
            | Flags::CGEventFlagShift
            | Flags::CGEventFlagAlternate
            | Flags::CGEventFlagCommand
            | Flags::CGEventFlagSecondaryFn;
        if flags.intersects(modifiers - group) {
            return None;
        }
        Some((key, code, flags.contains(group)))
    }
}

#[cfg(windows)]
mod platform {
    use super::{gesture::DoubleTap, *};
    use std::{
        cell::RefCell,
        sync::mpsc,
        time::{Duration, Instant},
    };
    use windows::Win32::{
        Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RCONTROL, VK_RMENU,
                VK_RSHIFT, VK_RWIN,
            },
            WindowsAndMessaging::{
                CallNextHookEx, GetMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
                KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP,
                WM_SYSKEYDOWN, WM_SYSKEYUP,
            },
        },
    };

    thread_local! {
        static CONTEXT: RefCell<Option<(AppHandle, Arc<Mutex<Bindings>>, DoubleTap)>> =
            const { RefCell::new(None) };
    }

    const MODIFIERS: [(u16, TapKey); 8] = [
        (VK_LCONTROL.0, TapKey::Control),
        (VK_RCONTROL.0, TapKey::Control),
        (VK_LSHIFT.0, TapKey::Shift),
        (VK_RSHIFT.0, TapKey::Shift),
        (VK_LMENU.0, TapKey::Alt),
        (VK_RMENU.0, TapKey::Alt),
        (VK_LWIN.0, TapKey::Meta),
        (VK_RWIN.0, TapKey::Meta),
    ];

    pub fn start(app: AppHandle, bindings: Arc<Mutex<Bindings>>, _: bool) -> AppResult<()> {
        let (ready, result) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("worktool-double-tap".into())
            .spawn(move || {
                CONTEXT
                    .with(|slot| *slot.borrow_mut() = Some((app, bindings, DoubleTap::default())));
                let Ok(module) = (unsafe { GetModuleHandleW(windows::core::PCWSTR::null()) })
                else {
                    return;
                };
                let Ok(hook) = (unsafe {
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(HINSTANCE(module.0)), 0)
                }) else {
                    return;
                };
                if ready.send(()).is_ok() {
                    let mut message = MSG::default();
                    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {}
                }
                let _ = unsafe { UnhookWindowsHookEx(hook) };
            })
            .map_err(|_| "无法启动双击快捷键监听")?;
        result
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| "无法启动双击快捷键监听".into())
    }

    unsafe extern "system" fn on_key(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
        if code == 0
            && matches!(
                message.0 as u32,
                WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP
            )
        {
            let event = unsafe { &*(data.0 as *const KBDLLHOOKSTRUCT) };
            if event.flags.0 & LLKHF_INJECTED.0 == 0 {
                CONTEXT.with(|slot| {
                    if let Some((app, bindings, gesture)) = slot.borrow_mut().as_mut() {
                        let vk = event.vkCode as u16;
                        let down = matches!(message.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                        let event = MODIFIERS
                            .iter()
                            .find(|(key, _)| *key == vk)
                            .filter(|_| {
                                !MODIFIERS.iter().any(|(key, _)| {
                                    *key != vk && (unsafe { GetAsyncKeyState(i32::from(*key)) }) < 0
                                })
                            })
                            .map(|(_, key)| (*key, vk, down));
                        let destination =
                            bindings
                                .lock()
                                .unwrap()
                                .update(gesture, event, Instant::now());
                        if let Some(destination) = destination {
                            dispatch(app, destination);
                        }
                    }
                });
            }
        }
        unsafe { CallNextHookEx(None, code, message, data) }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod platform {
    use super::*;
    pub fn start(_: AppHandle, _: Arc<Mutex<Bindings>>, _: bool) -> AppResult<()> {
        Err("当前系统暂不支持双击修饰键".into())
    }
}
