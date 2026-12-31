pub mod gamepad;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{Registration, read};
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{Change, Registration, run_helper};

use crosshair_core::{AimAction, AnimationTrigger, AppState, Id, InputChord, InputKey, Preset};

pub fn needs_mouse(
    state: &AppState,
    profile: Id,
    presets: &[&Preset],
    capture: bool,
    held: bool,
) -> bool {
    let mouse = |chord: &Option<InputChord>| {
        chord
            .as_ref()
            .is_some_and(|c| matches!(c.trigger, InputKey::Mouse { .. } | InputKey::Wheel { .. }))
    };
    let animated = |trigger: Option<AnimationTrigger>| {
        state
            .presets
            .iter()
            .chain(presets.iter().copied())
            .any(|preset| {
                preset.layers.iter().any(|layer| {
                    layer
                        .animations
                        .iter()
                        .any(|a| trigger.is_none_or(|t| t == a.trigger) && a.effective_for(layer))
                })
            })
    };
    held || capture
        || mouse(&state.settings.global_toggle)
        || state.profile(profile).is_some_and(|profile| {
            let actions = &profile.actions;
            profile
                .bindings
                .iter()
                .any(|b| b.enabled && mouse(&b.chord))
                || mouse(&actions.hold_to_hide)
                || mouse(&actions.previous_favorite)
                || mouse(&actions.next_favorite)
                || mouse(&actions.open_editor)
                || (mouse(&actions.aim)
                    && (actions.aim_action != AimAction::None
                        || animated(Some(AnimationTrigger::Aim))))
                || (mouse(&actions.fire) && animated(Some(AnimationTrigger::Fire)))
                || (actions.movement.iter().any(mouse)
                    && animated(Some(AnimationTrigger::Movement)))
                || (mouse(&actions.reload) && animated(None))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosshair_core::{Animation, AnimationTarget, InputEvent, InputState, Playback};

    #[test]
    fn saved_animation_observes_held_mouse_before_selection() {
        let mut state = AppState::default();
        let profile = state.active_profile;
        let selected = state.profiles[0].selected_preset;
        let target = state.presets.iter_mut().find(|p| p.id != selected).unwrap();
        target.layers[0].animations = vec![Animation {
            target: AnimationTarget {
                opacity: Some(0.5),
                ..Default::default()
            },
            ..Default::default()
        }];
        let target_id = target.id;
        assert!(needs_mouse(&state, profile, &[], false, false));
        assert!(state.profiles[0].bindings.is_empty());
        let mut input = InputState::default();
        input.handle(
            InputEvent {
                device: 1,
                key: InputKey::Mouse { button: 1 },
                down: true,
            },
            0,
            &mut state,
        );
        state.profiles[0].selected_preset = target_id;
        let target = state.preset(target_id).unwrap();
        let mut playback = Playback::default();
        playback.select(
            target,
            [
                input.held(AnimationTrigger::Aim),
                input.held(AnimationTrigger::Fire),
                input.held(AnimationTrigger::Movement),
            ],
            0,
        );
        assert!(playback.sample(target, 75).preset.layers[0].opacity < 1.0);
        state.preset_mut(target_id).unwrap().layers[0].animations[0].enabled = false;
        assert!(!needs_mouse(&state, profile, &[], false, false));
    }

    #[test]
    fn unused_defaults_do_not_register_mouse_but_actions_and_pending_releases_do() {
        let mut state = AppState::default();
        let profile = state.active_profile;
        assert!(!needs_mouse(&state, profile, &[], false, false));
        assert!(needs_mouse(&state, profile, &[], true, false));
        assert!(needs_mouse(&state, profile, &[], false, true));
        state.profiles[0].actions.aim_action = AimAction::HideWhileHeld;
        assert!(needs_mouse(&state, profile, &[], false, false));
        state.profiles[0].actions.aim_action = AimAction::None;
        state.profiles[0].actions.hold_to_hide = Some(InputChord {
            trigger: InputKey::Mouse { button: 5 },
            modifiers: vec![],
        });
        assert!(needs_mouse(&state, profile, &[], false, false));
    }

    #[test]
    fn movement_and_reload_watch_mouse_bindings_only_for_effective_animations() {
        let mut state = AppState::default();
        let profile = state.active_profile;
        let mut draft = state.presets[0].clone();
        draft.layers[0].animations = vec![Animation {
            trigger: AnimationTrigger::Movement,
            target: AnimationTarget {
                x: Some(10.0),
                ..Default::default()
            },
            ..Default::default()
        }];
        let button = InputChord {
            trigger: InputKey::Mouse { button: 4 },
            modifiers: vec![],
        };
        assert!(!needs_mouse(&state, profile, &[&draft], false, false));
        state.profiles[0].actions.movement[3] = Some(button);
        assert!(needs_mouse(&state, profile, &[&draft], false, false));
        assert!(!needs_mouse(&state, profile, &[], false, false));

        let actions = &mut state.profiles[0].actions;
        actions.reload = actions.movement[3].take();
        assert!(needs_mouse(&state, profile, &[&draft], false, false));
        draft.layers[0].animations[0].enabled = false;
        assert!(!needs_mouse(&state, profile, &[&draft], false, false));
    }
}
