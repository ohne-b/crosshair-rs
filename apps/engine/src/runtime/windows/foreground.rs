use super::*;
use ::windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::{
        EVENT_SYSTEM_FOREGROUND, PostThreadMessageW, WINEVENT_OUTOFCONTEXT, WM_APP,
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

pub(in crate::runtime) struct Foreground {
    _hook: Owned<HWINEVENTHOOK>,
    executable: Option<String>,
}

// Out-of-context events arrive on the installing thread. Resolve the current window
// in the normal message loop, after Windows has finished delivering the callback.
unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), CHANGED, WPARAM(0), LPARAM(0)) };
}

pub(in crate::runtime) fn visibility(
    rule: &AppFilter,
    watch: &mut Option<Foreground>,
) -> Result<bool> {
    if let Some(visible) = rule.constant_visibility() {
        return Ok(visible);
    }
    let watch = match watch {
        Some(watch) => watch,
        slot => {
            let hook = unsafe {
                SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    None,
                    Some(changed),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                )
            };
            ensure!(
                !hook.is_invalid(),
                "Windows could not watch the foreground app. Switch to Everywhere and select the filter again to retry."
            );
            slot.insert(Foreground {
                _hook: unsafe { Owned::new(hook) },
                executable: current_executable(),
            })
        }
    };
    Ok(rule.allows(watch.executable.as_deref()))
}

// At startup and after a transaction, only the committed rule owns the hook.
pub(in crate::runtime) fn restore(app: &mut App, watch: &mut Option<Foreground>) {
    let rule = &app.state.settings.app_filter;
    if rule.constant_visibility().is_some() {
        *watch = None;
    }
    let result = visibility(rule, watch);
    app.status.app_filter_hidden = !result.as_ref().is_ok_and(|&visible| visible);
    app.status.app_filter_unavailable = result.is_err();
}

impl Runtime {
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
        let changed = self.app.update_app_filter(executable, false);
        let candidate_changed = self
            .change
            .as_mut()
            .is_some_and(|change| change.update_app_filter(executable));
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
        assert!(app.status.app_filter_hidden);
        let mut next = app.state.settings.app_filter.clone();
        next.mode = AppFilterMode::Everywhere;
        assert!(visibility(&next, &mut watch)?);
        assert!(
            watch.is_some(),
            "the live rule still owns the hook until commit"
        );

        app.state.settings.app_filter = next;
        for (mode, hidden) in [
            (AppFilterMode::Everywhere, false),
            (AppFilterMode::Only, true),
            (AppFilterMode::Except, false),
        ] {
            app.state.settings.app_filter.mode = mode;
            restore(&mut app, &mut watch);
            assert!(watch.is_none());
            assert_eq!(app.status.app_filter_hidden, hidden);
            assert_eq!(
                visibility(&app.state.settings.app_filter, &mut watch)?,
                !hidden
            );
            assert!(watch.is_none());
            app.state.settings.app_filter.apps.clear();
        }
        Ok(())
    }
}
