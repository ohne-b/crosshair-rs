use std::{collections::BTreeSet, fs, io::Write, path::Path};

use anyhow::Result;
use crosshair_core::{
    AppProfile, AppState, Binding, BindingAction, Content, Id, Image, InputChord, InputKey,
    MAX_PORTABLE_BYTES, Point, SavedPosition,
    protocol::{ExportKind, StagingPurpose},
};
use crosshair_renderer::Renderer;

use super::{Staged, Store};

#[test]
fn preparing_a_reset_preserves_live_state_until_output_is_ready() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let store = Store::open(directory.path())?;
    let mut current = AppState::default();
    current.presets[0].name = "Keep until committed".into();
    store.save(&current)?;
    let prepared = store.prepare_reset(&current)?;
    assert_eq!(store.load()?, current);
    assert_ne!(prepared.presets[0].id, current.presets[0].id);
    store.install_recovery(&prepared)?;
    assert_eq!(store.load()?, prepared);
    Ok(())
}

fn add_image(
    store: &mut Store,
    state: &mut AppState,
    renderer: &mut Renderer,
    color: &str,
) -> Result<Id> {
    let owner = Id::new_v4();
    let stage = store.stage_begin(owner, StagingPurpose::Image)?;
    fs::write(
        &stage.path,
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='8' height='6'><rect width='8' height='6' fill='{color}'/></svg>"
        ),
    )?;
    let Staged::Image { id, asset } =
        store.stage_commit(owner, stage.token, None, state, renderer)?
    else {
        panic!("Expected image");
    };
    state.assets.insert(id, asset);
    Ok(id)
}

fn import_file(
    store: &mut Store,
    state: &AppState,
    renderer: &mut Renderer,
    path: &Path,
    replace: bool,
) -> Result<AppState> {
    let owner = Id::new_v4();
    let stage = store.stage_begin(owner, StagingPurpose::Import { replace })?;
    fs::copy(path, &stage.path)?;
    let Staged::Import { candidate, .. } =
        store.stage_commit(owner, stage.token, None, state, renderer)?
    else {
        panic!("Expected import");
    };
    Ok(candidate)
}

#[test]
fn portable_reads_old_versions_and_preserves_movement_and_aim_targets() -> Result<()> {
    use crosshair_core::{AimAction, Animation, AnimationTarget};
    let directory = tempfile::tempdir()?;
    let exports = tempfile::tempdir()?;
    let mut store = Store::open(directory.path())?;
    let mut renderer = Renderer::new()?;
    let mut state = AppState::default();
    state.profiles[0].actions.aim_action = AimAction::ShowPresetWhileHeld {
        preset: state.presets[1].id,
    };
    state.profiles[0].actions.movement[0] = Some(InputChord::key(0x10));
    state.profiles[0].actions.controller.aim = Some(crosshair_core::GamepadControl::LeftTrigger);
    state.presets[1].layers[0].animations = vec![Animation {
        trigger: crosshair_core::AnimationTrigger::Movement,
        target: AnimationTarget {
            x: Some(10.0),
            ..Default::default()
        },
        ..Default::default()
    }];
    let path = exports.path().join("profile.json");
    store.export(
        &state,
        ExportKind::Profile {
            profile: state.active_profile,
        },
        &path,
        &mut renderer,
    )?;
    let value: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    assert_eq!(value["version"], crosshair_core::SCHEMA_VERSION);
    let imported = import_file(
        &mut store,
        &AppState::default(),
        &mut renderer,
        &path,
        false,
    )?;
    let profile = imported.profiles.last().unwrap();
    assert_eq!(profile.actions.movement, state.profiles[0].actions.movement);
    assert_eq!(
        profile.actions.controller,
        state.profiles[0].actions.controller
    );
    let target = profile.actions.aim_action.target().unwrap();
    assert_ne!(target, state.presets[1].id);
    assert_eq!(
        imported.preset(target).unwrap().layers[0].animations,
        state.presets[1].layers[0].animations
    );
    let mut v2 = value;
    v2["version"] = 2.into();
    v2["state"]["schema_version"] = 2.into();
    for profile in v2["state"]["profiles"].as_array_mut().unwrap() {
        profile["actions"]
            .as_object_mut()
            .unwrap()
            .remove("controller");
        profile["actions"]
            .as_object_mut()
            .unwrap()
            .remove("movement");
    }
    for preset in v2["state"]["presets"].as_array_mut().unwrap() {
        for layer in preset["layers"].as_array_mut().unwrap() {
            if let Some(animations) = layer.as_object_mut().unwrap().remove("animations") {
                let mut animation = animations[0].clone();
                animation["trigger"] = "aim".into();
                layer["animation"] = animation;
            }
        }
    }
    fs::write(&path, serde_json::to_vec(&v2)?)?;
    let migrated = import_file(
        &mut store,
        &AppState::default(),
        &mut renderer,
        &path,
        false,
    )?;
    let profile = migrated.profiles.last().unwrap();
    assert_eq!(
        profile.actions.movement,
        crosshair_core::ActionBindings::default().movement
    );
    let target = profile.actions.aim_action.target().unwrap();
    assert_eq!(
        migrated.preset(target).unwrap().layers[0]
            .animations
            .first()
            .unwrap()
            .trigger,
        crosshair_core::AnimationTrigger::Aim
    );
    let mut legacy = serde_json::to_value(AppState::default())?;
    legacy["schema_version"] = 1.into();
    for profile in legacy["profiles"].as_array_mut().unwrap() {
        profile.as_object_mut().unwrap().remove("actions");
    }
    for preset in legacy["presets"].as_array_mut().unwrap() {
        for layer in preset["layers"].as_array_mut().unwrap() {
            layer.as_object_mut().unwrap().remove("animation");
        }
    }
    // State arrives before the version; decoding must defer migration until the complete envelope.
    fs::write(
        &path,
        format!(
            "{{\"state\":{legacy},\"assets\":[],\"kind\":\"all\",\"version\":1,\"format\":\"crosshair-rs\"}}"
        ),
    )?;
    let restored = import_file(&mut store, &state, &mut renderer, &path, true)?;
    assert_eq!(restored.schema_version, crosshair_core::SCHEMA_VERSION);
    assert!(
        restored
            .presets
            .iter()
            .flat_map(|p| &p.layers)
            .all(|l| l.animations.is_empty())
    );
    assert_eq!(
        restored.profiles[0].actions,
        crosshair_core::ActionBindings::default()
    );
    let invalid = fs::read_to_string(&path)?.replace("\"version\":1", "\"version\":3");
    fs::write(&path, invalid)?;
    assert!(import_file(&mut store, &state, &mut renderer, &path, false).is_err());
    assert_eq!(fs::read_dir(directory.path().join("staging"))?.count(), 0);
    Ok(())
}

