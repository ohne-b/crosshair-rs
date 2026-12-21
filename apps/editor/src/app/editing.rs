use super::*;
use crate::features::designer::{self, FieldKind};
use anyhow::{bail, ensure};

impl App {
    pub(super) fn draft_needs_saving(&self) -> bool {
        self.document.dirty
            || self.inflight.is_some()
            || self.group_open
            || self
                .document
                .draft
                .as_ref()
                .is_some_and(|draft| self.save_flushes.contains(&Some(draft.id)))
    }

    pub(super) fn flush_save(&mut self, changed: bool) -> Result<()> {
        if let Err(error) = self.send("save-flush", Command::Flush) {
            if changed {
                self.document.dirty = true;
                self.document.save_paused = true;
                self.refresh_document();
            }
            return Err(error);
        }
        // The client delivers replies in submission order. A clean flush has no edited draft.
        self.save_flushes.push_back(
            self.document
                .draft
                .as_ref()
                .filter(|_| changed)
                .map(|draft| draft.id),
        );
        Ok(())
    }

    pub(super) fn cancel_document_gesture(&mut self) {
        let conflicted = self.document.conflict;
        self.document.cancel_gesture(&self.state);
        if conflicted
            && !self.document.conflict
            && let Some(ui) = self.ui.upgrade()
        {
            ui.global::<Store>().set_error(SharedString::default());
        }
    }

    pub(super) fn open_document(&mut self, id: Id) -> Result<()> {
        if self
            .document
            .draft
            .as_ref()
            .is_some_and(|preset| preset.id == id)
        {
            self.window()?.global::<Store>().set_page(1);
            return Ok(());
        }
        ensure!(
            !self.document.conflict,
            "Resolve or export this draft before opening another crosshair"
        );
        if self.group_open || self.inflight.is_some() || self.document.dirty {
            self.modal = Modal::OpenDocument(id);
            self.show_modal(
                1,
                "Save this crosshair?",
                "Save your edits before opening another crosshair, or discard them.",
                "Save",
                "Discard",
                "",
            );
            return Ok(());
        }
        let preset = self
            .state
            .preset(id)
            .context("This crosshair no longer exists")?
            .clone();
        self.last_valid = Some(preset.clone());
        self.preview_sent = None;
        self.send("clear-preview", Command::ClearPreview)?;
        self.document.open(preset)?;
        self.window()?.global::<Store>().set_page(1);
        self.refresh_document();
        self.render();
        Ok(())
    }

    pub(super) fn begin_edit(&mut self) -> Result<()> {
        ensure!(
            !self.document.conflict,
            "This crosshair changed in the engine. Export the draft or discard it before continuing."
        );
        if let Some(error) = self.preview_error.take() {
            let ui = self.window()?;
            let store = ui.global::<Store>();
            if store.get_error() == error {
                store.set_error(SharedString::default());
            }
        }
        self.document.begin_gesture();
        Ok(())
    }

    pub(super) fn save_document(&mut self) -> Result<()> {
        ensure!(
            self.window()?.global::<Store>().get_connected(),
            "Reconnect before saving"
        );
        ensure!(
            !self.document.conflict,
            "The saved crosshair changed. Review or export this draft before replacing it."
        );
        if let Some(draft) = self.document.draft.as_ref().filter(|draft| {
            draft
                .layers
                .iter()
                .filter_map(|layer| layer.content.asset_id())
                .any(|id| !self.state.assets.contains_key(&id))
        }) {
            return self
                .preview
                .recover(draft.clone(), preview::RecoveryAction::Save);
        }
        self.document.save_paused = false;
        self.save_requested = true;
        self.finish_group = true;
        self.send_document()?;
        self.finish_edit()
    }

    pub(super) fn send_document(&mut self) -> Result<()> {
        self.send_validated(None)
    }

