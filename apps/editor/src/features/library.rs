use crosshair_core::{AppState, Id, Preset};

pub fn filtered<'a>(
    state: &'a AppState,
    search: &str,
    favorites: bool,
    sort: i32,
) -> Vec<&'a Preset> {
    filtered_presets(&state.presets, search, favorites, sort)
}

pub fn filtered_presets<'a>(
    presets: &'a [Preset],
    search: &str,
    favorites: bool,
    sort: i32,
) -> Vec<&'a Preset> {
    let search = search.trim().to_lowercase();
    let mut presets: Vec<_> = presets
        .iter()
        .filter(|preset| {
            (!favorites || preset.favorite)
                && (search.is_empty() || preset.name.to_lowercase().contains(&search))
        })
        .collect();
    match sort {
        1 => presets.sort_by_cached_key(|preset| preset.name.to_lowercase()),
        2 => presets.sort_by_key(|preset| std::cmp::Reverse(preset.modified_order)),
        _ => {}
    }
    presets
}

pub fn delete_message(state: &AppState, id: Id, replacement: Id) -> String {
    let profiles = state
        .profiles
        .iter()
        .filter(|profile| profile.selected_preset == id)
        .count();
    let bindings = state
        .profiles
        .iter()
        .flat_map(|profile| &profile.bindings)
        .filter(|binding| binding.action.target() == Some(id))
        .count()
        + state
            .profiles
            .iter()
            .filter(|profile| profile.actions.aim_action.target() == Some(id))
            .count();
    let name = state
        .preset(replacement)
        .map(|preset| preset.name.as_str())
        .unwrap_or("the replacement");
    if profiles + bindings == 0 {
        "Delete this crosshair? You can undo this change.".into()
    } else {
        format!(
            "Delete this crosshair? {profiles} profile(s) and {bindings} shortcut(s) will use {name}. You can undo this change."
        )
    }
}

pub fn moved_order(state: &AppState, id: Id, delta: i32) -> Vec<Id> {
    let mut order: Vec<_> = state.presets.iter().map(|preset| preset.id).collect();
    if let Some(index) = order.iter().position(|candidate| *candidate == id) {
        let target = (index as i32 + delta).clamp(0, order.len() as i32 - 1) as usize;
        let id = order.remove(index);
        order.insert(target, id);
    }
    order
}

pub fn placed_order(state: &AppState, id: Id, target: Id) -> Vec<Id> {
    let mut order: Vec<_> = state.presets.iter().map(|preset| preset.id).collect();
    if let (Some(from), Some(to)) = (
        order.iter().position(|candidate| *candidate == id),
        order.iter().position(|candidate| *candidate == target),
    ) {
        let moved = order.remove(from);
        order.insert(to, moved);
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_sort_modes_produce_the_expected_order_after_filtering() {
        let mut state = AppState::default();
        for (preset, (name, order)) in
            state
                .presets
                .iter_mut()
                .zip([("Zulu", 2), ("alpha", 1), ("Beta", 3)])
        {
            preset.name = name.into();
            preset.modified_order = order;
            preset.favorite = name != "alpha";
        }
        // Recent order is global, independent of each document's revision.
        state.presets[0].revision = 100;
        let names = |search, favorites, sort| {
            filtered(&state, search, favorites, sort)
                .into_iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(names("", false, 0), ["Zulu", "alpha", "Beta"]);
        assert_eq!(names("", false, 1), ["alpha", "Beta", "Zulu"]);
        assert_eq!(names("", false, 2), ["Beta", "Zulu", "alpha"]);
        assert_eq!(names("", true, 1), ["Beta", "Zulu"]);
        assert_eq!(names("  A ", true, 1), ["Beta"]);
    }
    #[test]
    fn dropping_a_card_moves_it_to_the_target_without_losing_neighbors() {
        let state = AppState::default();
        let [a, b, c] = [
            state.presets[0].id,
            state.presets[1].id,
            state.presets[2].id,
        ];
        assert_eq!(placed_order(&state, a, c), vec![b, c, a]);
        assert_eq!(placed_order(&state, c, a), vec![c, a, b]);
        assert_eq!(placed_order(&state, b, b), vec![a, b, c]);
    }
}
