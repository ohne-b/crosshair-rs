use super::*;
use anyhow::Context;

#[derive(Clone, Copy)]
pub(super) enum SaveNext {
    None,
    Quit { tray: bool },
    Uninstall,
    Install,
}

// A queued Windows timer can outlive its request or arrive during a later close.
pub(super) fn close_timeout(
    request: &mut Option<(SaveNext, Instant)>,
    now: Instant,
) -> Option<Duration> {
    let (_, deadline) = (*request)?;
    let remaining = deadline.saturating_duration_since(now);
    if remaining.is_zero() {
        *request = None;
    }
    Some(remaining)
}

#[test]
fn stale_close_timer_does_not_cancel_a_new_request() {
    let now = Instant::now();
    let deadline = now + CLOSE_TIMEOUT;
    let mut request = Some((SaveNext::Install, deadline));
    assert_eq!(close_timeout(&mut request, now), Some(CLOSE_TIMEOUT));
    assert_eq!(close_timeout(&mut request, deadline), Some(Duration::ZERO));
    assert_eq!(close_timeout(&mut request, deadline), None);
}

#[derive(Clone)]
pub(super) enum After {
    ReadStartup,
    Reply,
    Add,
    Replace { expected_revision: u64 },
    Preview { expected_revision: u64 },
    State,
    Staged,
    Save(SaveNext),
    Restore,
    Commit { reconcile_startup: bool },
    Ignore,
    Shutdown,
}

#[derive(Clone)]
pub(super) struct Pending {
    pub owner: Option<Id>,
    pub request: u64,
    pub base_revision: u64,
    pub after: After,
    pub document: Option<Id>,
    pub structure: bool,
    pub preview_generation: u64,
}

impl Pending {
    pub fn internal(after: After, revision: u64) -> Self {
        Self {
            owner: None,
            request: 0,
            base_revision: revision,
            after,
            document: None,
            structure: false,
            preview_generation: 0,
        }
    }
    pub fn changes_configuration(&self) -> bool {
        matches!(
            self.after,
            After::Add
                | After::Replace { .. }
                | After::State
                | After::Staged
                | After::Restore
                | After::Commit { .. }
        )
    }
}

