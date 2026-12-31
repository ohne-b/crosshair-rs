use super::*;

#[derive(Default)]
pub(in crate::runtime) struct Foreground {
    app: Option<ForegroundApp>,
    unavailable: bool,
}

pub(in crate::runtime) fn resolve(
    settings: &Settings,
    watch: &mut Option<Foreground>,
) -> Result<Focus> {
    if !settings.needs_foreground() {
        return Ok(Focus::resolve(settings, None));
    }
    let focus = watch.get_or_insert_with(Foreground::default);
    Ok(Focus::resolve(settings, focus.app.as_ref()))
}

pub(in crate::runtime) fn restore(app: &mut App, watch: &mut Option<Foreground>) {
    let settings = &app.state.settings;
    if !settings.needs_foreground() {
        *watch = None;
    }
    let focus = resolve(settings, watch).unwrap_or_default();
    app.set_focus(focus, watch.as_ref().is_some_and(|f| f.unavailable));
}

impl Runtime {
    pub(super) fn focus_changed(&mut self, identity: Option<String>, unavailable: bool) {
        let Some(focus) = &mut self.foreground else {
            return;
        };
        focus.app = identity.map(ForegroundApp::from_linux_id);
        focus.unavailable = unavailable;
        let app = focus.app.as_ref();
        let changed = self.app.update_focus(app, unavailable);
        let candidate_changed = self
            .change
            .as_mut()
            .is_some_and(|change| change.update_focus(app));
        if changed || candidate_changed {
            self.refresh();
        }
    }
}