#[test]
fn png_and_svg_export_the_base_pose_with_animation_definitions_present() -> Result<()> {
    use crosshair_core::{Animation, AnimationTarget};
    let directory = tempfile::tempdir()?;
    let exports = tempfile::tempdir()?;
    let store = Store::open(directory.path())?;
    let mut renderer = Renderer::new()?;
    let mut state = AppState::default();
    for svg in [false, true] {
        let kind = if svg {
            ExportKind::Svg {
                preset: state.presets[0].id,
            }
        } else {
            ExportKind::Png {
                preset: state.presets[0].id,
            }
        };
        let path = exports
            .path()
            .join(if svg { "base.svg" } else { "base.png" });
        state.presets[0].layers[0].animations.clear();
        store.export(&state, kind.clone(), &path, &mut renderer)?;
        let original = fs::read(&path)?;
        state.presets[0].layers[0].animations = vec![Animation {
            target: AnimationTarget {
                x: Some(30.0),
                opacity: Some(0.0),
                ..Default::default()
            },
            ..Default::default()
        }];
        store.export(&state, kind, &path, &mut renderer)?;
        assert_eq!(fs::read(&path)?, original);
    }
    Ok(())
}

#[test]
fn first_save_leaves_a_recoverable_backup_when_the_primary_is_missing() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let state = AppState {
        base_visible: false,
        ..AppState::default()
    };
    let store = Store::open(directory.path())?;
    store.save(&state)?;
    drop(store);
    // This is the on-disk state after publishing the backup but before publishing the primary.
    fs::remove_file(directory.path().join("state.json"))?;
    let store = Store::open(directory.path())?;
    assert!(store.load().is_err());
    assert_eq!(store.recover_backup()?, state);
    assert_eq!(store.load()?, state);
    Ok(())
}

#[test]
fn existing_assets_or_backup_prevent_missing_settings_defaults() -> Result<()> {
    for evidence in ["asset", "backup", "marker"] {
        let directory = tempfile::tempdir()?;
        let store = Store::open(directory.path())?;
        match evidence {
            "asset" => fs::write(store.asset_path(Id::new_v4()), b"preserved")?,
            "backup" => fs::write(directory.path().join("state.backup.json"), b"preserved")?,
            _ => fs::write(directory.path().join("initialized"), b"1")?,
        }
        assert!(store.load().is_err());
        assert!(!directory.path().join("state.json").exists());
    }
    Ok(())
}

#[test]
fn staging_is_owned_bounded_and_removed_on_disconnect_or_failure() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut store = Store::open(directory.path())?;
    let mut renderer = Renderer::new()?;
    let state = AppState::default();
    let owner = Id::new_v4();
    let stage = store.stage_begin(owner, StagingPurpose::Image)?;
    assert!(store.discard_staging(Id::new_v4(), stage.token).is_err());
    assert!(
        store
            .stage_commit(Id::new_v4(), stage.token, None, &state, &mut renderer)
            .is_err()
    );
    assert!(stage.path.exists());
    fs::write(&stage.path, b"invalid image")?;
    assert!(
        store
            .stage_commit(owner, stage.token, None, &state, &mut renderer)
            .is_err()
    );
    assert!(!stage.path.exists());
    for _ in 0..4 {
        store.stage_begin(owner, StagingPurpose::Image)?;
    }
    assert!(store.stage_begin(owner, StagingPurpose::Image).is_err());
    assert_eq!(store.disconnect(owner)?, 4);
    assert_eq!(fs::read_dir(directory.path().join("staging"))?.count(), 0);
    for replace in [false, true] {
        let stage = store.stage_begin(owner, StagingPurpose::Import { replace })?;
        fs::OpenOptions::new()
            .write(true)
            .open(&stage.path)?
            .set_len(MAX_PORTABLE_BYTES + 1)?;
        let error = store
            .stage_commit(owner, stage.token, None, &state, &mut renderer)
            .unwrap_err();
        assert_eq!(error.to_string(), "Transfer exceeds its size limit");
        assert!(!stage.path.exists());
    }
    Ok(())
}

