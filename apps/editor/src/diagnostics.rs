mod system;

use crate::{AppWindow, Store};
use arboard::SetExtWindows;
use crosshair_core::{AppState, OutputMode, protocol::EngineStatus};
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
    let monitor = match &settings.monitor {
        None => "Primary".into(),
        Some(id) => status.monitors.iter().find(|m| &m.id == id).map_or_else(
            || "Unavailable".into(),
            |m| format!("at {}, {}", m.bounds[0], m.bounds[1]),
        ),
    };
    let _ = writeln!(report, "Target display: {monitor}");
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
            "Widget installed: {} | Connected: {} | Pinned: {}\nVisible: {} | Click-through: {} | Positioned: {}",
            w.installed, w.connected, w.pinned, w.visible, w.click_through, w.positioned
        );
    }
    // Never include raw engine messages, which can contain paths and names.
    for (present, reason) in [
        (status.app_filter_hidden, "Hidden by app filter"),
        (status.app_filter_unavailable, "App filter unavailable"),
        (status.render_error.is_some(), "Rendering error"),
        (status.controller_error.is_some(), "Controller error"),
        (status.save_error.is_some(), "Save error"),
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
        let status = EngineStatus {
            render_error: Some("private path".into()),
            ..Default::default()
        };
        let text = overlay(&state, &status);
        assert!(text.contains("Rendering error") && text.contains("Unavailable"));
        assert!(!text.contains("private") && !text.contains("Widget"));
        state.settings.output_mode = OutputMode::GameBar;
        assert!(overlay(&state, &status).contains("Widget installed"));
    }
}
