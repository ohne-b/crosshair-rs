use super::*;

#[derive(Default)]
pub(in crate::runtime) struct Foreground {
    identity: Option<String>,
    unavailable: bool,
}

pub(in crate::runtime) fn visibility(
    rule: &AppFilter,
    watch: &mut Option<Foreground>,
) -> Result<bool> {
    if let Some(visible) = rule.constant_visibility() {
        return Ok(visible);
    }
    let focus = watch.get_or_insert_with(Foreground::default);
    Ok(rule.allows(focus.identity.as_deref()))
}

pub(in crate::runtime) fn restore(app: &mut App, watch: &mut Option<Foreground>) {
    let rule = &app.state.settings.app_filter;
    if rule.constant_visibility().is_some() {
        *watch = None;
    }
    app.status.app_filter_hidden = !visibility(rule, watch).unwrap_or(false);
    app.status.app_filter_unavailable = watch.as_ref().is_some_and(|f| f.unavailable);
}

impl Runtime {
    pub(super) fn focus_changed(&mut self, identity: Option<String>, unavailable: bool) {
        let Some(focus) = &mut self.foreground else {
            return;
        };
        focus.identity = identity;
        focus.unavailable = unavailable;
        let id = focus.identity.as_deref();
        let changed = self.app.update_app_filter(id, unavailable);
        let candidate_changed = self
            .change
            .as_mut()
            .is_some_and(|change| change.update_app_filter(id));
        if changed || candidate_changed {
            self.refresh();
        }
    }
}