#[test]
fn discord_presence_stays_off_when_a_missing_asset_prevents_loading_preferences() -> Result<()> {
    use crate::app::App;
    use crosshair_core::DiscordStyle;

    let directory = tempfile::tempdir()?;
    let mut store = Store::open(directory.path())?;
    let mut app = App::open(&store, true)?;
    assert_eq!(app.discord_style(), Some(DiscordStyle::Simple));
    app.state.settings.discord_presence = false;
    store.save(&app.state)?;

    let image = add_image(&mut store, &mut app.state, &mut Renderer::new()?, "red")?;
    app.state.presets[0].layers[0].content = Content::Image(Image::new(image, 8.0, 6.0));
    store.save(&app.state)?;
    fs::remove_file(store.asset_path(image))?;

    let fallback = App::open(&store, true)?;
    assert!(fallback.status.recovery_required);
    assert_eq!(fallback.discord_style(), None);
    store.recover_backup()?;
    let restored = App::open(&store, true)?;
    assert!(!restored.status.recovery_required);
    assert_eq!(restored.discord_style(), None);
    Ok(())
}

#[test]
fn exhausted_revision_rejects_an_image_before_writing_its_source() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut store = Store::open(directory.path())?;
    let mut state = AppState {
        revision: u64::MAX,
        ..Default::default()
    };
    let error = add_image(&mut store, &mut state, &mut Renderer::new()?, "red").unwrap_err();
    assert!(error.to_string().contains("Revision counter"));
    assert!(store.pending_assets.borrow().is_empty());
    assert_eq!(fs::read_dir(directory.path().join("assets"))?.count(), 0);
    Ok(())
}

#[test]
fn first_save_after_disconnect_preserves_the_image_and_backup() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut store = Store::open(directory.path())?;
    let mut renderer = Renderer::new()?;
    let mut state = AppState::default();
    // Allow creating files but deny opening the directory for sync. Root bypasses this.
    #[cfg(target_os = "linux")]
    if !rustix::process::geteuid().is_root() {
        use std::os::unix::fs::PermissionsExt;
        let assets = directory.path().join("assets");
        fs::set_permissions(&assets, fs::Permissions::from_mode(0o300))?;
        let result = add_image(&mut store, &mut state, &mut renderer, "red");
        fs::set_permissions(&assets, fs::Permissions::from_mode(0o700))?;
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("sync the image directory")
        );
        assert!(store.pending_assets.borrow().is_empty());
        assert_eq!(fs::read_dir(&assets)?.count(), 0);
        assert_eq!(fs::read_dir(directory.path().join("staging"))?.count(), 0);
    }

    let id = add_image(&mut store, &mut state, &mut renderer, "red")?;
    state.presets[0].layers[0].content = Content::Image(Image::new(id, 8.0, 6.0));
    let owner = store.pending_assets.borrow()[&id].unwrap();
    store.disconnect(owner)?;
    store.save(&state)?;
    drop(store);
    let reopened = Store::open(directory.path())?;
    assert_eq!(reopened.load()?, state);
    assert_eq!(reopened.recover_backup()?, state);
    Ok(())
}

#[test]
fn image_content_is_deduplicated_verified_and_never_overwritten() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut store = Store::open(directory.path())?;
    let mut renderer = Renderer::new()?;
    let mut state = AppState::default();
    let id = add_image(&mut store, &mut state, &mut renderer, "red")?;
    assert_eq!(id, add_image(&mut store, &mut state, &mut renderer, "red")?);
    assert_eq!(state.assets.len(), 1);
    let data = store.read_asset(&state, id)?;
    assert!(store.adopt(id, &data).is_err());
    assert_eq!(fs::read(store.asset_path(id))?, data.bytes.as_ref());
    store.save(&state)?;
    fs::write(store.asset_path(id), b"tampered")?;
    assert!(store.read_asset(&state, id).is_err());
    assert!(store.load().is_err());
    Ok(())
}

#[test]
fn asset_chunks_reuse_verified_bytes_only_for_the_same_id_and_metadata() -> Result<()> {
    use crosshair_core::protocol::CHUNK_BYTES;

    let directory = tempfile::tempdir()?;
    let store = Store::open(directory.path())?;
    let id = Id::new_v4();
    let mut svg = b"<svg xmlns='http://www.w3.org/2000/svg' width='8' height='8'>
        <rect width='8' height='8'/></svg>"
        .to_vec();
    svg.resize(CHUNK_BYTES + 1, b' ');
    let (data, metadata) = super::assets::inspect(svg.into(), &mut Renderer::new()?)?;
    store.adopt(id, &data)?;

    let (first, complete) = store.read_asset_chunk(id, metadata.clone(), 0)?;
    assert_eq!(first, &data.bytes[..CHUNK_BYTES]);
    assert!(!complete);
    let offset = CHUNK_BYTES as u64;
    assert!(
        store
            .read_asset_chunk(id, metadata.clone(), offset + 2)
            .is_err()
    );

    fs::write(store.asset_path(id), vec![0; data.bytes.len()])?;
    assert_eq!(
        store.read_asset_chunk(id, metadata.clone(), offset)?,
        (vec![b' '], true)
    );
    assert!(
        store
            .read_asset_chunk(Id::new_v4(), metadata.clone(), offset)
            .is_err()
    );
    let mut changed = metadata.clone();
    changed.width += 1;
    assert!(store.read_asset_chunk(id, changed, offset).is_err());
    assert!(store.read_asset_chunk(id, metadata, 0).is_err());
    Ok(())
}

