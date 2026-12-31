use std::fs;

use anyhow::Result;
use crosshair_core::{protocol::Command, *};

use crate::{app::App, storage::Store};

fn application() -> Result<(tempfile::TempDir, Store, App)> {
    let directory = tempfile::tempdir()?;
    let store = Store::open(directory.path())?;
    let app = App::open(&store, true)?;
    Ok((directory, store, app))
}

fn foreground(name: &str) -> ForegroundApp {
    ForegroundApp::from_windows_path(name.as_ref()).unwrap()
}

fn keyboard_mouse_capture(token: Id) -> Command {
    Command::BeginCapture {
        source: InputSource::KeyboardMouse,
        token,
    }
}

#[test]
fn owner_update_status_does_not_depend_on_space_in_the_event_queue() -> Result<()> {
    use crosshair_core::protocol::{UpdatePhase, UpdateStatus};

    let (directory, _store, mut app) = application()?;
    let (sender, _events) = std::sync::mpsc::sync_channel(1);
    sender.send(UpdateStatus::default())?;
    let updates = crate::updates::Updates::new(directory.path().to_owned(), move |status| {
        sender
            .try_send(status)
            .expect("owner queued a status to itself");
    })?;
    let older = updates.reset_offer();
    app.publish_update(updates.installation_failed("Handoff failed".into()));
    app.publish_update(older);
    let status = app.status().update;
    assert_eq!(status.phase, UpdatePhase::Failed);
    assert_eq!(status.error.as_deref(), Some("Handoff failed"));
    assert_eq!(status.revision, updates.status().revision);
    Ok(())
}

#[test]
fn foreground_changes_preserve_held_input_and_master_visibility() -> Result<()> {
    let (_directory, _store, mut app) = application()?;
    let hold = InputChord::key(0x24);
    app.state.profiles[0].actions.hold_to_hide = Some(hold.clone());
    app.state.settings.app_filter = AppFilter {
        mode: AppFilterMode::Only,
        apps: vec!["game.exe".into()],
        ..Default::default()
    };
    let saved = app.state.clone();
    let down = InputEvent {
        device: 1,
        key: hold.trigger,
        down: true,
    };
    app.input(down);
    assert!(app.update_focus(Some(&foreground("chat.exe")), false));
    assert!(!app.update_focus(None, false));
    let revision = app.status.revision;
    assert!(app.update_focus(None, true));
    assert!(app.status.app_filter_unavailable && app.status().app_filter_hidden);
    assert!(!app.update_focus(None, true));
    assert!(app.update_focus(Some(&foreground("game.exe")), false));
    assert!(!app.status.app_filter_unavailable && !app.status().app_filter_hidden);
    assert_eq!(app.status.revision, revision + 2);
    assert!(!app.status().visible);
    app.input(InputEvent {
        down: false,
        ..down
    });
    assert!(app.status().visible);
    assert_eq!(app.state, saved);
    assert!(app.save_at.is_none());
    app.state.base_visible = false;
    app.update_focus(None, false);
    app.update_focus(Some(&foreground("game.exe")), false);
    assert!(!app.status().enabled);
    assert!(!app.status().visible);
    Ok(())
}

#[test]
fn game_detection_changes_visibility_independently_of_profile_assignments() -> Result<()> {
    let (_directory, _store, mut app) = application()?;
    app.state.settings.app_filter.mode = AppFilterMode::Games;
    app.state.settings.app_profiles.push(AppProfile {
        app: "game.exe".into(),
        profile: app.state.active_profile,
    });
    let saved = app.state.clone();
    let game = foreground("D:/steamapps/common/Example/game.exe");
    app.update_focus(Some(&game), false);
    assert!(app.status().visible && app.status().automatic_profile);
    assert!(app.update_focus(Some(&foreground("game.exe")), false));
    assert!(!app.status().visible && app.status().automatic_profile);
    assert!(app.update_focus(None, false));
    assert!(!app.status().visible && !app.status().automatic_profile);
    assert_eq!(app.state, saved);
    Ok(())
}

