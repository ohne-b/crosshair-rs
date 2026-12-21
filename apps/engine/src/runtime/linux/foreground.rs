use super::*;

#[derive(Default)]
pub(in crate::runtime) struct Foreground {
    pub(in crate::runtime) identity: Option<String>,
    pub(in crate::runtime) unavailable: bool,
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
