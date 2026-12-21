use crate::AppWindow;
use slint::ComponentHandle;
use std::{mem::size_of, os::windows::io::OwnedHandle};

use anyhow::{Result, bail};
use crosshair_platform::identity::{Identity, owned, wide};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::{
    Win32::{
        Foundation::{
            ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
        },
        Graphics::{
            Dwm::{
                DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR,
                DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
                DwmDefWindowProc, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
            },
            Gdi::{
                CreateRoundRectRgn, DeleteObject, GetMonitorInfoW, InvalidateRect,
                MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, ScreenToClient,
                SetWindowRgn,
            },
        },
        System::Threading::CreateMutexW,
        UI::{
            Controls::MARGINS,
            HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
            Input::KeyboardAndMouse::{
                IsWindowEnabled, ReleaseCapture, SetCapture, TME_LEAVE, TME_NONCLIENT,
                TRACKMOUSEEVENT, TrackMouseEvent,
            },
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, PCWSTR},
};

const CAPTION_PRESS: PCWSTR = windows::core::w!("crosshair-rs.caption-press");

pub struct Instance {
    _mutex: OwnedHandle,
}

impl Instance {
    pub fn acquire(scope: &str) -> Result<Option<Self>> {
        let identity = Identity::current()?;
        let name = wide(&format!(
            "Local\\crosshair-rs.editor.{}.{}.{}",
            identity.user_sid, identity.session, scope
        ));
        let mutex = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr()))? };
        let existing = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let mutex = unsafe { owned(mutex) };
        if existing {
            let property = wide(&format!("crosshair-rs.editor.scope.{scope}"));
            unsafe {
                let _ = EnumWindows(Some(focus_existing), LPARAM(property.as_ptr() as isize));
            }
            return Ok(None);
        }
        Ok(Some(Self { _mutex: mutex }))
    }
}

unsafe extern "system" fn focus_existing(hwnd: HWND, scope: LPARAM) -> BOOL {
    unsafe {
        if GetPropW(hwnd, PCWSTR(scope.0 as *const u16)).is_invalid() {
            return true.into();
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if let (Ok(current), Ok(peer)) = (Identity::current(), Identity::process(pid))
            && current
                .verify_peer(&peer, &["crosshair-editor.exe"])
                .is_ok()
        {
            focus(hwnd);
            return false.into();
        }
        true.into()
    }
}

pub type Owner = HWND;

pub fn owner(ui: AppWindow) -> Result<Owner> {
    handle(ui.window())
}

pub fn window_attributes(
    attributes: slint::winit_030::winit::window::WindowAttributes,
) -> slint::winit_030::winit::window::WindowAttributes {
    use slint::winit_030::winit::{
        platform::windows::{IconExtWindows, WindowAttributesExtWindows},
        window::Icon,
    };
    attributes
        .with_transparent(true)
        .with_taskbar_icon(Icon::from_resource(1, None).ok())
}

pub fn handle(window: &slint::Window) -> Result<HWND> {
    match window.window_handle().window_handle()?.as_raw() {
        RawWindowHandle::Win32(handle) => Ok(HWND(handle.hwnd.get() as *mut _)),
        _ => bail!("The editor requires a Windows window"),
    }
}

pub fn install(window: &slint::Window, scope: &str) -> Result<()> {
    let hwnd = handle(window)?;
    unsafe {
        let property = wide(&format!("crosshair-rs.editor.scope.{scope}"));
        SetPropW(
            hwnd,
            PCWSTR(property.as_ptr()),
            Some(windows::Win32::Foundation::HANDLE(std::ptr::dangling_mut())),
        )?;
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        SetWindowLongPtrW(hwnd, GWL_STYLE, style & !(WS_CAPTION.0 as isize));
        let dark = BOOL(1);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const BOOL).cast(),
            size_of::<BOOL>() as u32,
        );
        let corners = DWMWCP_ROUND.0;
        let native_corners = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corners as *const i32).cast(),
            size_of::<i32>() as u32,
        )
        .is_ok();
        if !SetWindowSubclass(
            hwnd,
            Some(procedure),
            0x435248,
            usize::from(!native_corners),
        )
        .as_bool()
        {
            bail!("Could not enable native window controls");
        }
        extend_frame(hwnd);
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
        )?;
        crate::app::work_area_changed(hwnd);
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(
            MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        )
        .as_bool()
        {
            let mut rect = RECT::default();
            GetWindowRect(hwnd, &mut rect)?;
            let width = (rect.right - rect.left).min(monitor.rcWork.right - monitor.rcWork.left);
            let height = (rect.bottom - rect.top).min(monitor.rcWork.bottom - monitor.rcWork.top);
            let x = rect
                .left
                .clamp(monitor.rcWork.left, monitor.rcWork.right - width);
            let y = rect
                .top
                .clamp(monitor.rcWork.top, monitor.rcWork.bottom - height);
            SetWindowPos(hwnd, None, x, y, width, height, SWP_NOZORDER)?;
        }
        if !native_corners {
            round_legacy_frame(hwnd);
        }
    }
    Ok(())
}