#[test]
fn game_focus_changes_output_and_shortcuts_without_changing_the_manual_profile() -> Result<()> {
    let (_directory, _store, mut app) = application()?;
    app.status.monitors.push(protocol::DisplayInfo {
        id: "test".into(),
        name: "Test monitor".into(),
        bounds: [0, 0, 1920, 1080],
        primary: true,
    });
    let base = app.state.presets[1].id;
    let alternate = app.state.presets[2].id;
    let mut game = Profile::new("Game", base);
    let id = game.id;
    game.scale = 1.5;
    game.offset.x = 10.0;
    game.actions.aim_action = AimAction::HideWhileHeld;
    game.bindings.push(Binding::new(
        InputChord::key(0x24),
        BindingAction::SelectPreset { preset: alternate },
    ));
    app.state.profiles.push(game);
    for name in ["game.exe", "other.exe"] {
        app.state.settings.app_profiles.push(AppProfile {
            app: name.into(),
            profile: id,
        });
    }
    let saved = app.state.clone();
    assert!(app.update_focus(Some(&foreground("GAME.EXE")), false));
    assert!(app.status().automatic_profile);
    assert_eq!(app.status().active_profile, id);
    let (key, center) = app.presentation().unwrap();
    assert_eq!(
        (key.preset, key.scale, center),
        (base, 1.5_f32.to_bits(), [970, 540])
    );

    let aim = InputEvent {
        device: 1,
        key: InputKey::Mouse { button: 2 },
        down: true,
    };
    app.input(aim);
    assert!(!app.update_focus(Some(&foreground("other.exe")), false));
    assert!(!app.status().visible);
    assert!(app.update_focus(None, true));
    assert!(app.status().visible);
    assert!(!app.status().automatic_profile);
    assert_eq!(app.status().active_profile, saved.active_profile);
    assert_eq!(app.state, saved);
    assert!(app.save_at.is_none());

    app.update_focus(Some(&foreground("game.exe")), false);
    assert!(app.status().visible);
    app.input(InputEvent { down: false, ..aim });
    app.input(InputEvent {
        key: InputChord::key(0x24).trigger,
        ..aim
    });
    assert_eq!(app.status().selected_preset, Some(alternate));
    assert_eq!(app.state.profile(id).unwrap().selected_preset, alternate);
    app.select_preset(app.profile_id(), base)?;
    assert_eq!(app.status().selected_preset, Some(base));
    app.update_focus(Some(&foreground("desktop.exe")), false);
    assert_eq!(app.state.active_profile(), saved.active_profile());
    Ok(())
}

#[test]
fn deleting_a_profile_removes_its_assignments_and_undo_restores_them() -> Result<()> {
    let (_directory, _store, mut app) = application()?;
    let profile = Profile::new("Game", app.state.presets[0].id);
    let id = profile.id;
    app.state.profiles.push(profile);
    app.state.settings.app_profiles.push(AppProfile {
        app: "game.exe".into(),
        profile: id,
    });
    app.command(
        Id::nil(),
        Command::DeleteProfile {
            profile: id,
            replacement: app.state.active_profile,
        },
    )?;
    assert!(!app.state.settings.needs_foreground());
    app.command(Id::nil(), Command::Undo)?;
    assert_eq!(app.state.settings.assigned_profile("game.exe"), Some(id));
    app.command(Id::nil(), Command::Redo)?;
    assert!(app.state.settings.app_profiles.is_empty());
    Ok(())
}

#[test]
fn keyboard_removal_preserves_a_controller_hold_with_the_same_device_id() -> Result<()> {
    let (_directory, _store, mut app) = application()?;
    let control = GamepadControl::South;
    app.state.profiles[0].actions.controller.hold_to_hide = Some(control);
    let keyboard = InputEvent {
        device: 7,
        key: InputChord::key(0x11).trigger,
        down: true,
    };
    app.input(keyboard);
    app.input(InputEvent {
        key: InputKey::Gamepad { control },
        ..keyboard
    });
    app.animation_events.clear();

    assert!(app.remove_input_device(InputSource::KeyboardMouse, 7));
    assert_eq!(
        app.animation_events,
        [AnimationEvent::Trigger {
            trigger: AnimationTrigger::Movement,
            down: false
        }]
    );
    assert!(!app.status().visible);
    assert!(app.remove_input_device(InputSource::Controller, 7));
    assert!(app.status().visible);
    Ok(())
}

