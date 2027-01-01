pub(super) mod foreground;

use super::*;
use ::windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WAIT_FAILED, WPARAM},
        System::{
            Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
            LibraryLoader::GetModuleHandleW,
            RemoteDesktop::{
                NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification,
                WTSUnRegisterSessionNotification,
            },
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};
const WORK: u32 = WM_APP + 1;
const DISPLAYS: u32 = WM_APP + 2;
const SESSION: u32 = WM_APP + 3;
const POWER: u32 = WM_APP + 4;
const END_SESSION: u32 = WM_APP + 5;

#[derive(Default)]
struct Session {
    locked: bool,
    disconnected: bool,
    sleeping: bool,
}

impl Session {
    fn display_event(&mut self, message: u32, event: u32) -> Option<bool> {
        match (message, event) {
            (DISPLAYS, _) => {}
            (SESSION, WTS_SESSION_LOCK) => self.locked = true,
            (SESSION, WTS_SESSION_UNLOCK) => self.locked = false,
            (SESSION, WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT) => self.disconnected = true,
            (SESSION, WTS_CONSOLE_CONNECT | WTS_REMOTE_CONNECT) => self.disconnected = false,
            (POWER, PBT_APMSUSPEND) => self.sleeping = true,
            (POWER, PBT_APMRESUMEAUTOMATIC) => self.sleeping = false,
            // User activity can announce the same wake again after an automatic resume.
            (POWER, PBT_APMRESUMESUSPEND) if self.sleeping => self.sleeping = false,
            _ => return None,
        }
        Some(self.locked || self.disconnected || self.sleeping)
    }
}