    pub(super) fn send_validated(&mut self, resize_frame: Option<Preset>) -> Result<()> {
        if self.inflight.is_some()
            || self.document.conflict
            || self.document.save_paused
            || self.cancel_group
            || self.group_ending
            || (self.preview_pending && resize_frame.is_none())
        {
            return Ok(());
        }
        if !self.window()?.global::<Store>().get_connected() {
            return Ok(());
        }
        // An intermediate frame may update the overlay, but only the final draft can be saved.
        let preview_only = resize_frame.is_some() || !self.save_requested;
        let document = resize_frame
            .or_else(|| self.document.draft.clone())
            .context("Open a crosshair first")?;
        if preview_only {
            let scale = self
                .state
                .active_profile()
                .map_or(1.0, |profile| profile.scale)
                .to_bits();
            if self.preview_inflight.is_none()
                && (self.preview_scale != scale
                    || self.preview_sent.as_ref().is_none_or(|sent| {
                        !designer::same_design(sent, &document)
                            || sent.revision != document.revision
                    }))
            {
                self.client.preview(document.clone())?;
                self.preview_inflight = Some(document);
                self.preview_inflight_scale = scale;
            }
            return Ok(());
        }
        if !self.document.dirty {
            if !self.group_open {
                self.save_requested = false;
                self.flush_save(false)?;
            }
            return Ok(());
        }
        if !self.group_open {
            self.send(
                "begin-edit",
                Command::BeginEdit {
                    preset: document.id,
                    expected_revision: document.revision,
                },
            )?;
            self.group_open = true;
        }
        self.client
            .document("document", document.clone(), document.revision)?;
        self.inflight = Some(document);
        Ok(())
    }

    pub(super) fn finish_edit(&mut self) -> Result<()> {
        if self.drag.is_none()
            && let Some(ui) = self.ui.upgrade()
        {
            ui.global::<Store>().set_moving_layer(false);
        }
        if !self.group_open {
            if self.finish_group && !self.preview_pending {
                self.document.finish_gesture();
                self.finish_group = false;
                self.cancel_group = false;
                self.pivot_base = None;
                self.refresh_document();
                EVENTS.with(|events| {
                    events
                        .borrow_mut()
                        .extend(self.deferred_ui.drain(..).map(Event::Ui))
                });
            }
            return Ok(());
        }
        if self.group_open
            && !self.group_ending
            && self.finish_group
            && self.inflight.is_none()
            && (!self.document.dirty || self.cancel_group)
        {
            self.send(
                if self.cancel_group {
                    "cancel-edit"
                } else {
                    "end-edit"
                },
                if self.cancel_group {
                    Command::CancelEdit
                } else {
                    Command::EndEdit
                },
            )?;
            self.finish_group = false;
            self.group_ending = true;
        }
        Ok(())
    }

    fn edit(&mut self, edit: impl FnOnce(&mut Preset, &BTreeSet<Id>) -> Result<()>) -> Result<()> {
        let before = self
            .document
            .draft
            .as_ref()
            .context("Open a crosshair first")?;
        let mut changed = before.clone();
        edit(&mut changed, &self.document.selected)?;
        validation::validate_preset(&changed, &self.state.assets)?;
        if changed == *before {
            return Ok(());
        }
        self.begin_edit()?;
        self.document.draft = Some(changed);
        self.document.dirty = true;
        self.finish_group = true;
        self.render();
        self.refresh_document();
        Ok(())
    }