#[test]
fn aim_hold_restores_latest_browse_or_saved_base_without_persisting_override() -> Result<()> {
    let (_directory, _store, mut app) = application()?;
    let target = app.state.presets[1].id;
    let base = app.state.presets[0].id;
    app.state.profiles[0].actions.aim_action = AimAction::ShowPresetWhileHeld { preset: target };
    let browsing = browse::presets()[0].id;
    app.command(Id::nil(), Command::SelectBrowse { preset: browsing })?;
    let before = app.state.clone();
    let aim = InputEvent {
        device: 1,
        key: InputKey::Mouse { button: 2 },
        down: true,
    };
    assert!(app.input(aim));
    assert_eq!(app.status().selected_preset, Some(target));
    assert_eq!(app.state, before);
    app.disconnect(Id::nil());
    assert_eq!(app.status().selected_preset, Some(target));
    let next_browse = browse::presets()[1].id;
    app.command(
        Id::nil(),
        Command::SelectBrowse {
            preset: next_browse,
        },
    )?;
    assert_eq!(app.status().selected_preset, Some(target));
    app.input(InputEvent { down: false, ..aim });
    assert_eq!(app.status().selected_preset, Some(next_browse));
    assert_eq!(app.state, before);
    app.input(aim);
    app.command(Id::nil(), Command::SelectPreset { preset: base })?;
    assert_eq!(app.status().selected_preset, Some(target));
    app.input(InputEvent { down: false, ..aim });
    assert_eq!(app.status().selected_preset, Some(base));
    assert!(!app.history.can_undo());
    Ok(())
}

#[test]
fn hold_to_hide_keeps_the_master_on_and_reveals_the_current_browse_selection() -> Result<()> {
    let (_directory, store, mut app) = application()?;
    let chord = InputChord::key(0x22);
    let mut profile = app.state.profiles[0].clone();
    profile.actions.hold_to_hide = Some(chord.clone());
    app.command(
        Id::nil(),
        Command::SetBindings {
            profiles: vec![protocol::BindingSet {
                profile: profile.id,
                bindings: profile.bindings,
                actions: profile.actions,
            }],
            global_toggle: app.state.settings.global_toggle.clone(),
            controller_toggle: app.state.settings.controller_toggle,
            expected_revision: app.state.revision,
        },
    )?;
    store.save(&app.state)?;
    let before = app.state.clone();
    let hide = InputEvent {
        device: 1,
        key: chord.trigger,
        down: true,
    };
    assert!(app.input(hide));
    assert!(app.status().enabled);
    assert!(!app.status().visible);
    assert!(App::open(&store, true)?.status().visible);
    assert_eq!(store.load()?, before);
    let browse = browse::presets()[0].id;
    app.command(Id::nil(), Command::SelectBrowse { preset: browse })?;
    assert!(!app.status().visible);
    assert!(app.input(InputEvent {
        down: false,
        ..hide
    }));
    assert!(app.status().visible);
    assert_eq!(app.status().selected_preset, Some(browse));
    assert_eq!(app.state, before);

    app.command(Id::nil(), Command::ToggleVisibility)?;
    assert!(!app.input(hide));
    assert!(!app.input(InputEvent {
        down: false,
        ..hide
    }));
    assert!(!app.status().enabled);
    assert!(!app.status().visible);
    Ok(())
}

#[test]
fn aim_target_matching_saved_base_publishes_browse_selection_changes() -> Result<()> {
    for held in [true, false] {
        let (_directory, _store, mut app) = application()?;
        let target = app.state.profiles[0].selected_preset;
        app.state.profiles[0].actions.aim_action = if held {
            AimAction::ShowPresetWhileHeld { preset: target }
        } else {
            AimAction::TogglePreset { preset: target }
        };
        let browsing = browse::presets()[0].id;
        app.command(Id::nil(), Command::SelectBrowse { preset: browsing })?;
        let before = app.state.clone();
        let revision = app.status.revision;
        let aim = InputEvent {
            device: 1,
            key: InputKey::Mouse { button: 2 },
            down: true,
        };
        assert!(app.input(aim));
        assert_eq!(app.status().selected_preset, Some(target));
        assert_eq!(app.status.revision, revision + 1);
        app.input(InputEvent { down: false, ..aim });
        if !held {
            assert_eq!(app.status.revision, revision + 1);
            assert!(app.input(aim));
        }
        assert_eq!(app.status().selected_preset, Some(browsing));
        assert_eq!(app.status.revision, revision + 2);
        assert_eq!(app.state, before);
    }
    Ok(())
}

