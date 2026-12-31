use super::*;
use ::windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::{
        CURSOR_SHOWING, CURSORINFO, EVENT_OBJECT_HIDE, EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_SHOW,
        EVENT_SYSTEM_FOREGROUND, GetCursorInfo, OBJID_CURSOR, PostThreadMessageW,
        WINEVENT_OUTOFCONTEXT, WM_APP,
    },
};
use ::windows::{
    Win32::{
        System::Threading::GetCurrentThreadId,
        UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook},
    },
    core::Owned,
};
use crosshair_platform::foreground::current_executable;

pub(in crate::runtime) const CHANGED: u32 = WM_APP + 7;
pub(super) const CURSOR_CHANGED: u32 = WM_APP + 8;

pub(in crate::runtime) struct Foreground {
    _hook: Owned<HWINEVENTHOOK>,
    executable: Option<String>,
}

pub(in crate::runtime) struct CursorWatch {
    _visibility: Owned<HWINEVENTHOOK>,
    _shape: Owned<HWINEVENTHOOK>,
}

fn hook(first: u32, last: u32) -> Option<Owned<HWINEVENTHOOK>> {
    let handle = unsafe {
        SetWinEventHook(
            first,
            last,
            None,
            Some(changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };
    (!handle.is_invalid()).then(|| unsafe { Owned::new(handle) })
}

impl CursorWatch {
    fn new() -> Option<Self> {
        Some(Self {
            _visibility: hook(EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE)?,
            // A game can clear the cursor handle without changing the show count.
            _shape: hook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE)?,
        })
    }

    fn visible(&self) -> Option<bool> {
        let mut info = CURSORINFO {
            cbSize: size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        unsafe { GetCursorInfo(&mut info) }.ok()?;
        Some(info.flags == CURSOR_SHOWING && !info.hCursor.is_invalid())
    }
}

// Out-of-context events arrive on the installing thread. Resolve the current window
// in the normal message loop, after Windows has finished delivering the callback.
unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    event: u32,
    _: HWND,
    object: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let message = if event == EVENT_SYSTEM_FOREGROUND {
        CHANGED
    } else if object == OBJID_CURSOR.0 {
        CURSOR_CHANGED
    } else {
        return;
    };
    let _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), message, WPARAM(0), LPARAM(0)) };
}

pub(in crate::runtime) fn resolve(
    settings: &Settings,
    watch: &mut Option<Foreground>,
) -> Result<Focus> {
    if !settings.needs_foreground() {
        return Ok(Focus::resolve(settings, None));
    }
    let watch = match watch {
        Some(watch) => watch,
        slot => slot.insert(Foreground {
            _hook: hook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND).ok_or_else(|| {
                anyhow::anyhow!("Windows could not detect the focused app. Try again.")
            })?,
            executable: current_executable(),
        }),
    };
    Ok(Focus::resolve(settings, watch.executable.as_deref()))
}

// At startup and after a transaction, only the committed rule owns the hook.
pub(in crate::runtime) fn restore(app: &mut App, watch: &mut Option<Foreground>) {
    let settings = &app.state.settings;
    if !settings.needs_foreground() {
        *watch = None;
    }
    let result = resolve(settings, watch);
    let unavailable = result.is_err();
    app.set_focus(
        result.unwrap_or_else(|_| Focus::resolve(settings, None)),
        unavailable,
    );
}

impl Runtime {
    pub(in crate::runtime) fn watch_cursor(&mut self, enabled: bool) {
        if !enabled {
            self.cursor = None;
        } else if self.cursor.is_none() {
            self.cursor = CursorWatch::new();
        }
        self.sample_cursor();
    }

    pub(super) fn sample_cursor(&mut self) -> bool {
        let visible = self.cursor.as_ref().and_then(CursorWatch::visible);
        std::mem::replace(&mut self.app.status.cursor_visible, visible) != visible
    }

    pub(in crate::runtime) fn sample_foreground(&mut self) -> bool {
        let Some(watch) = &mut self.foreground else {
            return false;
        };
        let current = current_executable();
        if current == watch.executable {
            return false;
        }
        watch.executable = current;
        let executable = watch.executable.as_deref();
        let changed = self.app.update_focus(executable, false);
        let candidate_changed = self
            .change
            .as_mut()
            .is_some_and(|change| change.update_focus(executable));
        changed || candidate_changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_rules_release_the_hook_after_commit_even_with_remembered_apps() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = App::open(&Store::open(directory.path())?, true)?;
        app.state.settings.app_filter = AppFilter {
            mode: AppFilterMode::Only,
            apps: vec!["game.exe".into()],
        };
        // A synthetic existing registration avoids observing the developer's desktop.
        let mut watch = Some(Foreground {
            _hook: Owned::default(),
            executable: Some("other.exe".into()),
        });
        restore(&mut app, &mut watch);
        assert!(app.focus.hidden);
        let mut next = app.state.settings.clone();
        next.app_filter.mode = AppFilterMode::Everywhere;
        assert!(!resolve(&next, &mut watch)?.hidden);
        assert!(
            watch.is_some(),
            "the live rule still owns the hook until commit"
        );

        next.app_profiles.push(AppProfile {
            app: "Other.exe".into(),
            profile: app.state.active_profile,
        });
        app.state.settings = next;
        restore(&mut app, &mut watch);
        assert!(watch.is_some());
        assert!(app.status().automatic_profile);
        app.state.settings.app_profiles.clear();
        for (mode, hidden) in [
            (AppFilterMode::Everywhere, false),
            (AppFilterMode::Only, true),
            (AppFilterMode::Except, false),
        ] {
            app.state.settings.app_filter.mode = mode;
            restore(&mut app, &mut watch);
            assert!(watch.is_none());
            assert_eq!(app.focus.hidden, hidden);
            assert_eq!(resolve(&app.state.settings, &mut watch)?.hidden, hidden);
            assert!(watch.is_none());
            app.state.settings.app_filter.apps.clear();
        }
        Ok(())
    }
}