    pub(super) fn property_edit(&mut self, key: &str, input: &str, phase: i32) -> Result<()> {
        ensure!(
            !self.window()?.global::<Store>().get_read_only(),
            "The application is finishing shutdown"
        );
        if phase == 4 {
            // Restore every selected layer, including differing starting values.
            self.preview_pending = false;
            self.cancel_document_gesture();
            self.cancel_group = true;
            self.finish_group = true;
            self.finish_edit()?;
            self.render();
            self.refresh_document();
            return Ok(());
        }
        ensure!(
            !self.animate || self.document.selected.len() == 1,
            "Select one layer to animate"
        );
        let mut value = input.to_owned();
        if phase == 3 {
            let field = self
                .fields
                .iter()
                .find(|field| field.key == key)
                .context("The selected field changed")?;
            let FieldKind::Choice(choices) = &field.kind else {
                bail!("The field is not a choice");
            };
            value = choices
                .get(input.parse::<usize>()?)
                .context("Choose a valid value")?
                .0
                .clone();
            if value == field.value {
                return Ok(());
            }
        }
        if key == "/transform/anchor" {
            let anchor: Anchor = serde_json::from_value(serde_json::json!(value))?;
            self.preview.set_anchor(
                self.document
                    .draft
                    .clone()
                    .context("Open a crosshair first")?,
                self.document.selected.iter().copied().collect(),
                anchor,
            );
            return Ok(());
        }
        if key == "@arm_shape" && value == "image" {
            ensure!(
                self.image_target.is_none(),
                "Wait for the current image import to finish"
            );
            let layer = self
                .document
                .selected_layer()
                .context("Select a crosshair layer")?
                .id;
            self.image_target = Some(ImageTarget::Arm {
                document: self.document_id()?,
                layer,
            });
            return self.import_image();
        }
        let before = self
            .document
            .draft
            .clone()
            .context("Open a crosshair first")?;
        let mut changed = before.clone();
        let result = (|| -> Result<()> {
            for layer in changed
                .layers
                .iter_mut()
                .filter(|layer| self.document.selected.contains(&layer.id) && !layer.locked)
            {
                if self.animate {
                    designer::apply_animation_field(
                        layer,
                        key,
                        &value,
                        &self.fonts,
                        self.animation_trigger,
                    )?;
                } else {
                    designer::apply_field(layer, key, &value, &self.fonts)?;
                }
            }
            validation::validate_preset(&changed, &self.state.assets)?;
            Ok(())
        })();
        if let Err(error) = result {
            if phase == 0 {
                return Ok(());
            }
            if phase >= 2 {
                self.finish_group = true;
                self.finish_edit()?;
                self.refresh_document();
            }
            return Err(error);
        }
        if changed != before {
            self.begin_edit()?;
            self.document.draft = Some(changed);
            self.document.dirty = true;
            self.render();
        }
        if phase >= 2 {
            self.finish_group = true;
            self.finish_edit()?;
            self.refresh_document();
        } else {
            self.window()?
                .global::<Store>()
                .set_dirty(self.draft_needs_saving());
        }
        Ok(())
    }