#[test]
fn profile_updates_preserve_order_and_reject_stale_or_invalid_changes() -> Result<()> {
    let (_directory, _store, mut app) = application()?;
    let upsert = |profile, expected_revision| Command::UpsertProfile {
        profile: Box::new(profile),
        expected_revision,
    };
    let mut first = app.state.profiles[0].clone();
    let second = Profile::new("Second", app.state.presets[1].id);
    let revision = app.state.revision;
    app.command(Id::nil(), upsert(second.clone(), revision))?;
    assert_eq!(app.state.profiles, [first.clone(), second.clone()]);

    let before = app.state.clone();
    first.name = "Renamed".into();
    assert!(
        app.command(Id::nil(), upsert(first.clone(), revision))
            .is_err()
    );
    let mut invalid = first.clone();
    invalid.selected_preset = Id::new_v4();
    assert!(app.profile_candidate(invalid).is_err());
    assert_eq!(app.state, before);

    app.command(Id::nil(), upsert(first.clone(), before.revision))?;
    assert_eq!(app.state.active_profile, first.id);
    assert_eq!(app.state.profiles, [first, second]);
    Ok(())
}

#[test]
fn action_configuration_is_atomic_undoable_and_unrelated_edits_keep_holds() -> Result<()> {
    let (_directory, _store, mut app) = application()?;
    let mut actions = app.state.profiles[0].actions.clone();
    actions.aim_action = AimAction::HideWhileHeld;
    let command = |app: &App, actions: ActionBindings| Command::SetBindings {
        profiles: vec![protocol::BindingSet {
            profile: app.state.active_profile,
            bindings: app.state.profiles[0].bindings.clone(),
            actions,
        }],
        global_toggle: app.state.settings.global_toggle.clone(),
        controller_toggle: app.state.settings.controller_toggle,
        expected_revision: app.state.revision,
    };
    app.command(Id::nil(), command(&app, actions.clone()))?;
    let configured = app.state.clone();
    actions.fire = actions.aim.clone();
    assert!(app.command(Id::nil(), command(&app, actions)).is_err());
    assert_eq!(app.state, configured);
    let aim = InputEvent {
        device: 1,
        key: InputKey::Mouse { button: 2 },
        down: true,
    };
    app.input(aim);
    assert!(app.status().enabled);
    assert!(!app.status().visible);
    app.command(
        Id::nil(),
        Command::SetFavorite {
            preset: app.state.presets[0].id,
            favorite: !app.state.presets[0].favorite,
        },
    )?;
    assert!(app.input.held(AnimationTrigger::Aim));
    app.command(Id::nil(), Command::Undo)?;
    assert!(app.input.held(AnimationTrigger::Aim));
    app.command(Id::nil(), Command::Undo)?;
    assert_eq!(app.state.profiles[0].actions.aim_action, AimAction::None);
    assert!(!app.input.held(AnimationTrigger::Aim));
    assert!(!app.input(aim));
    Ok(())
}

#[test]
fn fire_edges_and_animation_samples_do_not_change_durable_state_or_status() -> Result<()> {
    let (_directory, store, mut app) = application()?;
    app.state.presets[0].layers[0].animations = vec![Animation {
        target: AnimationTarget {
            x: Some(25.0),
            ..Default::default()
        },
        ..Default::default()
    }];
    store.save(&app.state)?;
    let original = app.state.clone();
    let status_revision = app.status.revision;
    let event = InputEvent {
        device: 1,
        key: InputKey::Mouse { button: 1 },
        down: true,
    };
    app.input(event);
    let preset = app
        .selected_preset_of(&app.state, app.focus)
        .unwrap()
        .clone();
    let mut playback = Playback::default();
    for event in app.animation_events.drain(..) {
        playback.event(&preset, event, 0);
    }
    for now in 0..1000 {
        let _ = playback.sample(&preset, now);
    }
    app.input(InputEvent {
        down: false,
        ..event
    });
    assert_eq!(app.state, original);
    assert_eq!(app.status.revision, status_revision);
    assert!(!app.status.unsaved);
    assert!(app.save_at.is_none());
    assert!(!app.history.can_undo());
    assert_eq!(store.load()?, original);
    Ok(())
}