#[test]
fn import_preview_locks_exact_bytes_without_adopting_assets() -> Result<()> {
    let source_dir = tempfile::tempdir()?;
    let target_dir = tempfile::tempdir()?;
    let exports = tempfile::tempdir()?;
    let mut source = Store::open(source_dir.path())?;
    let mut target = Store::open(target_dir.path())?;
    let mut renderer = Renderer::new()?;
    let mut state = AppState::default();
    let image = add_image(&mut source, &mut state, &mut renderer, "red")?;
    state.presets[0].layers[0].content = Content::Image(Image::new(image, 8.0, 6.0));
    let preset = &state.presets[0];
    let path = exports.path().join("preset.json");
    source.export(
        &state,
        ExportKind::Preset { preset: preset.id },
        &path,
        &mut renderer,
    )?;
    let owner = Id::new_v4();
    let original = fs::read(&path)?;
    let all = exports.path().join("all.json");
    source.export(&state, ExportKind::All, &all, &mut renderer)?;
    #[cfg(target_os = "linux")]
    for (document, replace_file) in [(&path, false), (&path, true), (&all, false)] {
        let stage = target.stage_begin(owner, StagingPurpose::Import { replace: false })?;
        let mut bytes = fs::read(document)?;
        bytes.push(b'\n');
        fs::write(&stage.path, &bytes)?;
        let preview = target.preview_import(owner, stage.token, false, &mut renderer)?;
        assert_eq!(preview.is_some(), document == &path);
        *bytes.last_mut().unwrap() = b' ';
        if replace_file {
            let other = stage.path.with_extension("tmp");
            fs::write(&other, bytes)?;
            fs::rename(other, &stage.path)?;
        } else {
            fs::write(&stage.path, bytes)?;
        }
        let error = target
            .stage_commit(
                owner,
                stage.token,
                replace_file.then(|| "Mint".into()),
                &AppState::default(),
                &mut renderer,
            )
            .unwrap_err();
        assert!(error.to_string().contains("changed after preview"));
        assert!(target.pending_assets.borrow().is_empty());
        assert_eq!(fs::read_dir(target_dir.path().join("assets"))?.count(), 0);
        assert_eq!(fs::read_dir(target_dir.path().join("staging"))?.count(), 0);
    }
    for confirm in [false, true] {
        let stage = target.stage_begin(owner, StagingPurpose::Import { replace: false })?;
        fs::copy(&path, &stage.path)?;
        assert!(
            target
                .preview_import(Id::new_v4(), stage.token, true, &mut renderer)
                .is_err()
        );
        let (name, preview) = target
            .preview_import(owner, stage.token, true, &mut renderer)?
            .unwrap();
        assert_eq!(name, preset.name);
        let expected = renderer
            .render(preset, 1.0, &|id| source.read_asset(&state, id))?
            .thumbnail(96, 1.0)?;
        assert_eq!(preview.pixels, expected.pixels);
        assert!(target.pending_assets.borrow().is_empty());
        #[cfg(windows)]
        assert!(fs::write(&stage.path, b"changed").is_err());
        if confirm {
            let current = AppState::default();
            let Staged::Import {
                candidate,
                replace: false,
            } = target.stage_commit(
                owner,
                stage.token,
                Some("Mint".into()),
                &current,
                &mut renderer,
            )?
            else {
                panic!("expected import")
            };
            assert_eq!(candidate.presets[..current.presets.len()], current.presets);
            assert_eq!(candidate.presets.last().unwrap().name, "Mint");
            assert_ne!(candidate.presets.last().unwrap().id, preset.id);
            assert_eq!(fs::read(&path)?, original);
        } else {
            assert!(target.discard_staging(owner, stage.token)?);
        }
        assert!(!stage.path.exists());
    }
    let stage = target.stage_begin(owner, StagingPurpose::Import { replace: false })?;
    fs::copy(all, &stage.path)?;
    assert!(
        target
            .preview_import(owner, stage.token, true, &mut renderer)
            .is_err()
    );
    assert!(
        target
            .preview_import(owner, stage.token, false, &mut renderer)?
            .is_none()
    );
    drop(target);
    assert!(!stage.path.exists());
    Ok(())
}

