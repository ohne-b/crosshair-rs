mod system;

use crate::{AppWindow, Store};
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
        let installed = store.get_installed();
        let app = store
            .get_connected()
            .then(&snapshot)
            .flatten()
            .unwrap_or_else(|| "Engine disconnected\n".into());
        let target = ui.as_weak();
        if std::thread::Builder::new()
            .name("diagnostics".into())
            .spawn(move || {
                let mut report = format!(
                    "crosshair-rs {}\nInstalled: {installed}\n{}",
                    env!("CARGO_PKG_VERSION"),
                    app
                );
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
        let result = arboard::Clipboard::new().and_then(|mut clipboard| {
            clipboard
                .set()
                .exclude_from_history()
                .exclude_from_cloud()
                .text(text.as_str())
        });
        store.set_diagnostic_feedback(
            if result.is_ok() {
                "Copied"
            } else {
                "Copy incomplete. Check your clipboard."
            }
            .into(),
        );
    });
}

pub(crate) fn overlay(state: &AppState, status: &EngineStatus) -> String {
    let settings = &state.settings;
    let mut report = String::from("Engine connected\n");
    let mode = match settings.output_mode {
        OutputMode::Desktop => "Desktop",
        OutputMode::GameBar => "Xbox Game Bar",
    };
    let _ = writeln!(
        report,
        "Output: {mode}\nEnabled: {} | Visible: {}",
        status.enabled, status.visible
    );
    let filter = &settings.app_filter;
    match filter.mode {
        AppFilterMode::Everywhere => report.push_str("App filter: everywhere\n"),
        mode => {
            let rule = if mode == AppFilterMode::Only {
                "only selected"
            } else {
                "except selected"
            };
            let _ = writeln!(report, "App filter: {rule} ({} apps)", filter.apps.len());
        }
    }
    let selected = status
        .monitors
        .iter()
        .find(|m| settings.monitor.as_ref() == Some(&m.id));
    if settings.monitor.is_some() && selected.is_none() && !status.monitors.is_empty() {
        report.push_str("Selected display unavailable, using fallback\n");
    }
    let target = selected
        .or_else(|| status.monitors.iter().find(|m| m.primary))
        .or_else(|| status.monitors.first());
    if let Some(m) = target {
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
    if let Some(profile) = state.active_profile() {
        let _ = writeln!(
            report,
            "Scale: {} | Offset: {}, {}",
            profile.scale, profile.offset.x, profile.offset.y
        );
    }
    let _ = writeln!(
        report,
        "Toggle assigned: {} | Controller: {}",
        settings.global_toggle.is_some(),
        settings.controller_toggle.is_some()
    );
    if settings.output_mode == OutputMode::GameBar {
        let w = &status.widget;
        let _ = writeln!(
            report,
            "Widget installed: {} | Open: {} | Connected: {} | Pinned: {}\nVisible: {} | Click-through: {} | Positioned: {}",
            w.installed,
            w.window_open,
            w.connected,
            w.pinned,
            w.visible,
            w.click_through,
            w.positioned
        );
        if w.connected && w.dpi > 0 {
            let _ = writeln!(report, "Widget DPI: {}", w.dpi);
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
        let text = overlay(&state, &status);
        assert!(text.contains("1440x2560 at 1920, -1331") && text.contains("Widget DPI: 144"));
        assert!(!text.contains("private"));
        state.settings.monitor = Some("disconnected".into());
        let fallback = overlay(&state, &status);
        assert!(fallback.contains("using fallback") && fallback.contains("1440x2560"));
    }
}