#[test]
fn browse_selection_is_renderable_and_session_only() -> Result<()> {
    let (_directory, store, mut app) = application()?;
    let before = app.state.clone();
    let owner = Id::new_v4();
    app.status.monitors.push(protocol::DisplayInfo {
        id: "test".into(),
        name: "Test monitor".into(),
        bounds: [0, 0, 1920, 1080],
        primary: true,
    });
    for preset in browse::presets() {
        let revision = app.status().revision;
        app.command(owner, Command::SelectBrowse { preset: preset.id })?;
        assert_eq!(app.state, before);
        assert_eq!(app.status().selected_preset, Some(preset.id));
        assert!(app.status().revision > revision);
        let (key, center) = app.frame_of(&app.state, app.focus).unwrap();
        assert_eq!(key.preset, preset.id);
        assert_eq!(center, [960, 540]);
        let rendered = app.render_preset(&app.state, key.preset).unwrap();
        assert_eq!(rendered.name, preset.name);
        assert_eq!(rendered.layers.len(), preset.layers.len());
        app.disconnect(owner);
        assert_eq!(app.status().selected_preset, Some(preset.id));
    }
    assert!(!app.history.can_undo());
    assert!(!app.status().unsaved);
    assert!(app.save_at.is_none());
    assert!(app.dirty_since.is_none());
    let selected = app.status().selected_preset;
    assert!(
        app.command(owner, Command::SelectBrowse { preset: Id::nil() })
            .is_err()
    );
    assert!(
        app.command(
            owner,
            Command::SelectBrowse {
                preset: before.presets[0].id
            }
        )
        .is_err()
    );
    assert_eq!(app.status().selected_preset, selected);
    app.command(owner, Command::SetVisibility { visible: false })?;
    assert!(app.presentation().is_none());
    app.command(
        owner,
        Command::SelectBrowse {
            preset: selected.unwrap(),
        },
    )?;
    assert!(!app.status().visible);
    app.command(owner, Command::ToggleVisibility)?;
    assert_eq!(app.status().selected_preset, selected);
    assert!(app.presentation().is_some());
    store.save(&app.state)?;
    let restarted = App::open(&store, true)?;
    assert_eq!(restarted.state.presets, before.presets);
    assert_eq!(
        restarted.status().selected_preset,
        Some(before.selected_preset().unwrap().id)
    );
    Ok(())
}

#[test]
fn saved_selection_and_hotkeys_replace_browse_even_for_the_same_saved_id() -> Result<()> {
    let (_directory, _store, mut app) = application()?;
    let owner = Id::new_v4();
    let saved = app.state.selected_preset().unwrap().id;
    let browse = browse::presets()[0].id;
    let chord = InputChord::key(0x12);
    app.state.profiles[0].bindings.push(Binding::new(
        chord.clone(),
        BindingAction::SelectPreset { preset: saved },
    ));
    let event = InputEvent {
        device: 1,
        key: chord.trigger,
        down: true,
    };
    app.command(owner, Command::SelectBrowse { preset: browse })?;
    let before = app.state.clone();
    assert!(app.input(event));
    assert_eq!(app.status().selected_preset, Some(saved));
    assert_eq!(app.state, before);
    assert!(!app.status().unsaved);

    // A held trigger must not immediately replace a newly chosen Browse card.
    app.command(owner, Command::SelectBrowse { preset: browse })?;
    assert!(!app.input(event));
    assert_eq!(app.status().selected_preset, Some(browse));
    app.input(InputEvent {
        down: false,
        ..event
    });
    app.command(owner, keyboard_mouse_capture(Id::new_v4()))?;
    app.input(event);
    assert_eq!(app.status().selected_preset, Some(browse));
    app.command(owner, Command::SelectPreset { preset: saved })?;
    assert_eq!(app.status().selected_preset, Some(saved));
    app.command(owner, Command::SelectBrowse { preset: browse })?;
    app.command(
        owner,
        Command::SelectProfile {
            profile: app.state.active_profile,
        },
    )?;
    assert_eq!(app.status().selected_preset, Some(saved));
    Ok(())
}

#[test]
fn saving_browse_and_output_changes_keep_the_temporary_selection() -> Result<()> {
    let (_directory, _store, mut app) = application()?;
    let owner = Id::new_v4();
    let preset = browse::presets().remove(0);
    app.command(owner, Command::SelectBrowse { preset: preset.id })?;
    app.command(
        owner,
        Command::AddPreset {
            preset: preset.clone(),
        },
    )?;
    assert_eq!(app.status().selected_preset, Some(preset.id));
    assert_ne!(app.state.presets.last().unwrap().id, preset.id);
    app.command(owner, Command::Undo)?;
    assert_eq!(app.status().selected_preset, Some(preset.id));
    let mut next = app.state.clone();
    next.profiles[0].scale = 2.0;
    next.settings.output_mode = OutputMode::GameBar;
    assert_eq!(
        app.selected_preset_of(&next, app.focus).unwrap().id,
        preset.id
    );
    assert!(app.render_preset(&next, preset.id).is_some());
    app.replace_state(next.clone());
    assert_eq!(app.status().selected_preset, Some(preset.id));
    next.profiles[0].selected_preset = next.presets[1].id;
    assert_eq!(
        app.selected_preset_of(&next, app.focus).unwrap().id,
        next.presets[1].id
    );
    assert!(app.render_preset(&next, preset.id).is_none());
    app.replace_state(next);
    assert!(app.browse_preset.is_none());
    Ok(())
}