#[test]
fn all_data_round_trip_remaps_every_reference_and_backup_is_self_contained() -> Result<()> {
    let source_dir = tempfile::tempdir()?;
    let target_dir = tempfile::tempdir()?;
    let exports = tempfile::tempdir()?;
    let mut source = Store::open(source_dir.path())?;
    let mut target = Store::open(target_dir.path())?;
    let mut renderer = Renderer::new()?;
    let mut state = AppState::default();
    state.settings.app_filter.mode = crosshair_core::AppFilterMode::Only;
    state.settings.app_filter.add("Game.exe")?;
    state.settings.app_profiles.push(AppProfile {
        app: "Game.exe".into(),
        profile: state.active_profile,
    });
    let image = add_image(&mut source, &mut state, &mut renderer, "red")?;
    state.presets[0].layers[0].content = Content::Image(Image::new(image, 8.0, 6.0));
    let old_preset = state.presets[0].id;
    let old_profile = state.profiles[0].id;
    state.profiles[0].bindings.push(Binding::new(
        InputChord {
            trigger: InputKey::Mouse { button: 4 },
            modifiers: Vec::new(),
        },
        BindingAction::SelectPreset { preset: old_preset },
    ));
    state.profiles[0].positions.push(SavedPosition {
        id: Id::new_v4(),
        name: "Position".into(),
        offset: Point { x: 10.0, y: 0.0 },
        scale: 1.0,
    });
    let path = exports.path().join("all.json");
    source.export(&state, ExportKind::All, &path, &mut renderer)?;
    let current = AppState::default();
    let restored = import_file(&mut target, &current, &mut renderer, &path, true)?;
    assert_eq!(restored.settings.app_filter, state.settings.app_filter);
    assert_eq!(
        restored.settings.assigned_profile("game.exe"),
        Some(restored.active_profile)
    );
    assert_eq!(restored.presets.len(), state.presets.len());
    assert_ne!(restored.presets[0].id, old_preset);
    assert_ne!(restored.profiles[0].id, old_profile);
    assert_eq!(restored.active_profile, restored.profiles[0].id);
    assert_eq!(restored.profiles[0].selected_preset, restored.presets[0].id);
    assert_eq!(
        restored.profiles[0].bindings[0].action.target(),
        Some(restored.presets[0].id)
    );
    assert_ne!(
        restored.profiles[0].positions[0].id,
        state.profiles[0].positions[0].id
    );
    let restored_image = restored.presets[0].layers[0].content.asset_id().unwrap();
    assert_ne!(restored_image, image);
    assert_eq!(
        target.read_asset(&restored, restored_image)?.bytes,
        source.read_asset(&state, image)?.bytes
    );
    target.save(&restored)?;
    assert_eq!(target.load()?, restored);
    assert_eq!(fs::read_dir(target_dir.path().join("backups"))?.count(), 1);
    let merged = import_file(&mut target, &restored, &mut renderer, &path, false)?;
    assert_eq!(merged.presets.len(), restored.presets.len() * 2);
    assert_eq!(merged.assets.len(), 1);
    assert_eq!(merged.active_profile, restored.active_profile);
    Ok(())
}

#[test]
fn preset_and_profile_exports_include_only_their_dependencies() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let exports = tempfile::tempdir()?;
    let mut store = Store::open(directory.path())?;
    let mut renderer = Renderer::new()?;
    let mut state = AppState::default();
    state.settings.app_filter.add("PrivateApp.exe")?;
    state.settings.app_profiles.push(AppProfile {
        app: "PrivateApp.exe".into(),
        profile: state.active_profile,
    });
    let preset = exports.path().join("preset.json");
    store.export(
        &state,
        ExportKind::Preset {
            preset: state.presets[0].id,
        },
        &preset,
        &mut renderer,
    )?;
    let merged = import_file(&mut store, &state, &mut renderer, &preset, false)?;
    assert_eq!(merged.presets.len(), state.presets.len() + 1);
    assert_eq!(merged.profiles.len(), state.profiles.len());
    assert!(import_file(&mut store, &state, &mut renderer, &preset, true).is_err());
    let profile = exports.path().join("profile.json");
    store.export(
        &state,
        ExportKind::Profile {
            profile: state.profiles[0].id,
        },
        &profile,
        &mut renderer,
    )?;
    let merged = import_file(&mut store, &state, &mut renderer, &profile, false)?;
    for path in [&preset, &profile] {
        let value: serde_json::Value = serde_json::from_slice(&fs::read(path)?)?;
        assert!(value["state"]["settings"].get("app_filter").is_none());
        assert!(value["state"]["settings"].get("app_profiles").is_none());
    }
    assert_eq!(merged.settings.app_profiles, state.settings.app_profiles);
    assert_eq!(merged.presets.len(), state.presets.len() + 1);
    assert_eq!(merged.profiles.len(), state.profiles.len() + 1);
    let png = exports.path().join("crosshair.png");
    store.export(
        &state,
        ExportKind::Png {
            preset: state.presets[0].id,
        },
        &png,
        &mut renderer,
    )?;
    assert!(fs::read(png)?.starts_with(b"\x89PNG"));
    assert!(
        store
            .export(
                &state,
                ExportKind::All,
                &directory.path().join("state.json"),
                &mut renderer
            )
            .is_err()
    );
    Ok(())
}

#[test]
fn failed_adoption_rolls_back_sources_and_malformed_import_preserves_live_data() -> Result<()> {
    let source_dir = tempfile::tempdir()?;
    let target_dir = tempfile::tempdir()?;
    let exports = tempfile::tempdir()?;
    let mut source = Store::open(source_dir.path())?;
    let mut target = Store::open(target_dir.path())?;
    let mut renderer = Renderer::new()?;
    let mut state = AppState::default();
    add_image(&mut source, &mut state, &mut renderer, "red")?;
    add_image(&mut source, &mut state, &mut renderer, "green")?;
    let path = exports.path().join("all.json");
    source.export(&state, ExportKind::All, &path, &mut renderer)?;
    let current = AppState::default();
    target.save(&current)?;
    let mut pending = current.clone();
    let existing = add_image(&mut target, &mut pending, &mut renderer, "blue")?;
    let leases = target.pending_assets.borrow().clone();
    target.fail_adoption_after.set(Some(1));
    let error = import_file(&mut target, &current, &mut renderer, &path, false).unwrap_err();
    assert!(error.to_string().contains("Injected adoption failure"));
    assert_eq!(*target.pending_assets.borrow(), leases);
    target.read_asset(&pending, existing)?;
    assert_eq!(fs::read_dir(target_dir.path().join("assets"))?.count(), 1);
    assert_eq!(fs::read_dir(target_dir.path().join("staging"))?.count(), 0);
    assert_eq!(target.load()?, current);
    target.fail_adoption_after.set(None);
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    json["state"]["profiles"][0]["selected_preset"] = serde_json::json!(Id::new_v4());
    fs::write(&path, serde_json::to_vec(&json)?)?;
    assert!(import_file(&mut target, &current, &mut renderer, &path, false).is_err());
    assert_eq!(target.load()?, current);
    assert_eq!(fs::read_dir(target_dir.path().join("assets"))?.count(), 1);
    Ok(())
}

