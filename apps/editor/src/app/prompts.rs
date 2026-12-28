use super::*;

impl App {
    pub(super) fn preview_game_code(&mut self, code: &str) -> Result<()> {
        let preset = crate::features::game_codes::preset(code)?;
        let ui = self.window()?;
        ui.global::<Store>()
            .set_code_preview(slint::Image::default());
        self.show_modal(7, &preset.name, "", "Import", "", &preset.name);
        self.modal = Modal::ImportCode(Box::new(preset));
        self.render();
        Ok(())
    }

    pub(super) fn confirm_modal(&mut self, value: &str, alternate: bool) -> Result<()> {
        let mut import_name = None;
        if matches!(self.modal, Modal::ImportCode(_) | Modal::ImportFile(_)) {
            let ui = self.window()?;
            let store = ui.global::<Store>();
            if !store.get_can_save_code() {
                return Ok(());
            }
            if value != store.get_modal_title().as_str() {
                let name = value.trim();
                if let Err(error) = validation::validate_preset_name(name) {
                    store.set_modal_message(format!("Name {}", error.message).into());
                    return Ok(());
                }
                import_name = Some(name.to_owned());
            }
        }
        let modal = std::mem::replace(&mut self.modal, Modal::None);
        self.hide_modal();
        match modal {
            Modal::ImportFile(token) => {
                self.send("import", Command::CommitStaging { token, import_name })?
            }
            Modal::ImportCode(mut preset) => {
                if let Some(name) = import_name {
                    preset.name = name;
                }
                self.send("import-code", Command::AddPreset { preset: *preset })?;
            }
            Modal::RenamePreset(id) => {
                self.action("commit-preset-name", &format!("{id}:{value}"))?;
            }
            Modal::RenameLayer(id) => {
                self.document.select(id, false);
                self.property_edit("/name", value, 2)?;
            }
            Modal::NewProfile => {
                let selected = self
                    .state
                    .selected_preset()
                    .context("Select a crosshair")?
                    .id;
                let mut profile = Profile::new(value.trim(), selected);
                profile.install_default_actions(self.state.settings.global_toggle.as_ref());
                self.profile_edit(profile)?;
            }
            Modal::RenameProfile(id) => {
                let mut profile = self
                    .state
                    .profiles
                    .iter()
                    .find(|profile| profile.id == id)
                    .context("This profile was deleted")?
                    .clone();
                profile.name = value.trim().into();
                self.profile_edit(profile)?;
            }
            Modal::SavePosition => {
                let mut profile = self.active_profile()?;
                profile.positions.push(SavedPosition {
                    id: Id::new_v4(),
                    name: value.trim().into(),
                    offset: profile.offset,
                    scale: profile.scale,
                });
                self.profile_edit(profile)?;
            }
            Modal::DeletePreset(preset, replacement) => self.send(
                "delete",
                Command::DeletePreset {
                    preset,
                    replacement,
                },
            )?,
            Modal::DeleteProfile(profile, replacement) => self.send(
                "delete",
                Command::DeleteProfile {
                    profile,
                    replacement,
                },
            )?,
            Modal::ReplaceData(path) => {
                self.client
                    .stage_file(path, StagingPurpose::Import { replace: true }, "import")?;
            }
            Modal::Reset => self.send("reset", Command::ResetSettings)?,
            Modal::Recovery => self.send(
                "recover",
                if alternate {
                    Command::ResetSettings
                } else {
                    Command::RecoverBackup
                },
            )?,
            Modal::Close => {
                if alternate {
                    self.cancel_document_gesture();
                    self.document.dirty = false;
                    self.document.conflict = false;
                    self.document.save_paused = false;
                    self.preview_pending = false;
                    self.drag = None;
                    self.pivot_base = None;
                    self.deferred_ui.clear();
                    self.pending_command = None;
                    self.cancel_group = true;
                    self.finish_group = true;
                    self.closing = true;
                    if !self.window()?.global::<Store>().get_connected() {
                        self.close_now()?;
                    } else if self.group_open {
                        self.finish_edit()?;
                    }
                } else if !self.window()?.global::<Store>().get_connected() {
                    self.client.reconnect()?;
                    self.modal = Modal::Close;
                    self.show_modal(1, "Keep unsent changes?", "Reconnecting to the engine. Retry saving when connected, or keep this editor open.", "Retry", "Discard", "");
                } else {
                    self.closing = true;
                    if self.document.conflict {
                        self.action("retry-edit", "")?;
                    } else {
                        self.save_document()?;
                    }
                }
            }
            Modal::OpenDocument(id) => {
                if alternate {
                    self.document.dirty = false;
                    self.document.conflict = false;
                    self.document.gesture = None;
                    self.drag = None;
                    self.pivot_base = None;
                    self.open_document(id)?;
                } else {
                    self.open_after_save = Some(id);
                    self.save_document()?;
                }
            }
            Modal::Install => {
                if alternate {
                    self.document.draft = self.document.saved.clone();
                    self.document.dirty = false;
                    self.document.gesture = None;
                    self.drag = None;
                    self.pivot_base = None;
                    self.send("clear-preview", Command::ClearPreview)?;
                    self.send("install-flush", Command::Flush)?;
                } else {
                    self.save_document()?;
                }
            }
            Modal::Conflict(target, chord, conflict) => {
                self.apply_capture(target, chord.trigger.source(), Some(chord), Some(conflict))?
            }
            Modal::DraftConflict => {
                if alternate {
                    self.closing = false;
                    if self.shutdown_requested.take().is_some() {
                        self.send("cancel-quit", Command::CancelQuit)?;
                    }
                    self.export_draft(DraftFormat::Preset)?;
                } else {
                    if self.group_open {
                        self.cancel_group = true;
                        self.group_ending = true;
                        self.send("recover-cancel", Command::CancelEdit)?;
                    } else {
                        self.reapply_draft()?;
                    }
                }
            }
            Modal::None | Modal::Menu(_) => {}
        }
        Ok(())
    }
    pub(super) fn reapply_draft(&self) -> Result<()> {
        self.preview.recover(
            self.connection_epoch,
            self.document
                .draft
                .clone()
                .context("The draft is unavailable")?,
            preview::RecoveryAction::Reapply,
        )
    }
    pub(super) fn export_draft(&self, format: DraftFormat) -> Result<()> {
        let document = self
            .document
            .draft
            .clone()
            .context("Open a crosshair first")?;
        if let Some(path) = dialogs::choose(
            self.native_window()?,
            true,
            match format {
                DraftFormat::Png => dialogs::FileKind::Png,
                DraftFormat::Svg => dialogs::FileKind::Svg,
                DraftFormat::Preset => dialogs::FileKind::Document,
            },
            match format {
                DraftFormat::Png => "crosshair.png",
                DraftFormat::Svg => "crosshair.svg",
                DraftFormat::Preset => "crosshair-rs.json",
            },
        )? {
            self.preview.recover(
                self.connection_epoch,
                document,
                preview::RecoveryAction::Export {
                    destination: path,
                    format,
                },
            )?;
        }
        Ok(())
    }
}
