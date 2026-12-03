use crosshair_core::{compare_executables, validate_executable};
use std::path::PathBuf;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM},
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
        UI::WindowsAndMessaging::{
            EnumChildWindows, EnumWindows, GWL_EXSTYLE, GetForegroundWindow, GetWindowLongPtrW,
            GetWindowThreadProcessId, IsWindowVisible, WS_EX_TOOLWINDOW,
        },
    },
    core::BOOL,
};

use crate::identity::{owned, process_image_path, raw};

pub fn current_executable() -> Option<String> {
    window_executable(unsafe { GetForegroundWindow() })?
        .file_name()?
        .to_str()
        .map(str::to_owned)
}

pub struct VisibleApp {
    pub name: String,
    pub path: PathBuf,
}

pub fn visible_apps() -> Vec<VisibleApp> {
    unsafe extern "system" fn collect(window: HWND, data: LPARAM) -> BOOL {
        unsafe {
            if !IsWindowVisible(window).as_bool()
                || GetWindowLongPtrW(window, GWL_EXSTYLE) & WS_EX_TOOLWINDOW.0 as isize != 0
            {
                return true.into();
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(
                window,
                DWMWA_CLOAKED,
                (&raw mut cloaked).cast(),
                size_of::<u32>() as u32,
            );
            if cloaked == 0
                && let Some(path) = window_executable(window)
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
                && validate_executable(name).is_ok()
            {
                (*(data.0 as *mut Vec<VisibleApp>)).push(VisibleApp {
                    name: name.to_owned(),
                    path,
                });
            }
        }
        true.into()
    }

    let mut apps = Vec::<VisibleApp>::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM((&raw mut apps) as isize));
    }
    apps.sort_by(|a, b| compare_executables(&a.name, &b.name));
    apps.dedup_by(|a, b| compare_executables(&a.name, &b.name).is_eq());
    apps
}

fn process_id(window: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    pid
}

fn executable(pid: u32) -> Option<PathBuf> {
    if pid == 0 {
        return None;
    }
    let process =
        unsafe { owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?) };
    process_image_path(raw(&process)).ok()
}

fn window_executable(window: HWND) -> Option<PathBuf> {
    let owner = process_id(window);
    let path = executable(owner)?;
    if !path
        .file_name()?
        .eq_ignore_ascii_case("ApplicationFrameHost.exe")
    {
        return Some(path);
    }

    // A hosted app puts its content in child windows owned by the app process.
    // Filter only when the child processes identify a single app.
    struct Children {
        owner: u32,
        app: Option<u32>,
        ambiguous: bool,
    }
    unsafe extern "system" fn collect(child: HWND, data: LPARAM) -> BOOL {
        let children = unsafe { &mut *(data.0 as *mut Children) };
        let pid = process_id(child);
        if pid != 0 && pid != children.owner {
            if children.app.is_some_and(|app| app != pid) {
                children.ambiguous = true;
                return false.into();
            }
            children.app = Some(pid);
        }
        true.into()
    }

    let mut children = Children {
        owner,
        app: None,
        ambiguous: false,
    };
    unsafe {
        let _ = EnumChildWindows(
            Some(window),
            Some(collect),
            LPARAM((&raw mut children) as isize),
        );
    }
    if children.ambiguous {
        None
    } else {
        executable(children.app?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::{
        Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE},
        core::w,
    };

    #[test]
    fn window_lookup_resolves_the_owning_executable() -> anyhow::Result<()> {
        let window = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                None,
                Default::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )?
        };
        let path = window_executable(window);
        unsafe { DestroyWindow(window)? };
        assert_eq!(path, Some(std::env::current_exe()?));
        assert_eq!(window_executable(HWND::default()), None);
        Ok(())
    }
}