#[test]
fn recovery_rechecks_image_bytes_before_replacing_the_live_file() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut store = Store::open(directory.path())?;
    let mut state = AppState::default();
    let image = add_image(&mut store, &mut state, &mut Renderer::new()?, "red")?;
    state.presets[0].layers[0].content = Content::Image(Image::new(image, 8.0, 6.0));
    store.save(&state)?;
    let current = directory.path().join("state.json");
    fs::write(&current, b"{broken")?;
    let prepared = store.prepare_recovery(|candidate| {
        store.read_asset(candidate, image)?;
        Ok(())
    })?;
    let path = store.asset_path(image);
    fs::write(&path, fs::read_to_string(&path)?.replace("red", "tan"))?;
    assert!(store.install_recovery(&prepared).is_err());
    assert_eq!(fs::read(current)?, b"{broken");
    Ok(())
}

#[test]
fn backup_recovery_preserves_corruption_and_gc_respects_backup_and_history() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut store = Store::open(directory.path())?;
    let mut renderer = Renderer::new()?;
    let mut state = AppState::default();
    let image = add_image(&mut store, &mut state, &mut renderer, "red")?;
    store.save(&state)?;
    state.assets.clear();
    state.revision += 1;
    store.save(&state)?;
    assert_eq!(store.collect_assets(&state, &BTreeSet::new())?, 0);
    store.save(&state)?;
    assert_eq!(store.collect_assets(&state, &BTreeSet::new())?, 0);
    let previous = state.clone();
    state.base_visible = !state.base_visible;
    state.revision += 1;
    store.save(&state)?;
    assert_eq!(store.collect_assets(&state, &BTreeSet::from([image]))?, 0);
    assert_eq!(store.collect_assets(&state, &BTreeSet::new())?, 1);
    fs::write(directory.path().join("state.json"), b"{broken")?;
    assert!(store.save(&state).is_err());
    assert_eq!(store.recover_backup()?, previous);
    assert_eq!(store.load()?, previous);
    assert!(
        fs::read_dir(directory.path())?.any(|entry| entry.is_ok_and(|entry| entry
            .file_name()
            .to_string_lossy()
            .starts_with("state-recovery-")))
    );
    assert!(store.collect_assets(&previous, &BTreeSet::new()).is_err());
    Ok(())
}

#[test]
fn interrupted_atomic_write_retains_destination_and_removes_temporary_file() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("export.json");
    fs::write(&path, b"original")?;
    let result = super::state::atomic_write(&path, |file| {
        file.write_all(b"partial")?;
        anyhow::bail!("Injected disk failure")
    });
    assert!(result.is_err());
    assert_eq!(fs::read(&path)?, b"original");
    assert_eq!(fs::read_dir(directory.path())?.count(), 1);
    Ok(())
}

#[test]
fn staged_document_rejects_wrong_target_or_revision_without_replacing_state() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut store = Store::open(directory.path())?;
    let mut renderer = Renderer::new()?;
    let state = AppState::default();
    let owner = Id::new_v4();
    let stage = store.stage_begin(
        owner,
        StagingPurpose::Document {
            preview: false,
            preset: state.presets[0].id,
            expected_revision: 1,
        },
    )?;
    fs::write(&stage.path, serde_json::to_vec(&state.presets[0])?)?;
    assert!(
        store
            .stage_commit(owner, stage.token, None, &state, &mut renderer)
            .is_err()
    );
    let stage = store.stage_begin(
        owner,
        StagingPurpose::Document {
            preview: false,
            preset: state.presets[0].id,
            expected_revision: 0,
        },
    )?;
    fs::write(&stage.path, serde_json::to_vec(&state.presets[1])?)?;
    assert!(
        store
            .stage_commit(owner, stage.token, None, &state, &mut renderer)
            .is_err()
    );
    Ok(())
}