pub fn focus(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

pub(crate) fn set_theme(ui: &AppWindow, choice: crosshair_core::AppTheme) {
    let theme = ui.global::<crate::Theme>();
    if theme.get_selected() != choice as i32 {
        theme.set_selected(choice as i32);
        apply_colors(ui);
    }
}

pub(crate) fn apply_colors(ui: &AppWindow) {
    let theme = ui.global::<crate::Theme>();
    let Ok(hwnd) = handle(ui.window()) else {
        return;
    };
    for (attribute, color) in [
        (DWMWA_BORDER_COLOR, theme.get_border()),
        (DWMWA_CAPTION_COLOR, theme.get_surface()),
        (DWMWA_TEXT_COLOR, theme.get_text()),
    ] {
        let value = u32::from_le_bytes([color.red(), color.green(), color.blue(), 0]);
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                attribute,
                (&value as *const u32).cast(),
                size_of::<u32>() as u32,
            );
        }
    }
}

fn extend_frame(hwnd: HWND) {
    // DWM retains the rounded outer edge around the custom client header.
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(
            hwnd,
            &MARGINS {
                cxLeftWidth: 1,
                cxRightWidth: 1,
                cyTopHeight: (48 * GetDpiForWindow(hwnd).max(96) / 96) as i32,
                cyBottomHeight: 1,
            },
        );
    }
}
pub fn caption_action(hwnd: HWND, action: &str) -> Result<()> {
    unsafe {
        match action {
            "window-minimize" => {
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
            }
            "window-maximize" => {
                let _ = ShowWindow(
                    hwnd,
                    if IsZoomed(hwnd).as_bool() {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    },
                );
            }
            "window-close" => {
                PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))?;
            }
            _ => bail!("Unknown window action"),
        }
    }
    Ok(())
}