#[test]
fn adding_a_design_is_independent_undoable_and_keeps_selection() -> Result<()> {
    let (_directory, _store, mut app) = application()?;
    let before = app.state.clone();
    let source = before.presets[0].clone();
    let owner = Id::new_v4();
    for _ in 0..2 {
        app.command(
            owner,
            Command::AddPreset {
                preset: source.clone(),
            },
        )?;
    }
    assert_eq!(app.state.presets.len(), before.presets.len() + 2);
    assert_eq!(app.state.active_profile(), before.active_profile());
    let copies = &app.state.presets[before.presets.len()..];
    assert_ne!(copies[0].id, copies[1].id);
    assert_ne!(copies[0].layers[0].id, source.layers[0].id);
    assert_eq!(copies[0].layers[0].content, source.layers[0].content);
    assert_eq!(copies[0].revision, 0);
    assert!(copies[1].modified_order > copies[0].modified_order);
    let mut invalid = source.clone();
    invalid.name.clear();
    let saved = app.state.clone();
    assert!(
        app.command(owner, Command::AddPreset { preset: invalid })
            .is_err()
    );
    assert_eq!(app.state, saved);
    app.command(owner, Command::Undo)?;
    app.command(owner, Command::Undo)?;
    assert_eq!(app.state.presets, before.presets);
    Ok(())
}

#[test]
fn status_notifications_advance_independently_of_persistent_state() -> Result<()> {
    let (_directory, _store, mut app) = application()?;
    let config_revision = app.state.revision;
    let subscription = app.status();
    app.status.widget.connected = true;
    app.changed(None, false);
    let connected = app.status();
    assert!(connected.revision > subscription.revision);
    assert!(connected.widget.connected);
    app.status.widget.connected = false;
    app.changed(None, false);
    assert!(app.status().revision > connected.revision);
    assert_eq!(app.state.revision, config_revision);
    Ok(())
}

#[test]
fn capture_cancel_is_idempotent_but_cannot_cancel_another_owner() -> Result<()> {
    let (_directory, _store, mut app) = application()?;
    let owner = Id::new_v4();
    app.command(owner, keyboard_mouse_capture(Id::nil()))?;
    assert!(
        app.command(Id::new_v4(), Command::CancelCapture { token: Id::nil() })
            .is_err()
    );
    assert!(app.input.capturing());
    app.command(owner, Command::CancelCapture { token: Id::nil() })?;
    app.command(owner, Command::CancelCapture { token: Id::nil() })?;
    assert!(!app.input.capturing());
    Ok(())
}

#[test]
fn pinned_edit_and_undo_preserve_global_selection() -> Result<()> {
    let (_directory, store, mut app) = application()?;
    let owner = Id::new_v4();
    let mut edited = app.state.presets[0].clone();
    let selected = app.state.presets[1].id;
    app.command(
        owner,
        Command::BeginEdit {
            preset: edited.id,
            expected_revision: edited.revision,
        },
    )?;
    app.command(owner, Command::SelectPreset { preset: selected })?;
    edited.name = "Pinned document".into();
    app.command(
        owner,
        Command::ReplacePreset {
            preset: edited.clone(),
            expected_revision: edited.revision,
        },
    )?;
    app.command(owner, Command::EndEdit)?;
    assert_eq!(app.state.selected_preset().unwrap().id, selected);
    assert_eq!(app.state.preset(edited.id).unwrap().name, "Pinned document");
    app.command(owner, Command::Undo)?;
    assert_eq!(app.state.selected_preset().unwrap().id, selected);
    assert_eq!(app.state.preset(edited.id).unwrap().name, "Classic");
    store.save(&app.state)?;
    app.saved(app.state.revision);
    assert_eq!(store.load()?, app.state);
    Ok(())
}