#[test]
fn explicit_reset_and_recovery_export_preserve_unreadable_originals() -> Result<()> {
    use base64::{Engine, engine::general_purpose::STANDARD};

    let directory = tempfile::tempdir()?;
    let exports = tempfile::tempdir()?;
    let store = Store::open(directory.path())?;
    let mut renderer = Renderer::new()?;
    let state = AppState {
        revision: 42,
        ..Default::default()
    };
    fs::write(directory.path().join("state.json"), b"{damaged-original")?;
    fs::write(directory.path().join("state.backup.json"), b"old backup")?;
    let retained = Id::new_v4();
    fs::write(store.asset_path(retained), b"unreferenced image")?;
    let path = exports.path().join("recovery.json");
    store.export(&state, ExportKind::Recovery, &path, &mut renderer)?;
    let exported: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    assert_eq!(exported["format"], "crosshair-rs-recovery");
    assert_eq!(exported["files"][0]["path"], "state.json");
    assert_eq!(exported["files"][1]["path"], "state.backup.json");
    assert_eq!(exported["files"][2]["path"], format!("assets/{retained}"));
    assert_eq!(
        exported["files"][2]["data"],
        STANDARD.encode(b"unreferenced image")
    );
    let reset = store.reset(&state)?;
    assert_eq!(reset.revision, 43);
    assert_eq!(store.load()?, reset);
    let preserved = fs::read_dir(directory.path())?
        .filter_map(|entry| entry.ok())
        .find(|entry| entry.file_name().to_string_lossy().starts_with("recovery-"))
        .unwrap();
    assert_eq!(
        fs::read(preserved.path().join("state.json"))?,
        b"{damaged-original"
    );
    assert_eq!(
        fs::read(preserved.path().join("state.backup.json"))?,
        b"old backup"
    );
    assert_eq!(
        fs::read(preserved.path().join("assets").join(retained.to_string()))?,
        b"unreferenced image"
    );
    assert_eq!(
        serde_json::from_slice::<AppState>(&fs::read(preserved.path().join("ram-state.json"))?)?,
        state
    );
    Ok(())
}

#[test]
fn portable_component_limits_apply_before_unbounded_string_allocation() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut store = Store::open(directory.path())?;
    let mut renderer = Renderer::new()?;
    let state = AppState::default();
    let owner = Id::new_v4();
    let backup = fs::read(store.create_backup(&state)?)?;
    for extra in [0, 1] {
        let stage = store.stage_begin(owner, StagingPurpose::Import { replace: false })?;
        // A root metadata key is read as a String. Both documents are valid JSON.
        let key_len = crosshair_core::MAX_CONFIG_BYTES + 1024 + extra - b"\"\":null".len();
        let mut file = fs::File::create(&stage.path)?;
        file.write_all(b"{\"")?;
        file.write_all(&vec![b'x'; key_len])?;
        file.write_all(b"\":null,")?;
        file.write_all(&backup[1..])?;
        drop(file);
        let result = store.stage_commit(owner, stage.token, None, &state, &mut renderer);
        if extra == 0 {
            assert!(matches!(result?, Staged::Import { .. }));
        } else {
            assert!(
                result
                    .unwrap_err()
                    .to_string()
                    .starts_with("JSON component or document exceeds its size limit")
            );
        }
        assert!(!stage.path.exists());
    }
    Ok(())
}

#[test]
fn exporting_unsent_draft_never_mutates_authoritative_state() -> Result<()> {
    use crosshair_core::{Animation, AnimationTarget, Layer};
    let directory = tempfile::tempdir()?;
    let exports = tempfile::tempdir()?;
    let mut store = Store::open(directory.path())?;
    let mut renderer = Renderer::new()?;
    let state = AppState::default();
    store.save(&state)?;
    let mut draft = state.presets[0].clone();
    draft.name = "Unsent draft".into();
    let mut ring = Layer::new("Outer ring", Content::Ellipse(Default::default()));
    ring.animations.push(Animation {
        target: AnimationTarget {
            x: Some(6.0),
            ..Default::default()
        },
        ..Default::default()
    });
    draft.layers.push(ring);
    for png in [false, true] {
        let destination = exports
            .path()
            .join(if png { "draft.png" } else { "draft.json" });
        let owner = Id::new_v4();
        let stage = store.stage_begin(
            owner,
            StagingPurpose::ExportDraft {
                destination: destination.to_string_lossy().into_owned(),
                format: if png {
                    crosshair_core::protocol::DraftFormat::Png
                } else {
                    crosshair_core::protocol::DraftFormat::Preset
                },
            },
        )?;
        fs::write(&stage.path, serde_json::to_vec(&draft)?)?;
        assert!(matches!(
            store.stage_commit(owner, stage.token, None, &state, &mut renderer)?,
            Staged::Exported
        ));
        assert!(destination.exists());
        assert_eq!(store.load()?, state);
    }
    let mut imported = import_file(
        &mut store,
        &state,
        &mut renderer,
        &exports.path().join("draft.json"),
        false,
    )?;
    assert_eq!(imported.presets.len(), state.presets.len() + 1);
    let restored = imported
        .presets
        .iter_mut()
        .find(|p| p.name == draft.name)
        .unwrap();
    assert_ne!(restored.id, draft.id);
    assert_eq!(restored.layers.len(), draft.layers.len());
    for (actual, original) in restored.layers.iter().zip(&draft.layers) {
        assert_ne!(actual.id, original.id);
        assert_eq!(
            actual,
            &Layer {
                id: actual.id,
                ..original.clone()
            }
        );
    }
    restored.layers[1].animations[0].target.x = Some(12.0);
    store.save(&imported)?;
    assert_eq!(store.load()?, imported);
    Ok(())
}

#[test]
fn save_queued_before_asset_publication_cannot_collect_new_adoptions() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut store = Store::open(directory.path())?;
    let state = AppState::default();
    let mut renderer = Renderer::new()?;
    let owner = Id::new_v4();
    store.save(&state)?;
    let stage = store.stage_begin(owner, StagingPurpose::Image)?;
    fs::write(&stage.path, b"<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'><rect width='4' height='4'/></svg>")?;
    let Staged::Image { id, asset } =
        store.stage_commit(owner, stage.token, None, &state, &mut renderer)?
    else {
        panic!("Expected image");
    };
    store.save(&state)?;
    assert_eq!(store.collect_assets(&state, &BTreeSet::new())?, 0);
    assert!(store.asset_path(id).exists());
    let mut published = state.clone();
    published.assets.insert(id, asset);
    store.save(&published)?;
    assert!(store.pending_assets.borrow().is_empty());
    store.disconnect(owner)?;
    assert_eq!(store.collect_assets(&published, &BTreeSet::new())?, 0);
    Ok(())
}

