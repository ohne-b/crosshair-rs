use crosshair_core::{AppState, Id, Profile};

pub fn duplicate(profile: &Profile) -> Profile {
    let mut copy = profile.clone();
    copy.id = Id::new_v4();
    copy.name = crosshair_core::copy_name(&profile.name);
    for binding in &mut copy.bindings {
        binding.id = Id::new_v4();
    }
    for position in &mut copy.positions {
        position.id = Id::new_v4();
    }
    copy
}

pub fn new_name(state: &AppState, base: &str) -> String {
    if state.profiles.iter().all(|profile| profile.name != base) {
        return base.into();
    }
    (2..)
        .map(|number| format!("{base} {number}"))
        .find(|name| state.profiles.iter().all(|profile| &profile.name != name))
        .expect("finite profile list")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copy_uses_the_full_name_budget_in_characters() {
        let mut profile = AppState::default().profiles.remove(0);
        profile.name = "?".repeat(80);
        assert_eq!(duplicate(&profile).name, format!("{} copy", "?".repeat(75)));
    }

    #[test]
    fn profile_copy_has_independent_ids_but_same_preset() {
        let state = AppState::default();
        let original = state.active_profile().unwrap();
        let copy = duplicate(original);
        assert_ne!(copy.id, original.id);
        assert_eq!(copy.selected_preset, original.selected_preset);
    }
}