pub fn pointer_position(hwnd: HWND) -> Result<[f32; 2]> {
    let mut point = windows::Win32::Foundation::POINT::default();
    unsafe {
        GetCursorPos(&mut point)?;
        anyhow::ensure!(
            windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut point).as_bool(),
            "Could not locate the pointer in the editor"
        );
    }
    Ok([point.x as f32, point.y as f32])
}
pub fn work_area(hwnd: HWND) -> Result<[f32; 2]> {
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        anyhow::ensure!(
            GetMonitorInfoW(
                MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
                &mut monitor
            )
            .as_bool(),
            "Could not read the monitor work area"
        );
        let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
        Ok([
            (monitor.rcWork.right - monitor.rcWork.left) as f32 / scale,
            (monitor.rcWork.bottom - monitor.rcWork.top) as f32 / scale,
        ])
    }
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    use_corner_region: usize,
) -> LRESULT {
    unsafe {
        // Winit requeues WM_PAINT while its event handler is inside a modal
        // dialog. Consume those paints so the shell can run its folder timers.
        if message == WM_PAINT && !IsWindowEnabled(hwnd).as_bool() {
            return DefWindowProcW(hwnd, message, wparam, lparam);
        }
        if message == WM_ENABLE && wparam.0 != 0 {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        // Keep Winit's activation bookkeeping without painting a native caption over Slint.
        if message == WM_NCACTIVATE && !IsIconic(hwnd).as_bool() {
            return DefSubclassProc(hwnd, message, wparam, LPARAM(-1));
        }
        if message == WM_NCPAINT {
            return LRESULT(0);
        }
        // Native hit codes retain Snap; custom bounds need their own press/release tracking.
        if message == WM_NCLBUTTONDOWN
            && matches!(wparam.0 as u32, HTMINBUTTON | HTMAXBUTTON | HTCLOSE)
        {
            if SetPropW(hwnd, CAPTION_PRESS, Some(HANDLE(wparam.0 as *mut _))).is_ok() {
                let _ = SetCapture(hwnd);
            }
            return LRESULT(0);
        }
        if matches!(message, WM_LBUTTONUP | WM_NCLBUTTONUP) {
            let pressed = RemovePropW(hwnd, CAPTION_PRESS).map_or(0, |value| value.0 as u32);
            if pressed != 0 {
                let _ = ReleaseCapture();
                let mut cursor = POINT::default();
                let mut client = RECT::default();
                if GetCursorPos(&mut cursor).is_ok()
                    && ScreenToClient(hwnd, &mut cursor).as_bool()
                    && GetClientRect(hwnd, &mut client).is_ok()
                {
                    let hit = caption_hit_test(
                        cursor.x,
                        cursor.y,
                        client.right,
                        GetDpiForWindow(hwnd).max(96) as f32 / 96.0,
                    );
                    if let Some(action) = caption_release(pressed, hit) {
                        let _ = caption_action(hwnd, action);
                    }
                }
                return LRESULT(0);
            }
        }
        if matches!(message, WM_CAPTURECHANGED | WM_CANCELMODE | WM_NCDESTROY)
            && RemovePropW(hwnd, CAPTION_PRESS).is_ok()
            && message == WM_CANCELMODE
        {
            let _ = ReleaseCapture();
        }
        // Keep native caption hit testing, hover states, Snap and system actions.
        let mut result = LRESULT(0);
        if DwmDefWindowProc(hwnd, message, wparam, lparam, &mut result).as_bool()
            && message != WM_NCHITTEST
        {
            return result;
        }
        match message {
            WM_NCMOUSEMOVE => {
                let hover = match wparam.0 as u32 {
                    HTMINBUTTON => 0,
                    HTMAXBUTTON => 1,
                    HTCLOSE => 2,
                    _ => -1,
                };
                crate::app::caption_hover_changed(hover);
                let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE | TME_NONCLIENT,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                });
            }
            WM_NCMOUSELEAVE | WM_MOUSEMOVE => crate::app::caption_hover_changed(-1),
            WM_ACTIVATE => {
                crate::app::caption_hover_changed(-1);
                extend_frame(hwnd);
            }
            WM_SIZE => {
                crate::app::window_maximized_changed(IsZoomed(hwnd).as_bool());
                if use_corner_region != 0 {
                    round_legacy_frame(hwnd);
                }
            }
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
                crate::app::system_appearance_changed();
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED => {
                extend_frame(hwnd);
                crate::app::work_area_changed(hwnd);
            }
            WM_GETMINMAXINFO => {
                let mut monitor = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(
                    MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
                    &mut monitor,
                )
                .as_bool()
                {
                    let width = monitor.rcWork.right - monitor.rcWork.left;
                    let height = monitor.rcWork.bottom - monitor.rcWork.top;
                    let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
                    let info = &mut *(lparam.0 as *mut MINMAXINFO);
                    // The outer HWND must also stop at the taskbar, not just the painted client.
                    info.ptMaxPosition = POINT {
                        x: monitor.rcWork.left - monitor.rcMonitor.left,
                        y: monitor.rcWork.top - monitor.rcMonitor.top,
                    };
                    info.ptMaxSize = POINT {
                        x: width,
                        y: height,
                    };
                    info.ptMinTrackSize.x = width.min((960.0 * scale).round() as i32);
                    info.ptMinTrackSize.y = height.min((640.0 * scale).round() as i32);
                    return LRESULT(0);
                }
            }
            WM_NCCALCSIZE => {
                // Both message forms must exclude the native frame from our custom header.
                let client = if wparam.0 == 0 {
                    &mut *(lparam.0 as *mut RECT)
                } else {
                    &mut (*(lparam.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0]
                };
                if IsZoomed(hwnd).as_bool() {
                    let mut monitor = MONITORINFO {
                        cbSize: size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    if GetMonitorInfoW(
                        MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
                        &mut monitor,
                    )
                    .as_bool()
                    {
                        *client = monitor.rcWork;
                    }
                }
                return LRESULT(0);
            }
            WM_NCHITTEST => {
                let mut rect = RECT::default();
                if GetWindowRect(hwnd, &mut rect).is_ok() {
                    let x = (lparam.0 as u16 as i16) as i32 - rect.left;
                    let y = ((lparam.0 >> 16) as u16 as i16) as i32 - rect.top;
                    let width = rect.right - rect.left;
                    let height = rect.bottom - rect.top;
                    let dpi = GetDpiForWindow(hwnd).max(96);
                    let border = GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi)
                        + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                    let mut client = RECT::default();
                    let mut point = POINT {
                        x: x + rect.left,
                        y: y + rect.top,
                    };
                    if GetClientRect(hwnd, &mut client).is_ok()
                        && ScreenToClient(hwnd, &mut point).as_bool()
                    {
                        let scale = dpi as f32 / 96.0;
                        let caption = caption_hit_test(point.x, point.y, client.right, scale);
                        if matches!(caption, HTMINBUTTON | HTMAXBUTTON | HTCLOSE) {
                            return LRESULT(caption as isize);
                        }
                        result = LRESULT(caption as isize);
                    }
                    let hit =
                        resize_hit_test(x, y, width, height, border, IsZoomed(hwnd).as_bool());
                    return if hit == HTCLIENT {
                        result
                    } else {
                        LRESULT(hit as isize)
                    };
                }
            }
            // Winit injects a dummy mouse move for captions, which cancels our native drag loop.
            WM_NCLBUTTONDOWN if wparam.0 == HTCAPTION as usize => {
                return DefWindowProcW(hwnd, message, wparam, lparam);
            }
            WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(hwnd, Some(procedure), id);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, message, wparam, lparam)
    }
}