/// Run explicitly: this fixture uses about 1.5 GiB of temporary disk, while each
/// decoder sees only one bounded asset at a time.
#[test]
#[ignore = "near-512 MiB streaming backup/restore stress fixture"]
fn near_limit_portable_backup_round_trip() -> Result<()> {
    use std::sync::Arc;
    let source_dir = tempfile::tempdir()?;
    let target_dir = tempfile::tempdir()?;
    let exports = tempfile::tempdir()?;
    let source = Store::open(source_dir.path())?;
    let mut target = Store::open(target_dir.path())?;
    let mut state = AppState::default();
    let mut renderer = Renderer::new()?;
    for index in 0..48 {
        let size =
            crosshair_core::MAX_ASSET_BYTES as usize - if index == 47 { 64 * 1024 } else { 0 };
        let mut source_bytes = format!("<svg xmlns='http://www.w3.org/2000/svg' width='8' height='8'><rect width='8' height='8' fill='red'/><!--fixture-{index} ").into_bytes();
        let suffix = b"--></svg>";
        source_bytes.resize(size - suffix.len(), b' ');
        source_bytes.extend_from_slice(suffix);
        let (data, metadata) = super::assets::inspect(Arc::from(source_bytes), &mut renderer)?;
        let id = Id::new_v4();
        source.adopt(id, &data)?;
        state.assets.insert(id, metadata);
    }
    crosshair_core::validate_state(&state)?;
    let path = exports.path().join("near-limit.json");
    source.export(&state, ExportKind::All, &path, &mut renderer)?;
    let bytes = fs::metadata(&path)?.len();
    assert!(bytes > 511 * 1024 * 1024 && bytes <= MAX_PORTABLE_BYTES);
    fs::OpenOptions::new()
        .append(true)
        .open(&path)?
        .write_all(&vec![b' '; (MAX_PORTABLE_BYTES - bytes) as usize])?;
    let restored = import_file(
        &mut target,
        &AppState::default(),
        &mut renderer,
        &path,
        true,
    )?;
    assert_eq!(restored.assets.len(), 48);
    target.save(&restored)?;
    assert_eq!(target.load()?, restored);
    assert_eq!(fs::read_dir(target_dir.path().join("staging"))?.count(), 0);
    Ok(())
}

#[test]
fn import_checks_new_scales_against_existing_presets_and_new_presets_at_existing_scales()
-> Result<()> {
    let directory = tempfile::tempdir()?;
    let exports = tempfile::tempdir()?;
    let mut store = Store::open(directory.path())?;
    let mut renderer = Renderer::new()?;
    let mut large = AppState::default();
    large.presets[0].layers[0].content = Content::Rectangle(crosshair_core::Rectangle {
        width: 600.0,
        height: 8.0,
        ..Default::default()
    });
    let mut scaled = AppState::default();
    scaled.profiles[0].scale = 2.0;
    let path = exports.path().join("import.json");
    for (current, imported) in [(&large, &scaled), (&scaled, &large)] {
        store.export(imported, ExportKind::All, &path, &mut renderer)?;
        assert!(import_file(&mut store, current, &mut renderer, &path, false).is_err());
    }
    Ok(())
}

#[test]
fn portable_metadata_and_whitespace_do_not_hide_invalid_content() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let exports = tempfile::tempdir()?;
    let mut store = Store::open(directory.path())?;
    let mut renderer = Renderer::new()?;
    let state = AppState::default();
    let path = exports.path().join("all.json");
    store.export(&state, ExportKind::All, &path, &mut renderer)?;
    let document = fs::read_to_string(&path)?;
    let extended = document.replacen('{', r#"{"exportedBy":{"version":1},"#, 1);
    fs::write(&path, format!("{extended}{}", " ".repeat(2048)))?;
    import_file(&mut store, &state, &mut renderer, &path, false)?;
    for invalid in [
        extended.replacen('{', r#"{"version":5,"#, 1),
        format!("{extended} {{}}"),
    ] {
        fs::write(&path, invalid)?;
        assert!(import_file(&mut store, &state, &mut renderer, &path, false).is_err());
    }
    Ok(())
}

#[test]
fn portable_backups_leave_window_decorations_on_each_desktop() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let exports = tempfile::tempdir()?;
    let mut store = Store::open(directory.path())?;
    let mut renderer = Renderer::new()?;
    let mut state = AppState::default();
    state.settings.linux_system_title_bar = true;
    let path = exports.path().join("all.json");
    store.export(&state, ExportKind::All, &path, &mut renderer)?;
    let document: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    assert!(
        document["state"]["settings"]
            .get("linux_system_title_bar")
            .is_none()
    );
    for enabled in [false, true] {
        state.settings.linux_system_title_bar = enabled;
        let restored = import_file(&mut store, &state, &mut renderer, &path, true)?;
        assert_eq!(restored.settings.linux_system_title_bar, enabled);
    }
    Ok(())
}
