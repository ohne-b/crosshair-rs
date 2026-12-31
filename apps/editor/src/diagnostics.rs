#[cfg_attr(target_os = "linux", path = "diagnostics/linux.rs")]
mod system;

use crate::{AppWindow, Store};
#[cfg(windows)]
use arboard::SetExtWindows;
use crosshair_core::{AppFilterMode, AppState, OutputMode, protocol::EngineStatus};
use slint::ComponentHandle;
use std::fmt::Write;

pub(crate) fn attach(ui: &AppWindow, snapshot: impl Fn() -> Option<String> + 'static) {
    let weak = ui.as_weak();
    ui.global::<Store>().on_view_diagnostics(move || {
        let Some(ui) = weak.upgrade() else { return };
        let store = ui.global::<Store>();
        if store.get_diagnostics_busy() || store.get_diagnostics_open() {
            return;
        }
        store.set_diagnostics_open(true);
        store.set_diagnostics_busy(true);
        let app = store
            .get_connected()
            .then(&snapshot)
            .flatten()
            .unwrap_or_else(|| "Engine disconnected\n".into());
        let target = ui.as_weak();
        if std::thread::Builder::new()
            .name("diagnostics".into())
            .spawn(move || {
                let mut report = format!("crosshair-rs {}\n{}", env!("CARGO_PKG_VERSION"), app);
                system::append_to(&mut report);
                let _ = target.upgrade_in_event_loop(move |ui| {
                    let store = ui.global::<Store>();
                    store.set_diagnostics_busy(false);
                    if store.get_diagnostics_open() {
                        store.set_diagnostic_text(report.trim_end().into());
                    }
                });
            })
            .is_err()
        {
            store.set_diagnostics_busy(false);
            store
                .set_diagnostic_feedback("Could not read diagnostics. Close and try again.".into());
        }
    });
    let weak = ui.as_weak();
    ui.global::<Store>().on_copy_diagnostics(move || {
        let Some(ui) = weak.upgrade() else { return };
        let store = ui.global::<Store>();
        let text = store.get_diagnostic_text();
        if !store.get_diagnostics_open() || text.is_empty() {
            return;
        }
        #[cfg(target_os = "linux")]
        let result = crate::platform::dialogs::copy(ui.clone_strong(), text.as_str());
        #[cfg(windows)]
        let result = arboard::Clipboard::new().and_then(|mut clipboard| {
            clipboard
                .set()
                .exclude_from_history()
                .exclude_from_cloud()
                .text(text.as_str())
        });
        store.set_diagnostic_feedback(
            if result.is_ok() {
                store.set_diagnostic_copies(store.get_diagnostic_copies().wrapping_add(1));
                "Copied"
            } else {
                store.set_diagnostic_copies(0);
                "Copy incomplete. Check your clipboard."
            }
            .into(),
        );
    });
}