unsafe fn round_legacy_frame(hwnd: HWND) {
    unsafe {
        if IsZoomed(hwnd).as_bool() {
            SetWindowRgn(hwnd, None, true);
        } else {
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_ok() {
                let diameter = (16 * GetDpiForWindow(hwnd).max(96) / 96) as i32;
                let region = CreateRoundRectRgn(
                    0,
                    0,
                    rect.right - rect.left + 1,
                    rect.bottom - rect.top + 1,
                    diameter,
                    diameter,
                );
                // Windows owns the region after a successful assignment.
                if !region.is_invalid() && SetWindowRgn(hwnd, Some(region), true) == 0 {
                    let _ = DeleteObject(region.into());
                }
            }
        }
    }
}

fn resize_hit_test(x: i32, y: i32, width: i32, height: i32, border: i32, maximized: bool) -> u32 {
    if !maximized {
        let left = x < border;
        let right = x >= width - border;
        let top = y < border;
        let bottom = y >= height - border;
        match (left, right, top, bottom) {
            (true, _, true, _) => return HTTOPLEFT,
            (_, true, true, _) => return HTTOPRIGHT,
            (true, _, _, true) => return HTBOTTOMLEFT,
            (_, true, _, true) => return HTBOTTOMRIGHT,
            (true, _, _, _) => return HTLEFT,
            (_, true, _, _) => return HTRIGHT,
            (_, _, true, _) => return HTTOP,
            (_, _, _, true) => return HTBOTTOM,
            _ => {}
        }
    }
    HTCLIENT
}

