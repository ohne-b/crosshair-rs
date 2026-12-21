pub mod gamepad;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{Registration, read};
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{Change, Registration, run_helper};

use crosshair_core::{AimAction, AnimationTrigger, AppState, InputKey, Preset};

pub fn needs_mouse(state: &AppState, presets: &[&Preset], capture: bool, held: bool) -> bool {
    let mouse = |key| matches!(key, InputKey::Mouse { .. } | InputKey::Wheel { .. });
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
        || state
            .settings
            .global_toggle
            .as_ref()
            .is_some_and(|c| mouse(c.trigger))
        || state.active_profile().is_some_and(|profile| {
            profile
                .bindings
                .iter()
                .any(|b| b.enabled && b.chord.as_ref().is_some_and(|c| mouse(c.trigger)))
                || profile
                    .actions
                    .hold_to_hide
                    .as_ref()
                    .is_some_and(|c| mouse(c.trigger))
                || profile.actions.aim.as_ref().is_some_and(|c| {
                    mouse(c.trigger)
                        && (profile.actions.aim_action != AimAction::None
                            || animated(Some(AnimationTrigger::Aim)))
                })
                || profile
                    .actions
                    .fire
                    .as_ref()
                    .is_some_and(|c| mouse(c.trigger) && animated(Some(AnimationTrigger::Fire)))
                || profile
                    .actions
                    .reload
                    .as_ref()
                    .is_some_and(|c| mouse(c.trigger) && animated(None))
        })
}