impl Runtime {
    pub(super) fn queue(&mut self, job: Job, pending: Pending) -> Result<()> {
        let ticket = self.next_ticket;
        self.next_ticket = ticket
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("Request counter exhausted"))?;
        self.work.try_submit(ticket, job)?;
        self.pending.insert(ticket, pending);
        Ok(())
    }

    pub(super) fn queue_preset_validation(
        &mut self,
        preset: Preset,
        pending: Pending,
    ) -> Result<()> {
        self.queue(
            Job::ValidatePreset {
                state: Box::new(self.app.state.clone()),
                preset: Box::new(preset),
            },
            pending,
        )
    }

    pub(super) fn request(&mut self, owner: Id, request: Request) {
        if !self.app.clients.contains_key(&owner) {
            return;
        }
        if request.protocol != PROTOCOL_VERSION || request.version != PRODUCT_VERSION {
            self.respond(
                owner,
                request.id,
                Err(ServiceError {
                    code: ErrorCode::VersionMismatch,
                    message: "The editor and engine versions differ. Restart the application"
                        .into(),
                }),
            );
            return;
        }
        let revision = self.app.state.revision;
        if matches!(
            request.command,
            Command::PreviewPreset { .. } | Command::ClearPreview | Command::CommitStaging { .. }
        ) {
            self.preview_generation = self.preview_generation.wrapping_add(1);
        }
        let document = match &request.command {
            Command::ReplacePreset { preset, .. } => Some(preset.id),
            _ => None,
        };
        let structure = !matches!(
            request.command,
            Command::SelectPreset { .. }
                | Command::SelectBrowse { .. }
                | Command::ToggleVisibility
                | Command::SetVisibility { .. }
                | Command::ReplacePreset { .. }
        );
        let pending = Pending {
            owner: Some(owner),
            request: request.id,
            base_revision: revision,
            after: After::Reply,
            document,
            structure,
            preview_generation: self.preview_generation,
        };
        let starts_update = matches!(
            request.command,
            Command::Subscribe | Command::CheckUpdate | Command::DownloadUpdate
        );
        match self.dispatch(owner, request.command, pending) {
            Ok(Some(reply)) => self.respond(owner, request.id, Ok(reply)),
            Ok(None) => {}
            Err(error) => self.respond(owner, request.id, Err(service_error(error))),
        }
        if starts_update {
            self.app.publish_update(self.updates.status());
        }
        if revision != self.app.state.revision {
            self.app.dirty();
            self.app.changed(document, structure);
        }
        self.refresh();
    }

    fn dispatch(
        &mut self,
        owner: Id,
        command: Command,
        mut pending: Pending,
    ) -> Result<Option<Reply>> {
        ensure!(
            !self.frozen || read_only(&command),
            "The application is finishing a data or update operation"
        );
        ensure!(
            (self.change.is_none() && !self.pending.values().any(Pending::changes_configuration))
                || read_only(&command)
                || matches!(
                    command,
                    Command::SelectPreset { .. }
                        | Command::SelectBrowse { .. }
                        | Command::SelectProfile { .. }
                        | Command::ToggleVisibility
                        | Command::SetVisibility { .. }
                        | Command::BeginCapture { .. }
                        | Command::CancelCapture { .. }
                ),
            "A document operation is still running"
        );
        if self.app.status.recovery_required {
            ensure!(
                matches!(
                    command,
                    Command::Subscribe
                        | Command::Snapshot
                        | Command::ReadStartup
                        | Command::ReadSnapshot { .. }
                        | Command::RecoverBackup
                        | Command::ResetSettings
                        | Command::Export {
                            kind: ExportKind::Recovery,
                            ..
                        }
                        | Command::OpenDataDirectory
                        | Command::OpenEditor
                        | Command::Quit {
                            discard_unsaved: true
                        }
                ),
                "Restore the settings backup or explicitly reset before making changes"
            );
        }
        match command {
            #[cfg(target_os = "linux")]
            Command::CaptureInput { token, key, down } => {
                ensure!(
                    matches!(self.input, Some(input::Registration::Wayland(_)))
                        && self.app.capture_owner == Some((owner, token))
                        && self.app.input.capture_source() == Some(InputSource::KeyboardMouse)
                        && key.source() == InputSource::KeyboardMouse,
                    "Shortcut capture is no longer active"
                );
                self.input_event(InputEvent {
                    device: crate::app::EDITOR_INPUT,
                    key,
                    down,
                });
            }
            #[cfg(target_os = "linux")]
            Command::SetGameInput { enabled } => {
                ensure!(
                    self.app.clients.get(&owner).is_some_and(|c| c.subscribed),
                    "Open Settings to change game controls"
                );
                self.input
                    .as_mut()
                    .context("Input disabled")?
                    .enable(enabled)?;
                self.release_game_controls();
                self.app.status.game_input = false;
                self.app.status.game_input_error = None;
                self.app.changed(None, false);
            }
            Command::ClearPreview => {
                if self
                    .preview
                    .as_ref()
                    .is_some_and(|preview| preview.owner == owner)
                {
                    self.preview = None;
                }
                return Ok(Some(Reply::Ack {
                    document_revision: None,
                }));
            }
            Command::PreviewPreset {
                preset,
                expected_revision,
            } => {
                ensure!(
                    self.app
                        .clients
                        .get(&owner)
                        .is_some_and(|client| client.subscribed),
                    "Subscribe before previewing a design"
                );
                if self
                    .app
                    .state
                    .preset(preset.id)
                    .ok_or(HistoryError::Missing)?
                    .revision
                    != expected_revision
                {
                    return Err(HistoryError::Conflict.into());
                }
                pending.after = After::Preview { expected_revision };
                pending.structure = false;
                self.queue_preset_validation(preset, pending)?;
                return Ok(None);
            }
            Command::Subscribe => {
                if self
                    .app
                    .clients
                    .values()
                    .any(|c| c.subscribed && c.client.id != owner)
                {
                    self.app.broadcast(ServerMessage::FocusEditor);
                    return Err(HistoryError::Editing.into());
                }
                let reply = self.app.command(owner, Command::Subscribe)?;
                self.editor_launch = None;
                if self.change.is_none()
                    && self.app.state.settings.check_updates
                    && self.options.test_data.is_none()
                    && self.updates.status().phase == UpdatePhase::Idle
                {
                    let _ = self
                        .updates
                        .check(self.app.state.settings.allow_prereleases);
                }
                return Ok(Some(reply));
            }
            Command::AddPreset { preset } => {
                pending.after = After::Add;
                self.queue_preset_validation(preset, pending)?;
                return Ok(None);
            }
            Command::ReplacePreset {
                preset,
                expected_revision,
            } => {
                let stored = self
                    .app
                    .state
                    .preset(preset.id)
                    .ok_or(HistoryError::Missing)?;
                if stored.revision != expected_revision {
                    return Err(HistoryError::Conflict.into());
                }
                ensure!(
                    self.app.edit_owner.is_none() || self.app.edit_owner == Some(owner),
                    "Another connection owns this edit"
                );
                pending.after = After::Replace { expected_revision };
                self.queue_preset_validation(preset, pending)?;
                return Ok(None);
            }
            Command::UpsertProfile {
                profile,
                expected_revision,
            } => {
                self.app.expect_revision(expected_revision)?;
                ensure!(
                    self.app.history.editing().is_none(),
                    "Finish the current edit before changing profiles"
                );
                let candidate = self.app.profile_candidate(*profile)?;
                pending.after = After::State;
                self.queue(
                    Job::ValidateState {
                        state: Box::new(candidate),
                    },
                    pending,
                )?;
                return Ok(None);
            }
            Command::BeginStaging { purpose } => {
                self.queue(Job::BeginStage { owner, purpose }, pending)?;
                return Ok(None);
            }
            Command::PreviewImport { token, preset_only } => {
                self.queue(
                    Job::PreviewImport {
                        owner,
                        token,
                        preset_only,
                    },
                    pending,
                )?;
                return Ok(None);
            }
            Command::CommitStaging { token, import_name } => {
                pending.after = After::Staged;
                self.queue(
                    Job::CommitStage {
                        owner,
                        import_name,
                        token,
                        state: Box::new(self.app.state.clone()),
                    },
                    pending,
                )?;
                return Ok(None);
            }
            Command::DiscardStaging { token } => {
                self.queue(Job::DiscardStage { owner, token }, pending)?;
                return Ok(None);
            }
            Command::ReadAsset { asset, offset } => {
                let metadata = self
                    .app
                    .state
                    .assets
                    .get(&asset)
                    .context("Image asset is not in this document")?;
                self.queue(
                    Job::ReadAssetChunk {
                        asset,
                        metadata: metadata.clone(),
                        offset,
                    },
                    pending,
                )?;
                return Ok(None);
            }
            Command::Export { kind, destination } => {
                self.queue(
                    Job::Export {
                        state: Box::new(self.app.state.clone()),
                        kind,
                        destination: destination.into(),
                    },
                    pending,
                )?;
                return Ok(None);
            }
            Command::Flush => {
                self.save(Some(pending), SaveNext::None)?;
                return Ok(None);
            }
            Command::RecoverBackup => {
                pending.after = After::Restore;
                self.queue(Job::Recover, pending)?;
                self.frozen = true;
                self.app.reset_input();
                return Ok(None);
            }
            Command::ResetSettings => {
                pending.after = After::Restore;
                self.queue(
                    Job::Reset {
                        state: Box::new(self.app.state.clone()),
                    },
                    pending,
                )?;
                self.frozen = true;
                self.app.reset_input();
                return Ok(None);
            }
            Command::Quit { discard_unsaved } => {
                if discard_unsaved {
                    self.begin_shutdown();
                } else {
                    self.request_close(SaveNext::Quit { tray: false })?;
                }
            }
            Command::Uninstall => {
                ensure!(
                    self.app
                        .clients
                        .get(&owner)
                        .is_some_and(|client| client.subscribed),
                    "Open Settings to uninstall crosshair-rs"
                );
                ensure!(
                    !matches!(
                        self.updates.status().phase,
                        UpdatePhase::Downloading | UpdatePhase::Installing
                    ),
                    "Finish or cancel the update before uninstalling"
                );
                self.request_close(SaveNext::Uninstall)?;
            }
            Command::InstallUpdate => {
                self.request_close(SaveNext::Install)?;
            }
            Command::ConfirmQuit => {
                ensure!(
                    self.app.clients.get(&owner).is_some_and(|c| c.subscribed),
                    "Only the active editor can finish closing"
                );
                let next = self
                    .take_close_request()
                    .ok_or_else(|| anyhow::anyhow!("The close request has expired"))?;
                if let Err(error) = self.save(Some(pending), next) {
                    self.app.broadcast(ServerMessage::CloseCancelled);
                    return Err(error);
                }
                return Ok(None);
            }
            Command::CancelQuit => {
                ensure!(
                    self.app.clients.get(&owner).is_some_and(|c| c.subscribed),
                    "Only the active editor can cancel closing"
                );
                ensure!(
                    self.take_close_request().is_some(),
                    "There is no pending close request"
                );
                self.app.broadcast(ServerMessage::CloseCancelled);
            }
            Command::CheckUpdate => {
                ensure!(
                    self.change.is_none(),
                    "Wait for the current settings operation to finish"
                );
                self.updates
                    .check(self.app.state.settings.allow_prereleases)?;
            }
            Command::DownloadUpdate => self.updates.download()?,
            Command::CancelUpdate => self.updates.cancel(),
            Command::OpenEditor => self.open_editor()?,
            Command::OpenDataDirectory => {
                return Ok(Some(open_directory(&self.dispatcher, &self.root)?));
            }
            #[cfg(target_os = "linux")]
            Command::OpenGameBar => anyhow::bail!("Game Bar requires Windows"),
            #[cfg(windows)]
            Command::OpenGameBar => {
                let channel = self
                    .game_bar
                    .channel
                    .context("Open the installed desktop app to use Game Bar")?;
                self.ensure_widget()?;
                let family = channel.widget_family();
                let target =
                    format!("ms-gamebar://launch/activate/{family}_Widget_CrosshairOverlay");
                return Ok(Some(lifecycle::open(&target, self.dispatcher.0)?));
            }
            Command::ReadStartup => {
                pending.after = After::ReadStartup;
                pending.structure = false;
                self.queue(Job::ReadStartup, pending)?;
                return Ok(None);
            }
            Command::SetStartup { enabled } => {
                let mut candidate = self.app.state.clone();
                candidate.settings.launch_at_login = enabled;
                self.begin_change(candidate, pending, output::ChangeKind::Startup)?;
                return Ok(None);
            }
            Command::SetSettings {
                settings,
                expected_revision,
            } => {
                self.app.expect_revision(expected_revision)?;
                ensure!(
                    settings.global_toggle == self.app.state.settings.global_toggle
                        && settings.controller_toggle == self.app.state.settings.controller_toggle,
                    "Change visibility shortcuts through Keybinds"
                );
                let mut candidate = self.app.state.clone();
                let kind = output::apply_settings(&mut candidate, settings);
                self.begin_change(candidate, pending, kind)?;
                return Ok(None);
            }
            command @ (Command::DeleteProfile { .. } | Command::Undo | Command::Redo) => {
                let reply = self.app.command(owner, command)?;
                // Undo and profile deletion can add or remove the last assignment.
                foreground::restore(&mut self.app, &mut self.foreground);
                return Ok(Some(reply));
            }
            command => return Ok(Some(self.app.command(owner, command)?)),
        }
        Ok(Some(Reply::Ack {
            document_revision: None,
        }))
    }

    pub(super) fn save(&mut self, context: Option<Pending>, next: SaveNext) -> Result<()> {
        ensure!(
            !self.app.status.recovery_required,
            "Settings need recovery before saving"
        );
        ensure!(
            self.change.is_none(),
            "Wait for the current settings operation to finish"
        );
        if context.is_none()
            && matches!(next, SaveNext::None)
            && self
                .pending
                .values()
                .any(|p| matches!(p.after, After::Save(_)))
        {
            return Ok(());
        }
        ensure!(
            matches!(next, SaveNext::None)
                || (!self.frozen && !self.pending.values().any(Pending::changes_configuration)),
            "Wait for the current document operation to finish"
        );
        let mut pending = context
            .unwrap_or_else(|| Pending::internal(After::Save(next), self.app.state.revision));
        pending.after = After::Save(next);
        self.queue(
            Job::Save {
                state: Box::new(self.app.state.clone()),
                history_assets: self.app.history.retained_asset_ids(),
            },
            pending,
        )?;
        self.app.save_at = None;
        if !matches!(next, SaveNext::None) {
            // A session shutdown can supersede an unanswered editor prompt.
            self.take_close_request();
            self.frozen = true;
            self.app.reset_input();
        }
        Ok(())
    }

    pub(super) fn request_close(&mut self, next: SaveNext) -> Result<()> {
        ensure!(
            self.close_request.is_none() && !self.frozen,
            "A close operation is already running"
        );
        if self.app.clients.values().any(|c| c.subscribed) {
            self.close_request = Some((next, Instant::now() + CLOSE_TIMEOUT));
            self.app.broadcast(ServerMessage::PrepareClose {
                updating: matches!(next, SaveNext::Install),
            });
            self.dispatcher
                .set(CLOSE_TIMER, CLOSE_TIMEOUT.as_millis() as u32);
            Ok(())
        } else {
            self.save(None, next)
        }
    }

    pub(super) fn take_close_request(&mut self) -> Option<SaveNext> {
        let (next, _) = self.close_request.take()?;
        self.dispatcher.cancel(CLOSE_TIMER);
        Some(next)
    }

    pub(super) fn begin_shutdown(&mut self) {
        self.take_close_request();
        self.frozen = true;
        self.shutdown_pending = true;
        self.app.reset_input();
        self.try_shutdown();
    }

    pub(super) fn try_shutdown(&mut self) {
        if self.shutdown_pending
            && self
                .queue(
                    Job::Shutdown,
                    Pending::internal(After::Shutdown, self.app.state.revision),
                )
                .is_ok()
        {
            self.shutdown_pending = false;
        }
    }

    pub(super) fn respond(
        &self,
        owner: Id,
        id: u64,
        result: std::result::Result<Reply, ServiceError>,
    ) {
        if let Some(connection) = self.app.clients.get(&owner) {
            connection.client.send(ServerMessage::Response(Response {
                id,
                revision: self.app.state.revision,
                result,
            }));
        }
    }
}

fn read_only(command: &Command) -> bool {
    matches!(
        command,
        Command::Subscribe
            | Command::Snapshot
            | Command::ReadStartup
            | Command::ReadSnapshot { .. }
            | Command::GetPreset { .. }
            | Command::ReadAsset { .. }
            | Command::OpenEditor
            | Command::OpenDataDirectory
            | Command::OpenGameBar
            | Command::Export { .. }
            | Command::CheckUpdate
            | Command::CancelUpdate
    )
}

pub(super) fn service_error(error: anyhow::Error) -> ServiceError {
    let code = match error.downcast_ref::<HistoryError>() {
        Some(HistoryError::Conflict) => ErrorCode::Conflict,
        Some(HistoryError::Editing) => ErrorCode::Busy,
        _ => {
            if error.to_string().contains("changed;") {
                ErrorCode::Conflict
            } else if error.to_string().contains("running") || error.to_string().contains("busy") {
                ErrorCode::Busy
            } else {
                ErrorCode::Invalid
            }
        }
    };
    ServiceError {
        code,
        message: format!("{error:#}"),
    }
}