    pub(super) fn layer_action(&mut self, action: &str, value: &str) -> Result<()> {
        match action {
            "add-crosshair-preset" => {
                let mut layer = self
                    .palette
                    .iter()
                    .find(|preset| preset.id.to_string() == value)
                    .and_then(|preset| preset.layers.first())
                    .context("Choose a crosshair style")?
                    .clone();
                layer.id = Id::new_v4();
                let id = layer.id;
                self.edit(|preset, _| {
                    ensure!(preset.layers.len() < MAX_LAYERS, "Layer limit reached");
                    preset.layers.push(layer);
                    Ok(())
                })?;
                self.document.select(id, false);
                self.refresh_document();
            }
            "add-layer" => {
                let mut id = Id::nil();
                self.edit(|preset, _| {
                    id = designer::add_layer(preset, value)?;
                    Ok(())
                })?;
                self.document.select(id, false);
                self.refresh_document();
            }
            "layer-visible" | "layer-lock" => {
                let id: Id = value.parse()?;
                self.edit(|preset, _| {
                    let layer = preset
                        .layers
                        .iter_mut()
                        .find(|layer| layer.id == id)
                        .context("Layer was deleted")?;
                    if action == "layer-lock" {
                        layer.locked = !layer.locked;
                    } else {
                        ensure!(!layer.locked, "Unlock this layer to change its visibility");
                        layer.visible = !layer.visible;
                    }
                    Ok(())
                })?;
            }
            "unlock-layers" => self.edit(|preset, selected| {
                for layer in &mut preset.layers {
                    if selected.contains(&layer.id) {
                        layer.locked = false;
                    }
                }
                Ok(())
            })?,
            "delete-layer" => {
                let id: Id = value.parse()?;
                self.edit(|preset, _| {
                    ensure!(
                        !preset
                            .layers
                            .iter()
                            .any(|layer| layer.id == id && layer.locked),
                        "Unlock this layer from its context menu before deleting it"
                    );
                    preset.layers.retain(|layer| layer.id != id);
                    Ok(())
                })?;
            }
            "delete-layers" => self.edit(|preset, selected| {
                preset
                    .layers
                    .retain(|layer| !selected.contains(&layer.id) || layer.locked);
                Ok(())
            })?,
            "duplicate-layers" | "paste-layers" => {
                let source: Vec<Layer> = if action == "paste-layers" {
                    designer::parse_clipboard(
                        &dialogs::paste(self.native_window()?)?,
                        &self.state.assets,
                    )?
                } else {
                    self.document
                        .draft
                        .as_ref()
                        .context("Open a crosshair first")?
                        .layers
                        .iter()
                        .filter(|layer| self.document.selected.contains(&layer.id))
                        .cloned()
                        .collect()
                };
                let mut selected = BTreeSet::new();
                self.edit(|preset, _| {
                    ensure!(
                        preset.layers.len() + source.len() <= MAX_LAYERS,
                        "A crosshair can contain at most {MAX_LAYERS} layers"
                    );
                    for layer in source {
                        let mut duplicate = layer.duplicate();
                        duplicate.locked = false;
                        selected.insert(duplicate.id);
                        preset.layers.push(duplicate);
                    }
                    Ok(())
                })?;
                if action == "duplicate-layers" && !selected.is_empty() {
                    let ui = self.window()?;
                    let store = ui.global::<Store>();
                    store.set_layer_duplicates(store.get_layer_duplicates().wrapping_add(1));
                }
                self.document.selected = selected;
                self.refresh_document();
            }
            "copy-layers" | "cut-layers" => {
                self.document.copy_selection();
                dialogs::copy(
                    self.native_window()?,
                    &serde_json::to_string(
                        &serde_json::json!({"format":"crosshair-rs-layers-4","layers":self.document.clipboard}),
                    )?,
                )?;
                if action == "cut-layers" {
                    self.layer_action("delete-layers", "")?;
                }
            }
            "layer-order" => self.edit(|preset, selected| {
                designer::reorder(preset, selected, value);
                Ok(())
            })?,
            "layer-drop" => {
                let (id, target) = value
                    .split_once(':')
                    .context("Invalid layer reorder target")?;
                let id: Id = id.parse()?;
                let target: Id = target.parse()?;
                self.edit(|preset, _| {
                    let from = preset
                        .layers
                        .iter()
                        .position(|layer| layer.id == id)
                        .context("The layer was deleted")?;
                    let to = preset
                        .layers
                        .iter()
                        .position(|layer| layer.id == target)
                        .context("The target layer was deleted")?;
                    ensure!(
                        !preset.layers[from].locked,
                        "Unlock this layer to change its order"
                    );
                    let layer = preset.layers.remove(from);
                    preset.layers.insert(to, layer);
                    Ok(())
                })?;
            }
            "rename-document" => self.edit(|preset, _| {
                preset.name = value.trim().into();
                Ok(())
            })?,
            "draw" => {
                if self.animate {
                    self.action("designer-mode", "design")?;
                }
                if self.window()?.global::<Store>().get_drawing() {
                    self.window()?.global::<Store>().set_drawing(false);
                } else {
                    if !matches!(
                        self.document.selected_layer().map(|layer| &layer.content),
                        Some(Content::Freehand(_))
                    ) {
                        self.layer_action("add-layer", "draw")?;
                    }
                    self.window()?.global::<Store>().set_drawing(true);
                }
            }
            "draw-finish" => {
                self.window()?.global::<Store>().set_drawing(false);
            }
            "brush-size" => {
                let number: f32 = value.parse()?;
                ensure!(
                    number.is_finite() && number.fract() == 0.0 && (1.0..=256.0).contains(&number),
                    "Brush size must be a whole number from 1 to 256"
                );
                self.window()?.global::<Store>().set_brush_size(number);
            }
            "brush-color" => {
                let color =
                    Color::from_hex(value).context("Use six or eight hexadecimal digits")?;
                self.window()?
                    .global::<Store>()
                    .set_brush_swatch(slint::Color::from_argb_u8(
                        color.a, color.r, color.g, color.b,
                    ));
                self.window()?
                    .global::<Store>()
                    .set_brush_color(value.into());
            }
            _ => bail!("Unknown layer action"),
        }
        Ok(())
    }