pub(super) struct Dispatcher(pub(super) HWND);
impl Drop for Dispatcher {
    fn drop(&mut self) {
        unsafe {
            let _ = WTSUnRegisterSessionNotification(self.0);
            let _ = DestroyWindow(self.0);
        }
    }
}
pub(super) struct Com;
impl Drop for Com {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

impl Dispatcher {
    pub(super) fn set(&self, id: usize, ms: u32) {
        unsafe {
            SetTimer(Some(self.0), id, ms, None);
        }
    }
    pub(super) fn cancel(&self, id: usize) {
        unsafe {
            let _ = KillTimer(Some(self.0), id);
        }
    }
}
pub(super) fn open_directory(dispatcher: &Dispatcher, root: &std::path::Path) -> Result<Reply> {
    lifecycle::open(&root.to_string_lossy(), dispatcher.0)
}
pub(super) fn dispatch(runtime: &mut Runtime) -> Result<()> {
    let mut message = MSG::default();
    let mut session = Session::default();
    while !runtime.stopped {
        if let Some(deadline) = runtime.next_gamepad_poll {
            let now = Instant::now();
            if now >= deadline && runtime.poll_gamepads() {
                runtime.refresh();
            }
            // Check the deadline even when high-rate Raw Input keeps the queue nonempty.
            if !unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                if let Some(deadline) = runtime.next_gamepad_poll {
                    let wait = deadline.saturating_duration_since(Instant::now());
                    let timeout = wait.as_millis().saturating_add(1) as u32;
                    let result = unsafe {
                        MsgWaitForMultipleObjectsEx(None, timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
                    };
                    ensure!(result != WAIT_FAILED, "Windows input wait failed");
                }
                continue;
            }
        } else {
            let result = unsafe { GetMessageW(&mut message, None, 0, 0) }.0;
            ensure!(result != -1, "Windows message dispatch failed");
        }
        if message.message == WM_QUIT {
            break;
        }
        if message.hwnd == runtime.dispatcher.0 {
            match message.message {
                WORK => {
                    for _ in 0..32 {
                        if let Ok(event) = runtime.events.try_recv() {
                            runtime.event(event);
                        } else {
                            break;
                        }
                        if runtime.stopped {
                            break;
                        }
                    }
                }
                WM_INPUT => {
                    let mut changed = false;
                    let _ = input::read(message.lParam, |event| {
                        changed |= runtime.input_event(event);
                    });
                    if changed {
                        runtime.refresh();
                    }
                    unsafe {
                        DefWindowProcW(
                            message.hwnd,
                            message.message,
                            message.wParam,
                            message.lParam,
                        );
                    }
                }
                WM_INPUT_DEVICE_CHANGE => {
                    if message.wParam.0 == 2 {
                        runtime.app.remove_input_device(
                            InputSource::KeyboardMouse,
                            message.lParam.0 as u64,
                        );
                        runtime.refresh();
                    }
                }
                WM_TIMER => runtime.timer(message.wParam.0),
                widget::presence::CHANGED => {
                    if let Some(watch) = &runtime.game_bar.window_presence {
                        let watching = watch.rearm().is_ok();
                        let open = watching && watch.is_open();
                        if runtime.app.status.widget.window_open != open {
                            runtime.app.status.widget.window_open = open;
                            runtime.app.changed(None, false);
                        }
                        if !watching {
                            runtime.game_bar.window_presence = None;
                        }
                    }
                }
                DISPLAYS | SESSION | POWER => {
                    let Some(suspended) =
                        session.display_event(message.message, message.wParam.0 as u32)
                    else {
                        continue;
                    };
                    runtime.suspended = suspended;
                    runtime.displays();
                    if message.message != DISPLAYS && !suspended {
                        runtime.sample_foreground();
                    }
                    if !suspended {
                        runtime.sample_cursor();
                    }
                    runtime.refresh();
                    runtime.app.changed(None, false);
                }
                END_SESSION => {
                    let _ = runtime.save(None, SaveNext::Quit { tray: false });
                }
                WM_CLOSE => runtime.tray_action(tray::Action::Quit),
                _ => unsafe {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                },
            }
        } else if message.message == foreground::CURSOR_CHANGED && message.hwnd.is_invalid() {
            if !runtime.suspended && runtime.sample_cursor() {
                runtime.app.changed(None, false);
                runtime.refresh();
            }
        } else if message.message == foreground::CHANGED && message.hwnd.is_invalid() {
            if !runtime.suspended && runtime.sample_foreground() {
                runtime.refresh();
            }
        } else {
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
    Ok(())
}
impl Runtime {
    pub(super) fn ensure_widget(&mut self) -> Result<()> {
        if self.game_bar.widget.is_none() {
            self.connect_widget(widget::installed(self.game_bar.channel)?)?;
            ensure!(
                self.game_bar.widget.is_some(),
                "{}",
                self.widget_unavailable()
            );
            self.app.changed(None, false);
        }
        Ok(())
    }

    pub(super) fn connect_widget(&mut self, package: Option<widget::Package>) -> Result<()> {
        let Some(package) = package else {
            return Ok(());
        };
        let identity = Identity::current()?;
        let session = identity.session;
        let wake = self.wake.clone();
        self.game_bar.widget = Some(Widget::start(identity, package, move |status| {
            wake.complete(Event::Widget(status))
        })?);
        self.app.status.widget.installed = true;
        if self.app.status.render_error == self.game_bar.start_error {
            self.app.status.render_error = None;
        }
        self.game_bar.start_error = None;
        if let Some(channel) = self.game_bar.channel {
            self.game_bar.window_presence = widget::presence::WindowPresence::for_package(
                channel.widget_family(),
                session,
                self.dispatcher.0,
            )
            .ok();
            self.app.status.widget.window_open = self
                .game_bar
                .window_presence
                .as_ref()
                .is_some_and(|w| w.is_open());
        }
        Ok(())
    }

    pub(super) fn widget_error(&mut self, error: anyhow::Error) {
        self.game_bar.start_error = Some(format!("{error:#}"));
        self.app
            .status
            .render_error
            .clone_from(&self.game_bar.start_error);
    }

    pub(super) fn widget_unavailable(&self) -> &str {
        self.game_bar
            .start_error
            .as_deref()
            .unwrap_or(WidgetStatus::SETUP_REQUIRED)
    }

    pub(super) fn displays(&mut self) {
        self.app.reset_input();
        self.game_bar.center = true;
        self.failed_render.clear();
        self.invalidate_output_geometry();
        match enumerate_monitors() {
            Ok(monitors) => self.app.status.monitors = monitors,
            Err(error) => {
                self.app.status.monitors.clear();
                self.app.status.render_error = Some(error.to_string());
            }
        }
    }
}
unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let forwarded = match message {
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => Some(DISPLAYS),
        WM_WTSSESSION_CHANGE => Some(SESSION),
        WM_POWERBROADCAST => Some(POWER),
        WM_ENDSESSION if wparam.0 != 0 => Some(END_SESSION),
        _ => None,
    };
    if let Some(forwarded) = forwarded {
        unsafe {
            let _ = PostMessageW(Some(hwnd), forwarded, wparam, lparam);
        }
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

pub(super) fn initialize(options: &Options) -> Result<Com> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    }
    let _com = Com;
    if options.test_data.is_none() {
        lifecycle::migrate_user()?;
    }
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
    }
    Ok(_com)
}
pub(super) fn create_dispatcher() -> Result<Dispatcher> {
    let dispatcher = unsafe {
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: w!("CrosshairRs.Engine"),
            ..Default::default()
        };
        ensure!(
            RegisterClassW(&class) != 0,
            "Could not register the engine window"
        );
        Dispatcher(CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.lpszClassName,
            w!("crosshair-rs engine"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?)
    };

    unsafe {
        WTSRegisterSessionNotification(dispatcher.0, NOTIFY_FOR_THIS_SESSION)?;
    }
    Ok(dispatcher)
}
impl Wake {
    pub(super) fn post(&self) -> bool {
        unsafe { PostMessageW(Some(HWND(self.hwnd as *mut _)), WORK, WPARAM(0), LPARAM(0)).is_ok() }
    }
}

pub(super) struct GameBar {
    pub(super) widget: Option<Widget>,
    pub(super) channel: Option<crosshair_platform::desktop::Channel>,
    window_presence: Option<widget::presence::WindowPresence>,
    start_error: Option<String>,
    pub(super) center: bool,
    pub(super) status: widget::Status,
    pub(super) clear_required: Option<u64>,
}

impl GameBar {
    pub(super) fn new(channel: Option<crosshair_platform::desktop::Channel>) -> Self {
        Self {
            widget: None,
            channel,
            window_presence: None,
            start_error: None,
            center: true,
            status: widget::Status::default(),
            clear_required: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_survives_power_changes_and_wake() {
        let mut session = Session::default();
        for (message, event, expected) in [
            (POWER, PBT_POWERSETTINGCHANGE, None),
            (SESSION, WTS_SESSION_LOCK, Some(true)),
            (POWER, PBT_APMPOWERSTATUSCHANGE, None),
            (SESSION, WTS_SESSION_REMOTE_CONTROL, None),
            (POWER, PBT_APMSUSPEND, Some(true)),
            (POWER, PBT_APMRESUMEAUTOMATIC, Some(true)),
            (POWER, PBT_APMRESUMESUSPEND, None),
            (SESSION, WTS_SESSION_UNLOCK, Some(false)),
        ] {
            assert_eq!(
                session.display_event(message, event),
                expected,
                "{message}:{event}"
            );
        }
    }

    #[test]
    fn display_changes_refresh_without_clearing_session_or_power_state() {
        let mut session = Session::default();
        for (message, event, suspended) in [
            (DISPLAYS, 0, false),
            (SESSION, WTS_CONSOLE_DISCONNECT, true),
            (SESSION, WTS_SESSION_LOCK, true),
            (SESSION, WTS_SESSION_UNLOCK, true),
            (DISPLAYS, 0, true),
            (POWER, PBT_APMSUSPEND, true),
            (SESSION, WTS_REMOTE_CONNECT, true),
            (DISPLAYS, 0, true),
            (POWER, PBT_APMRESUMESUSPEND, false),
            (SESSION, WTS_REMOTE_DISCONNECT, true),
            (SESSION, WTS_CONSOLE_CONNECT, false),
        ] {
            assert_eq!(
                session.display_event(message, event),
                Some(suspended),
                "{message}:{event}"
            );
        }
    }
}