#[test]
fn inline_rename_is_atomic_and_undoable_without_changing_the_active_preset() -> Result<()> {
    let (_directory, _store, mut app) = application()?;
    let owner = Id::new_v4();
    let active = app.state.selected_preset().unwrap().id;
    let original = app.state.presets[1].clone();
    let mut renamed = original.clone();
    renamed.name = "Small dot".into();
    app.command(
        owner,
        Command::ReplacePreset {
            preset: renamed,
            expected_revision: original.revision,
        },
    )?;
    let stored = app.state.preset(original.id).unwrap();
    assert_eq!(stored.name, "Small dot");
    assert_eq!(stored.layers, original.layers);
    assert_eq!(app.state.selected_preset().unwrap().id, active);
    let before_invalid = app.state.clone();
    let mut invalid = stored.clone();
    invalid.name = " ".into();
    assert!(
        app.command(
            owner,
            Command::ReplacePreset {
                expected_revision: invalid.revision,
                preset: invalid,
            }
        )
        .is_err()
    );
    assert_eq!(app.state, before_invalid);
    app.command(owner, Command::Undo)?;
    assert_eq!(app.state.preset(original.id).unwrap().name, original.name);
    assert_eq!(app.state.selected_preset().unwrap().id, active);
    Ok(())
}

#[test]
fn invalid_locked_stale_and_oversized_edits_leave_state_unchanged() -> Result<()> {
    let (_directory, store, mut app) = application()?;
    let owner = Id::new_v4();
    let mut preset = app.state.presets[0].clone();
    preset.layers[0].locked = true;
    app.command(
        owner,
        Command::ReplacePreset {
            preset: preset.clone(),
            expected_revision: 0,
        },
    )?;
    preset = app.state.presets[0].clone();
    let before = app.state.clone();
    preset.layers[0].transform.x = 10.0;
    assert!(
        app.command(
            owner,
            Command::ReplacePreset {
                preset: preset.clone(),
                expected_revision: preset.revision
            }
        )
        .is_err()
    );
    assert_eq!(app.state, before);
    assert!(
        app.command(
            owner,
            Command::ReplacePreset {
                preset,
                expected_revision: 0
            }
        )
        .is_err()
    );
    assert_eq!(app.state, before);
    let mut other = app.state.presets[1].clone();
    other.layers[0].effects.blur = 64.0;
    other.layers[0].transform.scale = 16.0;
    other.layers[0].content = Content::Ellipse(Shape {
        width: 1000.0,
        height: 1000.0,
        ..Default::default()
    });
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut worker = crate::work::Work::start(store, move |result| {
        let _ = sender.send(result);
    })?;
    worker.try_submit(
        1,
        crate::work::Job::ValidatePreset {
            state: Box::new(app.state.clone()),
            preset: Box::new(other),
        },
    )?;
    assert!(
        receiver
            .recv_timeout(std::time::Duration::from_secs(30))?
            .result
            .is_err()
    );
    worker.try_submit(2, crate::work::Job::Shutdown)?;
    assert!(matches!(
        receiver
            .recv_timeout(std::time::Duration::from_secs(30))?
            .result?,
        crate::work::WorkReply::Stopped
    ));
    worker.join()?;
    assert_eq!(app.state, before);
    Ok(())
}

#[test]
fn deleting_referenced_preset_remaps_once_and_undo_restores_references() -> Result<()> {
    let (_directory, _store, mut app) = application()?;
    let owner = Id::new_v4();
    let target = app.state.presets[0].id;
    let replacement = app.state.presets[1].id;
    app.state.profiles[0].bindings.push(Binding::new(
        InputChord::key(0x12),
        BindingAction::SelectPreset { preset: target },
    ));
    app.state.profiles[0].actions.aim_action = AimAction::ShowPresetWhileHeld { preset: target };
    let before = app.state.clone();
    app.command(
        owner,
        Command::DeletePreset {
            preset: target,
            replacement,
        },
    )?;
    assert!(app.state.preset(target).is_none());
    assert_eq!(app.state.profiles[0].selected_preset, replacement);
    assert_eq!(
        app.state.profiles[0].actions.aim_action.target(),
        Some(replacement)
    );
    assert_eq!(
        app.state.profiles[0].bindings[0].action.target(),
        Some(replacement)
    );
    app.command(owner, Command::Undo)?;
    assert_eq!(app.state.profiles[0].bindings, before.profiles[0].bindings);
    assert_eq!(app.state.profiles[0].actions, before.profiles[0].actions);
    assert!(app.state.preset(target).is_some());
    Ok(())
}