    pub(super) fn import_image(&mut self) -> Result<()> {
        let result = (|| -> Result<bool> {
            if let Some(path) =
                dialogs::choose(self.native_window()?, false, dialogs::FileKind::Image, "")?
            {
                self.client
                    .stage_file(path, StagingPurpose::Image, "image")?;
                Ok(true)
            } else {
                Ok(false)
            }
        })();
        if !matches!(result, Ok(true)) {
            self.image_target = None;
        }
        result.map(|_| ())
    }

    pub(super) fn add_imported_image(&mut self, id: Id, width: u32, height: u32) -> Result<()> {
        let target = self
            .image_target
            .take()
            .context("Image import no longer has a target")?;
        let factor = (128.0 / width.max(height).max(1) as f32).min(1.0);
        let image = crosshair_core::Image::new(id, width as f32 * factor, height as f32 * factor);
        let mut select = None;
        self.edit(|preset, _| {
            match target {
                ImageTarget::New { document } => { ensure!(preset.id == document, "The image's crosshair is no longer open. Reopen it and import the image again."); let layer = Layer::new("Image", Content::Image(image)); select = Some(layer.id); preset.layers.push(layer); }
                ImageTarget::Arm { document, layer } => {
                    ensure!(preset.id == document, "The image's crosshair is no longer open");
                    let layer = preset.layers.iter_mut().find(|candidate| candidate.id == layer).context("Image layer was deleted")?;
                    ensure!(!layer.locked, "Unlock this layer before replacing its image");
                    let Content::Crosshair(crosshair) = &mut layer.content else { bail!("Select a crosshair layer"); };
                    crosshair.shape = ArmShape::Image(image);
                }
                ImageTarget::Layer { document, layer, prefix } => {
                    ensure!(preset.id == document, "The image's crosshair is no longer open");
                    let layer = preset.layers.iter_mut().find(|candidate| candidate.id == layer).context("Image layer was deleted")?;
                    ensure!(!layer.locked, "Unlock this layer before replacing its image");
                    let mut encoded = serde_json::to_value(&*layer)?;
                    *encoded.pointer_mut(&prefix).context("The image field changed")? = serde_json::to_value(image)?;
                    *layer = serde_json::from_value(encoded)?;
                }
            }
            Ok(())
        })?;
        if let Some(id) = select {
            self.document.select(id, false);
            self.refresh_document();
        }
        Ok(())
    }