pub(crate) fn overlay(state: &AppState, status: &EngineStatus) -> String {
    let settings = &state.settings;
    let mut report = String::new();
    let mode = match settings.output_mode {
        OutputMode::Desktop => "Desktop",
        OutputMode::GameBar => "Xbox Game Bar",
    };
    let visibility = if !status.enabled {
        "disabled"
    } else if status.visible {
        "visible"
    } else {
        "hidden"
    };
    let _ = writeln!(report, "Overlay: {mode}, {visibility}");
    let filter = &settings.app_filter;
    match filter.mode {
        AppFilterMode::Everywhere => {}
        AppFilterMode::Games => {
            let _ = writeln!(
                report,
                "App filter: games ({} exceptions)",
                filter.exceptions.len()
            );
        }
        mode => {
            let rule = if mode == AppFilterMode::Only {
                "only selected"
            } else {
                "except selected"
            };
            let _ = writeln!(report, "App filter: {rule} ({} apps)", filter.apps.len());
        }
    }
    if let Some(m) = status.target_monitor(settings.monitor.as_deref()) {
        if settings.monitor.as_ref().is_some_and(|id| id != &m.id) {
            report.push_str("Selected display unavailable, using fallback\n");
        }
        let [left, top, right, bottom] = m.bounds;
        let _ = writeln!(
            report,
            "Target display: {}x{} at {left}, {top}",
            right.saturating_sub(left),
            bottom.saturating_sub(top)
        );
    } else {
        report.push_str("Target display: Unavailable\n");
    }
    if let Some(profile) = state.active_profile()
        && (profile.scale != 1.0 || profile.offset.x != 0.0 || profile.offset.y != 0.0)
    {
        let _ = writeln!(
            report,
            "Scale: {} | Offset: {}, {}",
            profile.scale, profile.offset.x, profile.offset.y
        );
    }
    if settings.output_mode == OutputMode::GameBar {
        let w = &status.widget;
        if w.connected {
            let _ = write!(
                report,
                "Widget: {}",
                if w.visible { "visible" } else { "hidden" }
            );
            if w.dpi > 0 {
                let _ = write!(report, ", {} DPI", w.dpi);
            }
            for (missing, label) in [
                (!w.pinned, "unpinned"),
                (!w.click_through, "click-through off"),
                (!w.positioned, "not positioned"),
            ] {
                if missing {
                    let _ = write!(report, ", {label}");
                }
            }
            report.push('\n');
        } else {
            report.push_str(if !w.installed {
                "Widget not installed\n"
            } else if !w.window_open {
                "Widget closed\n"
            } else {
                "Widget disconnected\n"
            });
        }
    }
    // Never include raw engine messages, which can contain paths and names.
    for (present, reason) in [
        (status.app_filter_hidden, "Hidden by app filter"),
        (status.app_filter_unavailable, "App filter unavailable"),
        (status.render_error.is_some(), "Rendering error"),
        (status.controller_error.is_some(), "Controller error"),
        (status.save_error.is_some(), "Save error"),
        (status.recovery_required, "Settings recovery required"),
    ] {
        if present {
            let _ = writeln!(report, "{reason}");
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlay_reports_conditions_without_private_values() {
        let mut state = AppState::default();
        let defaults = overlay(&state, &EngineStatus::default());
        assert!(!defaults.contains("App filter") && !defaults.contains("Offset"));
        state.settings.monitor = Some("private monitor".into());
        state.settings.output_mode = OutputMode::Desktop;
        state.settings.app_filter.mode = AppFilterMode::Only;
        state.settings.app_filter.apps.push("private.exe".into());
        let mut status = EngineStatus {
            render_error: Some("private path".into()),
            ..Default::default()
        };
        let text = overlay(&state, &status);
        assert!(text.contains("Rendering error") && text.contains("Unavailable"));
        assert!(!text.contains("private") && !text.contains("Widget"));
        assert!(text.contains("only selected"));
        state.settings.output_mode = OutputMode::GameBar;
        status.widget.connected = true;
        status.widget.dpi = 144;
        status.monitors.push(crosshair_core::protocol::DisplayInfo {
            id: "private monitor".into(),
            name: "private name".into(),
            primary: false,
            bounds: [1920, -1331, 3360, 1229],
        });
        status.monitors.push(crosshair_core::protocol::DisplayInfo {
            id: "private primary".into(),
            name: "private name".into(),
            primary: true,
            bounds: [0, 0, 1920, 1080],
        });
        let text = overlay(&state, &status);
        assert!(text.contains("1440x2560 at 1920, -1331") && text.contains("144 DPI"));
        assert!(!text.contains("private") && !text.contains("using fallback"));
        state.settings.monitor = Some("disconnected".into());
        let fallback = overlay(&state, &status);
        assert!(fallback.contains("using fallback") && fallback.contains("1920x1080"));
        assert!(!fallback.contains("private"));
    }
}