fn caption_hit_test(x: i32, y: i32, width: i32, scale: f32) -> u32 {
    let from_right = (width - x) as f32 / scale;
    if y >= 0 && (y as f32) < 48.0 * scale && from_right > 0.0 && from_right <= 138.0 {
        let index = ((from_right / 46.0).ceil() as usize - 1).min(2);
        return [HTCLOSE, HTMAXBUTTON, HTMINBUTTON][index];
    }
    let logical_x = x as f32 / scale;
    let logical_y = y as f32 / scale;
    let logical_width = width as f32 / scale;
    // The 440px controls group matches shell/titlebar.slint. Windows owns the
    // remaining caption so a native move loop cannot strand a Slint pointer grab.
    if (0.0..48.0).contains(&logical_y) && logical_x >= 0.0 && logical_x < logical_width - 440.0 {
        return HTCAPTION;
    }
    HTCLIENT
}

fn caption_release(pressed: u32, released: u32) -> Option<&'static str> {
    if pressed != released {
        return None;
    }
    match pressed {
        HTMINBUTTON => Some("window-minimize"),
        HTMAXBUTTON => Some("window-maximize"),
        HTCLOSE => Some("window-close"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maximized_window_bounds_exclude_the_taskbar() {
        unsafe {
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                windows::core::w!("STATIC"),
                windows::core::w!("Maximized frame regression"),
                WS_OVERLAPPEDWINDOW & !WS_CAPTION,
                100,
                100,
                1280,
                800,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            assert!(SetWindowSubclass(hwnd, Some(procedure), 0x435248, 0).as_bool());
            let mut monitor = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            assert!(
                GetMonitorInfoW(
                    MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
                    &mut monitor
                )
                .as_bool()
            );
            let mut info = MINMAXINFO {
                ptMaxPosition: POINT { x: -8, y: -8 },
                ptMaxSize: POINT {
                    x: monitor.rcMonitor.right - monitor.rcMonitor.left + 16,
                    y: monitor.rcMonitor.bottom - monitor.rcMonitor.top + 16,
                },
                ptMaxTrackSize: POINT { x: 8000, y: 6000 },
                ..Default::default()
            };
            SendMessageW(
                hwnd,
                WM_GETMINMAXINFO,
                None,
                Some(LPARAM((&mut info as *mut MINMAXINFO) as isize)),
            );
            DestroyWindow(hwnd).unwrap();
            assert_eq!(
                info.ptMaxPosition,
                POINT {
                    x: monitor.rcWork.left - monitor.rcMonitor.left,
                    y: monitor.rcWork.top - monitor.rcMonitor.top,
                }
            );
            assert_eq!(
                info.ptMaxSize,
                POINT {
                    x: monitor.rcWork.right - monitor.rcWork.left,
                    y: monitor.rcWork.bottom - monitor.rcWork.top,
                }
            );
            assert_eq!(info.ptMaxTrackSize, POINT { x: 8000, y: 6000 });
        }
    }
    #[test]
    fn custom_frame_handles_native_insets_activation_and_modal_painting() {
        use windows::Win32::{
            Graphics::Gdi::GetUpdateRect, UI::Input::KeyboardAndMouse::EnableWindow,
        };
        unsafe extern "system" fn observe_native_paint(
            hwnd: HWND,
            message: u32,
            wparam: WPARAM,
            lparam: LPARAM,
            _id: usize,
            data: usize,
        ) -> LRESULT {
            unsafe {
                let observed = &mut *(data as *mut [isize; 3]);
                if message == WM_NCACTIVATE {
                    observed[0] = lparam.0;
                } else if message == WM_NCPAINT {
                    observed[1] += 1;
                } else if message == WM_PAINT {
                    observed[2] += 1;
                }
                DefSubclassProc(hwnd, message, wparam, lparam)
            }
        }
        unsafe {
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                windows::core::w!("STATIC"),
                windows::core::w!("Frame regression"),
                WS_OVERLAPPEDWINDOW & !WS_CAPTION,
                -32000,
                -32000,
                1280,
                800,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let mut observed = [0isize; 3];
            assert!(
                SetWindowSubclass(
                    hwnd,
                    Some(observe_native_paint),
                    1,
                    (&mut observed as *mut [isize; 3]) as usize,
                )
                .as_bool()
            );
            assert!(SetWindowSubclass(hwnd, Some(procedure), 0x435248, 0).as_bool());
            let expected = RECT {
                left: 100,
                top: 100,
                right: 1380,
                bottom: 900,
            };
            let mut simple = expected;
            let mut extended = NCCALCSIZE_PARAMS {
                rgrc: [expected; 3],
                ..Default::default()
            };
            let simple_result = SendMessageW(
                hwnd,
                WM_NCCALCSIZE,
                Some(WPARAM(0)),
                Some(LPARAM((&mut simple as *mut RECT) as isize)),
            );
            let extended_result = SendMessageW(
                hwnd,
                WM_NCCALCSIZE,
                Some(WPARAM(1)),
                Some(LPARAM((&mut extended as *mut NCCALCSIZE_PARAMS) as isize)),
            );
            let deactivate_result = SendMessageW(hwnd, WM_NCACTIVATE, Some(WPARAM(0)), None);
            SendMessageW(hwnd, WM_NCPAINT, Some(WPARAM(1)), None);
            let paint_observation = observed;
            // Hidden windows do not keep an update region.
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = EnableWindow(hwnd, false);
            let _ = InvalidateRect(Some(hwnd), None, false);
            assert!(GetUpdateRect(hwnd, None, false).as_bool());
            SendMessageW(hwnd, WM_PAINT, None, None);
            assert!(!GetUpdateRect(hwnd, None, false).as_bool());
            assert_eq!(observed[2], 0);
            let _ = EnableWindow(hwnd, true);
            assert!(GetUpdateRect(hwnd, None, false).as_bool());
            SendMessageW(hwnd, WM_PAINT, None, None);
            assert_eq!(observed[2], 1);
            DestroyWindow(hwnd).unwrap();
            assert_eq!(simple_result, LRESULT(0));
            assert_eq!(extended_result, LRESULT(0));
            assert_eq!(simple, expected);
            assert_eq!(extended.rgrc[0], expected);
            assert_ne!(deactivate_result, LRESULT(0));
            assert_eq!(paint_observation, [-1, 0, 0]);
        }
    }
    #[test]
    fn caption_click_requires_release_on_the_pressed_button() {
        assert_eq!(
            caption_release(HTMAXBUTTON, HTMAXBUTTON),
            Some("window-maximize")
        );
        assert_eq!(caption_release(HTCLOSE, HTCLOSE), Some("window-close"));
        assert_eq!(
            caption_release(HTMINBUTTON, HTMINBUTTON),
            Some("window-minimize")
        );
        assert_eq!(caption_release(HTMAXBUTTON, HTCLOSE), None);
        assert_eq!(caption_release(HTCLOSE, HTCLIENT), None);
        assert_eq!(caption_release(HTCLIENT, HTCLIENT), None);
    }
    #[test]
    fn frame_keeps_resize_edges_and_header_controls_at_mixed_dpi() {
        assert_eq!(resize_hit_test(2, 2, 1280, 800, 8, false), HTTOPLEFT);
        assert_eq!(resize_hit_test(2, 2, 1280, 800, 8, true), HTCLIENT);
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let width = (1280.0 * scale) as i32;
            for (offset, expected) in [(23.0, HTCLOSE), (69.0, HTMAXBUTTON), (115.0, HTMINBUTTON)] {
                assert_eq!(
                    caption_hit_test(
                        width - (offset * scale) as i32,
                        (42.0 * scale) as i32,
                        width,
                        scale
                    ),
                    expected
                );
            }
            assert_eq!(
                caption_hit_test((900.0 * scale) as i32, (20.0 * scale) as i32, width, scale),
                HTCLIENT
            );
            assert_eq!(
                caption_hit_test((500.0 * scale) as i32, (20.0 * scale) as i32, width, scale),
                HTCAPTION
            );
            assert_eq!(
                caption_hit_test((500.0 * scale) as i32, (200.0 * scale) as i32, width, scale),
                HTCLIENT
            );
        }
    }
}