    pub(super) fn shortcut(
        &mut self,
        text: &str,
        control: bool,
        shift: bool,
        alt: bool,
    ) -> Result<bool> {
        use slint::platform::Key;
        if self.window()?.global::<Store>().get_read_only() {
            return Ok(false);
        }
        if !alt {
            let recognized = if control {
                matches!(
                    text.to_ascii_lowercase().as_str(),
                    "z" | "y" | "d" | "c" | "x" | "v" | "s"
                )
            } else {
                [
                    Key::Escape,
                    Key::Delete,
                    Key::Backspace,
                    Key::LeftArrow,
                    Key::RightArrow,
                    Key::UpArrow,
                    Key::DownArrow,
                ]
                .iter()
                .any(|key| SharedString::from(*key).as_str() == text)
                    || matches!(text, "[" | "]")
            };
            if recognized {
                if text != SharedString::from(Key::Escape).as_str() && self.end_canvas_drag() {
                    self.finish_group = true;
                    self.finish_edit()?;
                }
                if self.group_ending
                    || (self.finish_group && (self.group_open || self.preview_pending))
                {
                    defer_ui(
                        &mut self.deferred_ui,
                        UiEvent::Shortcut(text.into(), control, shift, alt),
                    )?;
                    return Ok(true);
                }
            }
        }
        if text == SharedString::from(Key::Escape).as_str() {
            if self.capture.is_some() {
                self.cancel_capture()?;
            } else if !matches!(self.modal, Modal::None)
                || self.window()?.global::<Store>().get_modal_kind() != 0
            {
                self.action("modal-cancel", "")?;
            } else if self.playing {
                self.stop_playback();
                self.show_animated_target()?;
            } else if self.drag.is_some() || self.group_open {
                self.drag = None;
                self.pivot_base = None;
                self.preview_pending = false;
                self.cancel_document_gesture();
                self.cancel_group = true;
                self.finish_group = true;
                self.finish_edit()?;
                self.render();
                self.refresh_document();
            } else {
                self.window()?.global::<Store>().set_drawing(false);
            }
            return Ok(true);
        }
        if self.capture.is_some() {
            return Ok(true);
        }
        if !matches!(self.modal, Modal::None)
            || self.window()?.global::<Store>().get_modal_kind() != 0
            || alt
        {
            return Ok(false);
        }
        if control {
            let action = match text.to_lowercase().as_str() {
                "z" if shift => "redo",
                "z" => "undo",
                "y" => "redo",
                "d" => "duplicate-layers",
                "c" => "copy-layers",
                "x" => "cut-layers",
                "v" => "paste-layers",
                "s" => "flush",
                _ => return Ok(false),
            };
            if !matches!(action, "undo" | "redo" | "flush")
                && self.window()?.global::<Store>().get_page() != 1
            {
                return Ok(false);
            }
            self.action(action, "")?;
            return Ok(true);
        }
        if self.window()?.global::<Store>().get_page() != 1 {
            return Ok(false);
        }
        if text == SharedString::from(Key::Delete).as_str()
            || text == SharedString::from(Key::Backspace).as_str()
        {
            self.layer_action("delete-layers", "")?;
            return Ok(true);
        }
        if text == "[" || text == "]" {
            self.layer_action(
                "layer-order",
                if text == "[" {
                    if shift { "back" } else { "down" }
                } else if shift {
                    "front"
                } else {
                    "up"
                },
            )?;
            return Ok(true);
        }
        let amount = if shift { 10.0 } else { 1.0 };
        let delta = if text == SharedString::from(Key::LeftArrow).as_str() {
            Some((-amount, 0.0))
        } else if text == SharedString::from(Key::RightArrow).as_str() {
            Some((amount, 0.0))
        } else if text == SharedString::from(Key::UpArrow).as_str() {
            Some((0.0, -amount))
        } else if text == SharedString::from(Key::DownArrow).as_str() {
            Some((0.0, amount))
        } else {
            None
        };
        if let Some((x, y)) = delta {
            if self.animate {
                return Ok(true);
            }
            self.edit(|preset, selected| {
                designer::nudge(preset, selected, x, y);
                Ok(())
            })?;
            return Ok(true);
        }
        Ok(false)
    }
}
