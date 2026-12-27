use super::*;

impl App {
    pub(super) fn requeue_deferred_ui(&mut self) {
        EVENTS.with_borrow_mut(|events| events.extend(self.deferred_ui.drain(..).map(Event::Ui)));
    }

    fn cancel_close(&mut self) {
        self.closing = false;
        if self.shutdown_requested.take().is_some() {
            let _ = self.send("cancel-quit", Command::CancelQuit);
        }
    }

    fn apply_pending_document_changes(&mut self) -> Result<()> {
        if let Some(id) = self.open_after_refresh.take() {
            self.open_document(id)?;
        }
        if self.document.draft.is_none()
            && let Some(preset) = self.state.selected_preset()
        {
            self.document.open(preset.clone())?;
        }
        if let Some((id, width, height)) = self.image_ready.take() {
            self.add_imported_image(id, width, height)?;
        }
        Ok(())
    }

    fn thumbnail_is_current(&self, id: Id, revision: u64) -> bool {
        // Browse can switch sections while the worker is rendering.
        self.state
            .presets
            .iter()
            .chain(&self.palette)
            .chain(&self.browse)
            .find(|preset| preset.id == id)
            .is_some_and(|preset| preset.revision == revision)
    }

    pub(super) fn event(&mut self, event: Event) -> Result<()> {
        if let Event::Engine(epoch, _) = &event {
            if !self.client.accepts(*epoch) {
                return Ok(());
            }
            if self.connection_epoch != *epoch {
                self.connection_epoch = *epoch;
                self.new_connection = true;
                self.status = EngineStatus::default();
            }
        }
        match event {
            Event::Showcase(result) => {
                let bytes = result?;
                anyhow::ensure!(
                    matches!(self.modal, Modal::None) && !self.closing,
                    "Close the current dialog and try again."
                );
                self.client.showcase(bytes)?;
            }
            Event::Background(document, name, result) => {
                let ui = self.window()?;
                let store = ui.global::<Store>();
                store.set_scene_loading(false);
                if store.get_page() == 1
                    && self
                        .document
                        .draft
                        .as_ref()
                        .is_some_and(|p| p.id == document)
                {
                    store.set_scene_image(preview::image(&result?));
                    store.set_scene_name(name.into());
                }
            }
            #[cfg(windows)]
            Event::Maximized(value) => self.window()?.global::<Store>().set_window_maximized(value),
            #[cfg(windows)]
            Event::CaptionHover(value) => {
                let ui = self.window()?;
                let store = ui.global::<Store>();
                if store.get_caption_hover() != value {
                    store.set_caption_hover(value);
                }
            }
            Event::ViewportChanged => self.refresh_canvas_view()?,
            Event::Ui(event)
                if (self.group_ending
                    || (self.group_open && self.finish_group)
                    || (self.finish_group && self.preview_pending))
                    && !matches!(&event, UiEvent::Action(action, _) if action.starts_with("window-") || matches!(action.as_str(), "navigate" | "dismiss-error" | "modal-cancel" | "capture-cancel" | "reconnect")) =>
            {
                defer_ui(&mut self.deferred_ui, event)?;
            }
            Event::Ui(event) => match event {
                UiEvent::Action(action, value) => self.action(&action, &value)?,
                UiEvent::Property(selection, key, value, phase) => {
                    if selection == self.selection_token() {
                        self.property_edit(&key, &value, phase)?;
                    }
                }
                UiEvent::Select(id, extend) => {
                    if self.group_open && self.window()?.global::<Store>().get_connected() {
                        defer_ui(&mut self.deferred_ui, UiEvent::Select(id, extend))?;
                        self.finish_group = true;
                        self.send_document()?;
                        self.finish_edit()?;
                    } else {
                        self.stop_playback();
                        self.document.select(id.parse()?, extend);
                        self.refresh_document();
                        self.show_animated_target()?;
                    }
                }
                UiEvent::Canvas(kind, point, button, shift) => {
                    self.canvas_event(kind, point, button, shift)?
                }
                UiEvent::Shortcut(text, control, shift, alt) => {
                    self.shortcut(&text, control, shift, alt)?;
                }
                UiEvent::CaptureRegion(region) => self.capture_region = Some(region),
            },
            Event::Appearance(appearance) => {
                let ui = self.window()?;
                let theme = ui.global::<crate::Theme>();
                theme.set_text_scale(appearance.text_scale);
                theme.set_animations(appearance.animations);
                if let Some([background, foreground, accent, accent_text]) = appearance.colors {
                    let color = |rgb: u32| {
                        let [r, g, b, _] = rgb.to_le_bytes();
                        slint::Color::from_rgb_u8(r, g, b)
                    };
                    theme.set_system_background(color(background));
                    theme.set_system_text(color(foreground));
                    theme.set_system_accent(color(accent));
                    theme.set_system_on_accent(color(accent_text));
                }
                theme.set_high_contrast(appearance.colors.is_some());
                #[cfg(windows)]
                frame::apply_colors(&ui);
            }
            Event::WorkArea([width, height]) => {
                let ui = self.window()?;
                let store = ui.global::<Store>();
                store.set_work_width(width);
                store.set_work_height(height);
            }
            Event::Engine(_, client::Event::Reused) => self.close_now()?,
            Event::Engine(_, client::Event::Activity(activity)) => self
                .window()?
                .global::<Store>()
                .set_activity(activity.unwrap_or_default().into()),
            Event::Engine(_, client::Event::Connected) => {
                self.document.reconnected();
                let ui = self.window()?;
                ui.global::<Store>().set_connected(true);
                self.new_connection = true;
                self.recovery_shown = false;
                ui.global::<Store>().set_error(if self.document.dirty {
                    "Reconnected. This editor has unsent changes; retry saving or export the draft."
                        .into()
                } else {
                    SharedString::default()
                });
            }
            Event::Engine(_, client::Event::State(state)) => {
                if state.revision < self.state.revision && !self.new_connection {
                    return Ok(());
                }
                let ui = self.window()?;
                let store = ui.global::<Store>();
                if state.active_profile != self.state.active_profile {
                    self.pending_aim = None;
                    store.set_request_shortcut(false);
                    store.set_pending_shortcut("".into());
                    self.cancel_capture()?;
                }
                let pending = store.get_pending_shortcut();
                let failed_shortcut = self.failed_shortcut.take();
                if (self.new_connection
                    || failed_shortcut.is_some_and(|id| pending == id.to_string()))
                    && !pending.is_empty()
                    && pending != "new-shortcut"
                    && !state
                        .profiles
                        .iter()
                        .flat_map(|profile| &profile.bindings)
                        .any(|binding| pending == binding.id.to_string())
                {
                    store.set_pending_shortcut("new-shortcut".into());
                }
                self.new_connection = false;
                if let Some(id) = self.document.draft.as_ref().map(|preset| preset.id) {
                    if let Some(preset) = state.preset(id) {
                        if self.document.dirty
                            && self.inflight.is_none()
                            && self
                                .document
                                .draft
                                .as_ref()
                                .is_some_and(|draft| draft.revision != preset.revision)
                        {
                            self.document.conflict = true;
                            self.error("The crosshair changed while this draft was unsent. Review the draft before retrying.".into());
                        }
                        self.document.receive(preset);
                    } else if !self.document.dirty {
                        self.document.draft = None;
                    }
                }
                let theme_changed = self.state.settings.theme != state.settings.theme;
                self.state = state;
                if theme_changed
                    && let Some(choice) = self.pending_theme.take()
                    && let Err(error) = self.select_theme(choice)
                {
                    self.cancel_close();
                    self.error(error.to_string());
                }
                if self
                    .output_ack_revision
                    .is_some_and(|revision| self.state.revision >= revision)
                {
                    self.output_ack_revision = None;
                    store.set_switching_output(false);
                }
                if let Err(error) = self.apply_pending_document_changes() {
                    // The snapshot already changed the order used by incoming thumbnails.
                    self.refresh_preset_models();
                    self.request_missing_thumbnails();
                    return Err(error);
                }
                self.refresh();
                self.render();
            }
            Event::Engine(_, client::Event::Message(message)) => match message {
                ServerMessage::Changed {
                    revision, status, ..
                } => {
                    let selection_changed = self.status.selected_preset != status.selected_preset;
                    if !accept_status(&mut self.status, status) {
                        return Ok(());
                    }
                    self.refresh_status();
                    if selection_changed {
                        self.request_missing_browse_previews();
                        self.refresh_library();
                    }
                    if revision > self.state.revision && self.inflight.is_none() {
                        self.client.refresh();
                    }
                    if self.status.recovery_required && !self.recovery_shown {
                        self.recovery_shown = true;
                        self.modal = Modal::Recovery;
                        self.show_modal(
                            1,
                            "Settings need recovery",
                            "The app could not read your saved data. Restore the last valid backup, or reset your crosshairs, profiles, shortcuts and settings to their defaults. Reset saves a recovery copy first.",
                            "Restore backup",
                            "Reset all app data",
                            "",
                        );
                    }
                }
                ServerMessage::Captured {
                    token,
                    chord,
                    cancelled,
                } => {
                    if self.capture_token != Some(token) {
                        return Ok(());
                    }
                    if cancelled {
                        self.clear_capture()?;
                    } else {
                        self.complete_capture(chord)?;
                    }
                }
                ServerMessage::Update { status } => {
                    if status.revision >= self.status.update.revision {
                        self.status.update = status;
                        self.refresh_status();
                    }
                }
                ServerMessage::FocusEditor => {
                    frame::focus(self.native_window()?);
                }
                ServerMessage::PrepareClose { updating } => {
                    self.shutdown_requested = Some(updating);
                    self.request_close()?;
                }
                ServerMessage::CloseCancelled => {
                    self.shutdown_requested = None;
                    self.closing = false;
                    self.close_flush_pending = false;
                    self.install_requested = false;
                    self.window()?.global::<Store>().set_read_only(false);
                    self.hide_modal();
                    self.client.refresh();
                }
                ServerMessage::Closing => {
                    if self.document.dirty || self.inflight.is_some() {
                        self.request_close()?;
                    } else {
                        self.close_now()?;
                    }
                }
                ServerMessage::Response(_) => {}
            },
            Event::Engine(
                _,
                client::Event::Completed {
                    tag,
                    revision,
                    reply,
                },
            ) => {
                if tag == "output-mode" {
                    // The acknowledgment can arrive before the snapshot that updates the selector.
                    self.output_ack_revision = (self.state.revision < revision).then_some(revision);
                    self.window()?
                        .global::<Store>()
                        .set_switching_output(self.output_ack_revision.is_some());
                }
                if tag == "read-startup" {
                    let ui = self.window()?;
                    let store = ui.global::<Store>();
                    if let Reply::Status { status } = reply {
                        accept_status(&mut self.status, status);
                        self.request_missing_browse_previews();
                        store.set_startup_read(StartupRead::Ready);
                        self.refresh_status();
                    } else {
                        store.set_startup_read(StartupRead::Unavailable);
                    }
                } else if tag == "preview" {
                    self.preview_sent = self.preview_inflight.take();
                    self.preview_scale = self.preview_inflight_scale;
                    self.send_document()?;
                } else if tag == "clear-preview" || tag == "equip-browse" {
                } else if tag == "save-cancel" {
                    self.client.refresh();
                    self.requeue_deferred_ui();
                } else if tag == "save-flush" {
                    self.save_flushes.pop_front();
                    if let Some(id) = self.open_after_save.take() {
                        self.open_document(id)?;
                    }
                    self.refresh_document();
                } else if tag == "document" {
                    if let Some(sent) = self.inflight.take() {
                        let version = match reply {
                            Reply::Ack {
                                document_revision: Some(version),
                            } => version,
                            _ => {
                                self.document.dirty = true;
                                anyhow::bail!(
                                    "The engine did not acknowledge the document revision. Reconnect before retrying."
                                );
                            }
                        };
                        self.document.acknowledge(&sent, version);
                        if let Some(stored) = self.state.preset_mut(sent.id) {
                            *stored = sent;
                            stored.revision = version;
                        }
                    }
                    self.send_document()?;
                    self.finish_edit()?;
                    self.refresh_document();
                } else if tag == "begin-edit" {
                } else if tag == "recover-cancel" {
                    self.group_open = false;
                    self.group_ending = false;
                    self.cancel_group = false;
                    self.document.gesture = None;
                    self.reapply_draft()?;
                    self.requeue_deferred_ui();
                } else if tag == "end-edit" || tag == "cancel-edit" {
                    let more_edits = self.document.dirty && tag != "cancel-edit";
                    self.group_open = false;
                    self.group_ending = false;
                    self.cancel_group = false;
                    self.document.finish_gesture();
                    self.pivot_base = None;
                    self.save_requested = false;
                    if tag == "cancel-edit" {
                        self.document.dirty = false;
                    }
                    self.flush_save(tag == "end-edit")?;
                    if let Some(command) = self.pending_command.take() {
                        self.send("pending", command)?;
                    }
                    if self.install_requested && !more_edits {
                        self.send("install-flush", Command::Flush)?;
                    }
                    self.client.refresh();
                    self.requeue_deferred_ui();
                } else if tag == "close-flush" {
                    if self.shutdown_requested.is_some() {
                        self.send("confirm-quit", Command::ConfirmQuit)?;
                        self.window()?.global::<Store>().set_read_only(true);
                    } else {
                        self.close_now()?;
                    }
                } else if tag == "confirm-quit" {
                } else if tag == "install-flush" {
                    self.install_requested = false;
                    self.send("update", Command::InstallUpdate)?;
                } else if let Reply::ImportPreview {
                    token,
                    name,
                    width,
                    height,
                    pixels,
                } = reply
                {
                    if self.window()?.global::<Store>().get_modal_kind() != 0
                        || self.closing
                        || self.capture.is_some()
                    {
                        self.send("discard-import", Command::DiscardStaging { token })?;
                        anyhow::bail!("Finish the current action and try again.")
                    }
                    let raster = crosshair_renderer::Raster {
                        width,
                        height,
                        pixels,
                        origin: [0, 0],
                    };
                    self.window()?
                        .global::<Store>()
                        .set_code_preview(preview::image(&raster));
                    self.show_modal(7, &name, "", "Import", "", &name);
                    self.modal = Modal::ImportFile(token);
                } else if tag == "discard-import" {
                } else if tag == "image" {
                    if let Reply::Asset { id, width, height } = reply {
                        self.image_ready = Some((id, width, height));
                        self.client.refresh();
                    }
                } else if let Some(id) = tag.strip_prefix("save-browse:") {
                    let ui = self.window()?;
                    let store = ui.global::<Store>();
                    store.set_browse_saving(false);
                    store.set_browse_saved(id.into());
                    let weak = ui.as_weak();
                    self.browse_save_feedback_timer.start(
                        slint::TimerMode::SingleShot,
                        std::time::Duration::from_millis(1500),
                        move || {
                            if let Some(ui) = weak.upgrade() {
                                ui.global::<Store>().set_browse_saved("".into());
                            }
                        },
                    );
                    self.client.refresh();
                } else if tag == "new-preset" || tag == "duplicate-open" {
                    if let Reply::Created { id } = reply {
                        self.open_after_refresh = Some(id);
                        self.client.refresh();
                    }
                } else if let Reply::Preset { preset } = reply {
                    self.document.open(preset)?;
                    self.refresh_document();
                    self.render();
                } else {
                    self.client.refresh();
                }
            }
            Event::Engine(
                _,
                client::Event::Failed {
                    tag,
                    message,
                    conflict,
                },
            ) => {
                #[cfg(target_os = "linux")]
                if let Some(token) = tag.strip_prefix("capture-input:") {
                    // A release can be in flight when the preceding press finishes capture.
                    if token.parse::<Id>().ok() != self.capture_token {
                        return Ok(());
                    }
                    self.clear_capture()?;
                    self.error(message);
                    return Ok(());
                }
                if tag == "read-startup" {
                    self.window()?
                        .global::<Store>()
                        .set_startup_read(StartupRead::Unavailable);
                }
                if matches!(tag.as_str(), "theme" | "connection" | "refresh")
                    && self.pending_theme.take().is_some()
                {
                    self.cancel_close();
                    frame::set_theme(&self.window()?, self.state.settings.theme);
                }
                if tag == "output-mode"
                    || tag == "connection"
                    || (tag == "refresh" && self.output_ack_revision.is_some())
                {
                    self.output_ack_revision = None;
                    self.window()?.global::<Store>().set_switching_output(false);
                }
                if tag.starts_with("save-browse:") || tag == "connection" {
                    self.window()?.global::<Store>().set_browse_saving(false);
                }
                if let Some(id) = tag.strip_prefix("new-shortcut:") {
                    let ui = self.window()?;
                    let store = ui.global::<Store>();
                    if store.get_pending_shortcut() == id {
                        self.failed_shortcut = id.parse().ok();
                        self.client.refresh();
                    }
                }
                if tag == "preview" {
                    let failed = self.preview_inflight.take();
                    self.preview_sent = failed;
                    self.preview_scale = self.preview_inflight_scale;
                    self.document.conflict |= conflict;
                    self.send_document()?;
                }
                if tag == "save-flush" {
                    let failed_draft = self.save_flushes.pop_front().flatten();
                    if self
                        .document
                        .draft
                        .as_ref()
                        .is_some_and(|draft| Some(draft.id) == failed_draft)
                    {
                        self.document.dirty = true;
                        self.document.save_paused = true;
                    }
                    self.closing = false;
                    self.open_after_save = None;
                }
                if tag == "document" || tag == "begin-edit" {
                    self.inflight = None;
                    self.document.dirty = true;
                    self.document.conflict = conflict;
                    self.save_requested = false;
                    self.document.save_paused = true;
                    if self.group_open {
                        self.group_open = false;
                        self.group_ending = false;
                        self.finish_group = false;
                        self.cancel_group = false;
                        self.send("save-cancel", Command::CancelEdit)?;
                    }
                }
                if tag == "begin-edit" {
                    self.group_open = false;
                }
                if tag == "end-edit" || tag == "cancel-edit" || tag == "recover-cancel" {
                    self.group_ending = false;
                    self.finish_group = false;
                    self.cancel_group = false;
                    self.requeue_deferred_ui();
                }
                if tag
                    .strip_prefix("capture:")
                    .and_then(|value| value.parse::<Id>().ok())
                    .is_some_and(|token| self.capture_token == Some(token))
                {
                    self.capture = None;
                    self.capture_token = None;
                    self.window()?
                        .global::<Store>()
                        .set_capture_id(SharedString::default());
                }
                if tag == "image" {
                    self.image_target = None;
                }
                if tag == "close-flush" || tag == "confirm-quit" {
                    self.cancel_close();
                    self.close_flush_pending = false;
                    self.window()?.global::<Store>().set_read_only(false);
                }
                if tag == "install-flush" || tag == "document" || tag == "begin-edit" {
                    self.install_requested = false;
                }
                if self.closing
                    && matches!(
                        tag.as_str(),
                        "document" | "begin-edit" | "end-edit" | "cancel-edit" | "recover-cancel"
                    )
                {
                    self.cancel_close();
                }
                // Display setup already shows this guidance and updates it as the user pins the widget.
                if tag != "output-mode" || self.status.widget.setup_hint() != Some(message.as_str())
                {
                    self.error(message);
                }
                self.refresh_document();
            }
            Event::Engine(_, client::Event::Disconnected(message)) => {
                if matches!(self.modal, Modal::ImportFile(_)) {
                    self.modal = Modal::None;
                    self.hide_modal();
                }
                self.window()?
                    .global::<Store>()
                    .set_startup_read(StartupRead::Unavailable);
                let unsaved_theme = self.pending_theme.take().is_some();
                frame::set_theme(&self.window()?, self.state.settings.theme);
                self.output_ack_revision = None;
                self.window()?.global::<Store>().set_switching_output(false);
                self.document.dirty = self.draft_needs_saving();
                self.save_flushes.clear();
                self.stop_playback();
                self.pending_aim = None;
                self.capture_profile = None;
                self.window()?.global::<Store>().set_browse_saving(false);
                let close_clean = self.closing
                    && !unsaved_theme
                    && !self.document.dirty
                    && self.deferred_ui.is_empty();
                self.window()?.global::<Store>().set_connected(false);
                self.document.save_paused = self.document.dirty || self.inflight.is_some();
                self.inflight = None;
                self.preview_inflight = None;
                self.preview_sent = None;
                self.save_requested = false;
                self.group_open = false;
                self.group_ending = false;
                self.capture = None;
                self.capture_token = None;
                self.cancel_group = false;
                self.finish_group = false;
                self.pending_command = None;
                self.install_requested = false;
                self.shutdown_requested = None;
                self.closing = false;
                self.close_flush_pending = false;
                self.window()?.global::<Store>().set_read_only(false);
                if !self.document.dirty {
                    self.document.gesture = None;
                    self.pivot_base = None;
                    self.preview_pending = false;
                }
                self.requeue_deferred_ui();
                self.window()?
                    .global::<Store>()
                    .set_capture_id(SharedString::default());
                self.error(message);
                if close_clean {
                    self.close_now()?;
                } else {
                    self.refresh_document();
                }
            }
            Event::Preview(preview::Event::Bitmap {
                generation,
                id,
                result,
            }) => {
                if generation == self.playback_generation
                    && self
                        .document
                        .draft
                        .as_ref()
                        .is_some_and(|draft| draft.id == id)
                {
                    match result {
                        Ok(frame) => {
                            self.show_canvas_frame(frame)?;
                            self.schedule_playback();
                            self.refresh_canvas_view()?;
                        }
                        Err(message) => {
                            self.stop_playback();
                            self.error(message);
                        }
                    }
                }
            }
            Event::Preview(preview::Event::Document {
                frame,
                generation,
                id,
                thumbnail,
                bounds,
                inverses,
                anchors,
                mut snapshot,
            }) => {
                if generation != self.preview_generation
                    || self.document.draft.as_ref().map(|preset| preset.id) != Some(id)
                {
                    return Ok(());
                }
                self.bounds = bounds;
                if let (Some(frame), Some(current)) = (&mut snapshot, &self.document.draft) {
                    frame.revision = current.revision;
                }
                if self.render_queued_resize() {
                    // The worker validated this frame, not the newer draft.
                    self.show_canvas_frame(frame)?;
                    self.refresh_bounds();
                    self.last_valid = snapshot.clone();
                    return self.send_validated(snapshot);
                }
                self.inverses = inverses;
                self.anchors = anchors;
                self.preview_pending = false;
                if snapshot.is_some() {
                    self.document.draft = snapshot;
                }
                self.last_valid = self.document.draft.clone();
                self.send_document()?;
                self.finish_edit()?;
                let ui = self.window()?;
                let store = ui.global::<Store>();
                if let Some(thumbnail) = thumbnail {
                    store.set_preview_thumbnail(preview::image(&thumbnail));
                }
                self.show_canvas_frame(frame)?;
                self.refresh_bounds();
                self.refresh_status();
                if self.animate {
                    self.show_animated_target()?;
                } else {
                    self.refresh_canvas_view()?;
                }
            }
            Event::Preview(preview::Event::CodePreview { id, result }) => {
                if matches!(&self.modal, Modal::ImportCode(preset) if preset.id == id) {
                    match result {
                        Ok(raster) => self
                            .window()?
                            .global::<Store>()
                            .set_code_preview(preview::image(&raster)),
                        Err(message) => {
                            self.hide_modal();
                            self.error(message);
                        }
                    }
                }
            }
            Event::Preview(preview::Event::Thumbnail {
                id,
                revision,
                raster,
                thumbnail,
            }) => {
                if !self.thumbnail_is_current(id, revision) {
                    self.preview.discard_thumbnail(id, revision);
                    return Ok(());
                }
                let image = preview::image(&raster);
                self.thumbnails
                    .insert(id, (revision, image.clone(), preview::image(&thumbnail)));
                self.refresh_thumbnail(id, &image);
                self.refresh_status();
            }
            Event::Preview(preview::Event::Fonts(fonts)) => {
                self.fonts = fonts;
                self.refresh_document();
            }
            Event::Preview(preview::Event::DocumentFailed {
                generation,
                id,
                message,
            }) => {
                if generation != self.preview_generation
                    || self.document.draft.as_ref().map(|document| document.id) != Some(id)
                {
                    return Ok(());
                }
                if self.render_queued_resize() {
                    return Ok(());
                }
                self.preview_pending = false;
                self.drag = None;
                self.pivot_base = None;
                let restored = if let Some(valid) = self.last_valid.as_ref().filter(|preset| {
                    preset.id == id
                        && self.document.draft.as_ref().is_some_and(|draft| {
                            !crate::features::designer::same_design(draft, preset)
                        })
                }) {
                    let mut valid = valid.clone();
                    if let Some(current) = &self.document.draft {
                        valid.revision = current.revision;
                        valid.favorite = current.favorite;
                        valid.modified_order = current.modified_order;
                    }
                    self.document.draft = Some(valid);
                    self.document.update_dirty();
                    true
                } else {
                    self.cancel_document_gesture();
                    false
                };
                self.save_requested = false;
                self.finish_group = true;
                self.finish_edit()?;
                if restored {
                    self.render();
                }
                self.refresh_document();
                self.closing = false;
                self.install_requested = false;
                if self.shutdown_requested.take().is_some() {
                    let _ = self.send("cancel-quit", Command::CancelQuit);
                }
                self.preview_error = Some(message.clone());
                self.error(message);
            }
            Event::Preview(preview::Event::Sharecode {
                original,
                clipboard_sequence,
                result,
            }) => {
                let ui = self.window()?;
                let store = ui.global::<Store>();
                if store.get_page() == 1
                    && !store.get_read_only()
                    && self
                        .document
                        .draft
                        .as_ref()
                        .is_some_and(|p| crate::features::designer::same_design(p, &original))
                {
                    let code = result.map_err(anyhow::Error::msg)?;
                    dialogs::copy_if_current(
                        self.native_window()?,
                        &code,
                        Some(clipboard_sequence),
                    )?;
                    store.set_game_code_copied(true);
                    store.set_error(SharedString::default());
                }
            }
            Event::Preview(preview::Event::Error(message)) => {
                if self.closing {
                    self.closing = false;
                    if self.shutdown_requested.take().is_some() {
                        let _ = self.send("cancel-quit", Command::CancelQuit);
                    }
                }
                self.error(message);
            }
            Event::Preview(preview::Event::Anchored {
                original,
                mut changed,
            }) => {
                let current = self
                    .document
                    .draft
                    .as_ref()
                    .context("The crosshair has closed")?;
                anyhow::ensure!(
                    crate::features::designer::same_design(current, &original),
                    "The layer changed before its anchor could be adjusted. Retry."
                );
                if crate::features::designer::same_design(&original, &changed) {
                    return Ok(());
                }
                changed.revision = current.revision;
                changed.favorite = current.favorite;
                changed.modified_order = current.modified_order;
                self.begin_edit()?;
                self.document.draft = Some(changed);
                self.document.dirty = true;
                self.finish_group = true;
                self.render();
                self.refresh_document();
            }
            Event::Preview(preview::Event::Recovered {
                epoch,
                original,
                mut changed,
                state,
                action,
            }) => {
                anyhow::ensure!(
                    self.document.draft.as_ref().is_some_and(|draft| {
                        crate::features::designer::same_design(draft, &original)
                    }),
                    "The draft changed while recovery was preparing. Retry with the current draft."
                );
                anyhow::ensure!(
                    self.client.accepts(epoch),
                    "The engine connection changed during recovery. Retry with the current draft."
                );
                // Recovery reads a snapshot independently of the engine event queue.
                let recovered_revision = state.preset(changed.id).map(|p| p.revision);
                let accepted = state.revision >= self.state.revision || self.new_connection;
                if accepted {
                    self.state = state;
                    self.refresh_preset_models();
                }
                let current = self.state.preset(changed.id);
                let conflict = current.is_some_and(|preset| match action {
                    preview::RecoveryAction::Save => preset.revision != original.revision,
                    // Reapply can replace the version read by recovery, never a later edit.
                    preview::RecoveryAction::Reapply => Some(preset.revision) != recovered_revision,
                    preview::RecoveryAction::Export { .. } => false,
                });
                // Successful Save and Reapply already request thumbnails with the draft.
                if accepted
                    && (current.is_none()
                        || conflict
                        || matches!(action, preview::RecoveryAction::Export { .. }))
                {
                    self.request_missing_thumbnails();
                }
                match action {
                    preview::RecoveryAction::Reapply | preview::RecoveryAction::Save => {
                        let current = current.context(
                            "This crosshair was deleted. Export the draft to preserve it.",
                        )?;
                        if conflict {
                            self.document.conflict = true;
                            anyhow::bail!(
                                "The saved crosshair changed. Review the draft before replacing it."
                            );
                        }
                        changed.revision = current.revision;
                        changed.favorite = current.favorite;
                        changed.modified_order = current.modified_order;
                        self.document.draft = Some(changed);
                        self.document.dirty = true;
                        self.document.conflict = false;
                        self.document.save_paused = false;
                        self.window()?
                            .global::<Store>()
                            .set_error(SharedString::default());
                        self.group_open = false;
                        self.group_ending = false;
                        self.finish_group = true;
                        self.save_requested = true;
                        self.render();
                    }
                    preview::RecoveryAction::Export {
                        destination,
                        format,
                    } => {
                        self.client.export_draft(changed, destination, format)?;
                    }
                }
            }
        }
        Ok(())
    }
}

fn accept_status(current: &mut EngineStatus, mut incoming: EngineStatus) -> bool {
    if incoming.revision < current.revision {
        return false;
    }
    if incoming.update.revision < current.update.revision {
        incoming.update = current.update.clone();
    }
    *current = incoming;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_subscription_status_cannot_undo_live_visibility_or_update_progress() {
        let mut current = EngineStatus {
            revision: 4,
            visible: true,
            update: UpdateStatus {
                revision: 8,
                phase: UpdatePhase::Downloading,
                downloaded: 4096,
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(!accept_status(&mut current, EngineStatus::default()));
        assert!(current.visible);
        assert!(accept_status(
            &mut current,
            EngineStatus {
                revision: 5,
                visible: false,
                ..Default::default()
            }
        ));
        assert!(!current.visible);
        assert_eq!(current.update.phase, UpdatePhase::Downloading);
        assert_eq!(current.update.downloaded, 4096);
    }
}