#[test]
fn recovery_refuses_mutations_until_an_explicit_atomic_reset() -> Result<()> {
    let directory = tempfile::tempdir()?;
    fs::write(directory.path().join("state.json"), b"{broken settings")?;
    let store = Store::open(directory.path())?;
    let mut app = App::open(&store, true)?;
    assert!(app.status.recovery_required);
    assert!(!app.status().visible);
    assert_eq!(app.discord_style(), None);
    assert!(app.command(Id::nil(), Command::ToggleVisibility).is_err());
    assert_eq!(
        fs::read(directory.path().join("state.json"))?,
        b"{broken settings"
    );
    let reset = store.reset(&app.state)?;
    let mut app = App::open(&store, true)?;
    assert!(!app.status.recovery_required);
    assert_eq!(app.state, reset);
    assert_eq!(app.discord_style(), Some(DiscordStyle::Simple));
    app.command(Id::nil(), Command::ToggleVisibility)?;
    assert_ne!(app.state.base_visible, reset.base_visible);
    assert!(fs::read_dir(directory.path())?.any(|entry| {
        entry.is_ok_and(|entry| entry.file_name().to_string_lossy().starts_with("recovery-"))
    }));
    Ok(())
}

#[test]
fn failed_save_retains_memory_and_does_not_create_an_idle_retry_loop() -> Result<()> {
    #[cfg(windows)]
    use std::{fs::OpenOptions, os::windows::fs::OpenOptionsExt};
    let (directory, store, mut app) = application()?;
    store.save(&app.state)?;
    app.saved(app.state.revision);
    let original = store.load()?;
    #[cfg(target_os = "linux")]
    {
        fs::rename(
            directory.path().join("state.json"),
            directory.path().join("original"),
        )?;
        fs::create_dir(directory.path().join("state.json"))?;
    }
    #[cfg(windows)]
    let locked = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(directory.path().join("state.json"))?;
    app.command(Id::nil(), Command::ToggleVisibility)?;
    app.dirty();
    let error = store.save(&app.state).unwrap_err();
    app.save_failed(error.to_string());
    app.changed(None, false);
    assert!(app.status.unsaved);
    assert!(app.save_at.is_none());
    assert_ne!(app.state.base_visible, original.base_visible);
    #[cfg(windows)]
    drop(locked);
    #[cfg(target_os = "linux")]
    {
        fs::remove_dir(directory.path().join("state.json"))?;
        fs::rename(
            directory.path().join("original"),
            directory.path().join("state.json"),
        )?;
    }
    assert_eq!(store.load()?, original);
    store.save(&app.state)?;
    app.saved(app.state.revision);
    assert!(!app.status.unsaved);
    assert_eq!(store.load()?, app.state);
    Ok(())
}

#[test]
fn selection_cancels_capture_and_allows_a_new_capture() -> Result<()> {
    let (_directory, _store, mut app) = application()?;
    let owner = Id::new_v4();
    app.command(owner, keyboard_mouse_capture(Id::nil()))?;
    app.command(
        owner,
        Command::SelectPreset {
            preset: app.state.presets[1].id,
        },
    )?;
    assert!(!app.input.capturing());
    app.command(owner, keyboard_mouse_capture(Id::nil()))?;
    assert!(app.input.capturing());
    Ok(())
}

#[test]
fn stale_cancel_does_not_stop_a_replacement_capture() -> Result<()> {
    let (_directory, _store, mut app) = application()?;
    let owner = Id::new_v4();
    let old = Id::new_v4();
    let current = Id::new_v4();
    app.command(owner, keyboard_mouse_capture(old))?;
    app.command(owner, Command::CancelCapture { token: old })?;
    app.command(owner, keyboard_mouse_capture(current))?;
    app.command(owner, Command::CancelCapture { token: old })?;
    assert!(app.input.capturing());
    assert_eq!(app.capture_owner, Some((owner, current)));
    app.command(owner, Command::CancelCapture { token: current })?;
    assert!(!app.input.capturing());
    Ok(())
}

#[test]
fn visibility_toggle_releases_the_capture_lease_and_editor_modifiers() -> Result<()> {
    let (_directory, _store, mut app) = application()?;
    let owner = Id::new_v4();
    app.command(owner, keyboard_mouse_capture(Id::new_v4()))?;
    #[cfg(target_os = "linux")]
    app.input(InputEvent {
        device: crate::app::EDITOR_INPUT,
        key: InputChord::key(0x2a).trigger,
        down: true,
    });
    app.command(Id::nil(), Command::ToggleVisibility)?;
    assert_eq!(app.capture_owner, None);
    app.command(owner, keyboard_mouse_capture(Id::new_v4()))?;
    assert!(app.input.capturing());
    app.input(InputEvent {
        device: 42,
        key: InputChord::key(0x20).trigger,
        down: true,
    });
    assert!(!app.input.capturing());
    Ok(())
}
