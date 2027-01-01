use super::*;
use crate::{
    BindingRow, FieldGroup, FieldRow, LayerRow, PresetGroup, PresetRow, SelectionBounds,
    features::{
        designer::{self, FieldKind},
        keybinds, library, settings,
    },
};
use slint::{Model, ModelRc, VecModel};

fn model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    Rc::new(VecModel::from(rows)).into()
}
fn strings(values: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    model(values.into_iter().map(Into::into).collect())
}

fn inspector_groups(rows: Vec<FieldRow>) -> Vec<FieldGroup> {
    let mut fields = rows.into_iter().peekable();
    let mut groups = Vec::new();
    while let Some(first) = fields.next() {
        let paired = fields.peek().is_some_and(|next| {
            (first.kind == 2
                && next.kind == 2
                && matches!(
                    (first.label.as_str(), next.label.as_str()),
                    ("X", "Y")
                        | ("Scale", "Rotation")
                        | ("Length", "Thickness")
                        | ("Gap", "Rotation")
                        | ("Width", "Height")
                        | ("Bar width", "Bar thickness")
                ))
                || (first.label == "Opacity" && next.key == "/transform/anchor")
        });
        let second = if paired {
            fields.next().unwrap()
        } else {
            FieldRow::default()
        };
        groups.push(FieldGroup {
            first,
            second,
            paired,
        });
    }
    groups
}

fn update_rows<T: Clone + PartialEq + 'static>(
    current: &ModelRc<T>,
    rows: &[T],
    same_identity: impl Fn(&T, &T) -> bool,
) -> bool {
    let Some(current) = current.as_any().downcast_ref::<VecModel<T>>() else {
        return false;
    };
    if current.row_count() != rows.len()
        || rows.iter().enumerate().any(|(index, row)| {
            current
                .row_data(index)
                .is_none_or(|previous| !same_identity(&previous, row))
        })
    {
        return false;
    }
    for (index, row) in rows.iter().enumerate() {
        if current.row_data(index).as_ref() != Some(row) {
            current.set_row_data(index, row.clone());
        }
    }
    true
}

impl App {
    pub(super) fn refresh(&mut self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let store = ui.global::<Store>();
        store.set_profiles(strings(
            self.state
                .profiles
                .iter()
                .map(|profile| profile.name.clone()),
        ));
        store.set_profile_id(self.state.active_profile.to_string().into());
        store.set_profile_index(
            self.state
                .profiles
                .iter()
                .position(|profile| profile.id == self.state.active_profile)
                .unwrap_or(0) as i32,
        );
        store.set_output_mode(if self.state.settings.output_mode == OutputMode::GameBar {
            1
        } else {
            0
        });
        let filter = &self.state.settings.app_filter;
        store.set_app_filter_mode(match filter.mode {
            AppFilterMode::Everywhere => 0,
            AppFilterMode::Only => 1,
            AppFilterMode::Except => 2,
        });
        let row = |app: &str, profile_index| crate::AppFilterRow {
            key: app.into(),
            label: match app.strip_prefix("linux:") {
                Some(id) if cfg!(target_os = "linux") => id.into(),
                Some(id) => format!("{id} (Linux)").into(),
                None if cfg!(target_os = "linux") => format!("{app} (Windows)").into(),
                None => app.into(),
            },
            profile_index,
        };
        if filter.mode != AppFilterMode::Everywhere {
            store.set_selected_apps(model(
                filter.apps.iter().map(|name| row(name, -1)).collect(),
            ));
        } else if store.get_selected_apps().row_count() != 0 {
            store.set_selected_apps(ModelRc::default());
        }
        store.set_app_profiles(model(
            self.state
                .settings
                .app_profiles
                .iter()
                .map(|rule| {
                    let index = self
                        .state
                        .profiles
                        .iter()
                        .position(|p| p.id == rule.profile)
                        .expect("validated app profile");
                    row(&rule.app, index as i32)
                })
                .collect(),
        ));
        store.set_startup(self.status.startup_enabled.unwrap_or(false));
        store.set_startup_known(self.status.startup_enabled.is_some());
        #[cfg(target_os = "linux")]
        store.set_system_title_bar(self.state.settings.linux_system_title_bar);
        store.set_hardware_acceleration(self.state.settings.editor_hardware_acceleration);
        store.set_show_on_launch(self.state.settings.show_on_launch);
        store.set_hide_while_cursor_visible(self.state.settings.hide_while_cursor_visible);
        store.set_check_updates(self.state.settings.check_updates);
        store.set_allow_prereleases(self.state.settings.allow_prereleases);
        frame::set_theme(&ui, self.pending_theme.unwrap_or(self.state.settings.theme));
        store.set_discord_presence(self.state.settings.discord_presence);
        store.set_discord_style(match self.state.settings.discord_style {
            crosshair_core::DiscordStyle::Simple => 0,
            crosshair_core::DiscordStyle::Quote => 1,
        });
        if let Some(profile) = self.state.active_profile() {
            store.set_output_scale(profile.scale);
            store.set_output_x(profile.offset.x);
            store.set_output_y(profile.offset.y);
            store.set_positions(strings(
                profile
                    .positions
                    .iter()
                    .map(|position| position.name.clone()),
            ));
        }
        self.refresh_preset_models();
        self.refresh_document();
        self.refresh_status();
    }

    pub(super) fn refresh_preset_models(&self) {
        // Aim and shortcuts index the names and thumbnails in saved order.
        self.refresh_library();
        self.refresh_bindings();
    }

    pub(super) fn refresh_library(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let store = ui.global::<Store>();
        if store.get_browse_counts().row_count() == 0 {
            store.set_browse_counts(model(crosshair_core::browse::COUNTS.to_vec()));
        }
        store.set_selector_total(self.state.presets.len() as i32);
        store.set_selector_favorite_count(
            self.state
                .presets
                .iter()
                .filter(|preset| preset.favorite)
                .count() as i32,
        );
        store.set_total_presets(self.state.presets.len() as i32);
        store.set_favorite_presets(
            self.state
                .presets
                .iter()
                .filter(|preset| preset.favorite)
                .count() as i32,
        );
        store.set_preset_thumbnails(model(
            self.state
                .presets
                .iter()
                .map(|preset| {
                    self.thumbnails
                        .get(&preset.id)
                        .map(|(_, image, _)| image.clone())
                        .unwrap_or_default()
                })
                .collect(),
        ));
        let selected = self
            .status
            .selected_preset
            .or_else(|| self.state.selected_preset().map(|preset| preset.id));
        let preset_row = |preset: &Preset| PresetRow {
            id: preset.id.to_string().into(),
            name: preset.name.clone().into(),
            thumbnail: self
                .thumbnails
                .get(&preset.id)
                .map(|(_, image, _)| image.clone())
                .unwrap_or_default(),
            selected: selected == Some(preset.id),
            favorite: preset.favorite,
        };
        let selector_rows: Vec<_> = library::filtered(
            &self.state,
            &store.get_selector_search(),
            store.get_selector_favorites(),
            0,
        )
        .into_iter()
        .map(preset_row)
        .collect();
        let palette_rows: Vec<_> = self.palette.iter().map(preset_row).collect();
        if !update_rows(&store.get_layer_presets(), &palette_rows, |a, b| {
            a.id == b.id
        }) {
            store.set_layer_presets(model(palette_rows));
        }
        if !update_rows(&store.get_selector_presets(), &selector_rows, |a, b| {
            a.id == b.id
        }) {
            store.set_selector_presets(model(selector_rows));
        }
        let rows: Vec<_> = library::filtered_presets(
            if store.get_browsing() {
                crosshair_core::browse::section(&self.browse, store.get_browse_section())
            } else {
                &self.state.presets
            },
            &store.get_search(),
            !store.get_browsing() && store.get_favorites(),
            if store.get_browsing() {
                0
            } else {
                store.get_sort()
            },
        )
        .into_iter()
        .map(preset_row)
        .collect();
        let columns = store.get_library_columns().clamp(2, 20) as usize;
        let groups = store.get_preset_groups();
        let same_groups = groups.row_count() == rows.len().div_ceil(columns)
            && rows.chunks(columns).enumerate().all(|(index, items)| {
                groups.row_data(index).is_some_and(|group| {
                    group.items.row_count() == items.len()
                        && items.iter().enumerate().all(|(index, item)| {
                            group
                                .items
                                .row_data(index)
                                .is_some_and(|previous| previous.id == item.id)
                        })
                })
            });
        if same_groups {
            for (index, items) in rows.chunks(columns).enumerate() {
                if let Some(group) = groups.row_data(index) {
                    update_rows(&group.items, items, |a, b| a.id == b.id);
                }
            }
        } else {
            store.set_preset_groups(model(
                rows.chunks(columns)
                    .map(|items| PresetGroup {
                        items: model(items.to_vec()),
                    })
                    .collect(),
            ));
        }
        if !update_rows(&store.get_presets(), &rows, |a, b| a.id == b.id) {
            store.set_presets(model(rows));
        }
    }

    pub(super) fn refresh_thumbnail(&self, id: Id, image: &slint::Image) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let store = ui.global::<Store>();
        // Shortcut and Aim targets use saved order, independent of both filters.
        let saved = self.state.presets.iter().position(|preset| preset.id == id);
        if let Some(index) = saved {
            store
                .get_preset_thumbnails()
                .set_row_data(index, image.clone());
        }

        let id = id.to_string();
        let update = |rows: ModelRc<PresetRow>, hint: Option<usize>| {
            // Try the usual position first, but always check IDs after filtering or sorting.
            let (index, mut row) =
                hint.into_iter()
                    .chain(0..rows.row_count())
                    .find_map(|index| {
                        let row = rows.row_data(index)?;
                        (row.id == id).then_some((index, row))
                    })?;
            row.thumbnail = image.clone();
            rows.set_row_data(index, row);
            Some(index)
        };
        update(store.get_selector_presets(), saved);
        update(store.get_layer_presets(), None);
        // Each group contains a chunk of the same filtered Saved or Browse rows.
        let columns = store.get_library_columns().clamp(2, 20) as usize;
        if let Some(index) = update(store.get_presets(), saved)
            && let Some(group) = store.get_preset_groups().row_data(index / columns)
        {
            update(group.items, Some(index % columns));
        }
    }

    pub(super) fn refresh_status(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let store = ui.global::<Store>();
        store.set_visible(self.status.enabled);
        #[cfg(target_os = "linux")]
        {
            store.set_game_input(self.status.game_input);
            store.set_game_input_error(
                self.status
                    .game_input_error
                    .as_deref()
                    .unwrap_or_default()
                    .into(),
            );
        }
        store.set_startup(self.status.startup_enabled.unwrap_or(false));
        store.set_startup_known(self.status.startup_enabled.is_some());
        store.set_app_filter_unavailable(self.status.app_filter_unavailable);
        let hide_cursor = self.state.settings.hide_while_cursor_visible;
        store.set_cursor_unavailable(hide_cursor && self.status.cursor_visible.is_none());
        let live_profile = self
            .state
            .profile(self.status.active_profile)
            .or_else(|| self.state.active_profile());
        store.set_automatic_profile(self.status.automatic_profile);
        store.set_visibility_reason(if self.status.enabled && self.status.app_filter_hidden {
            "Hidden by app filter".into()
        } else if self.status.enabled && hide_cursor && self.status.cursor_visible == Some(true) {
            "Hidden while the cursor is visible".into()
        } else if self.status.enabled && !self.status.visible {
            match live_profile
                .filter(|profile| {
                    profile.actions.hold_to_hide.is_none()
                        && profile.actions.controller.hold_to_hide.is_none()
                })
                .map(|profile| profile.actions.aim_action)
            {
                Some(AimAction::ShowWhileHeld) => "Hidden until Aim is held",
                Some(AimAction::HideWhileHeld) => "Hidden while Aim is held",
                _ => "Crosshair temporarily hidden",
            }
            .into()
        } else {
            SharedString::default()
        });
        store.set_controller_error(
            self.status
                .controller_error
                .as_deref()
                .unwrap_or_default()
                .into(),
        );
        let settings = &self.state.settings;
        let key = settings.global_toggle.as_ref().map(keybinds::chord_label);
        let controller = settings.controller_toggle.map(keybinds::controller_label);
        store.set_visibility_shortcut(match (key, controller) {
            (Some(key), Some(control)) => format!("{key} / {control}").into(),
            (Some(key), None) => key.into(),
            (None, Some(control)) => control.into(),
            (None, None) => "Unbound".into(),
        });
        let local_history = store.get_page() == 1 && self.document.draft.is_some();
        store.set_can_undo(if local_history {
            self.document.can_undo()
        } else {
            self.status.can_undo
        });
        store.set_can_redo(if local_history {
            self.document.can_redo()
        } else {
            self.status.can_redo
        });
        let active = self
            .status
            .selected_preset
            .or_else(|| self.state.selected_preset().map(|preset| preset.id));
        if let Some(active) = active {
            store.set_active_thumbnail(
                if self
                    .last_valid
                    .as_ref()
                    .is_some_and(|preset| preset.id == active)
                    && self
                        .document
                        .draft
                        .as_ref()
                        .is_some_and(|preset| preset.id == active)
                    && store.get_preview_thumbnail().size().width > 0
                {
                    store.get_preview_thumbnail()
                } else {
                    self.thumbnails
                        .get(&active)
                        .map(|(_, _, image)| image.clone())
                        .unwrap_or_default()
                },
            );
            store.set_active_name(
                self.state
                    .preset(active)
                    .or_else(|| self.browse.iter().find(|preset| preset.id == active))
                    .map(|preset| preset.name.clone())
                    .unwrap_or_default()
                    .into(),
            );
        }
        store.set_document_active(self.document.draft.as_ref().map(|preset| preset.id) == active);
        store.set_monitors(strings(
            std::iter::once("Primary monitor".into()).chain(
                self.status
                    .monitors
                    .iter()
                    .map(|monitor| monitor.name.clone()),
            ),
        ));
        store.set_monitor_index(
            self.status
                .monitors
                .iter()
                .position(|monitor| self.state.settings.monitor.as_ref() == Some(&monitor.id))
                .map(|index| index + 1)
                .unwrap_or(0) as i32,
        );
        let widget = &self.status.widget;
        store.set_widget_installed(widget.installed);
        store.set_widget_open(widget.is_open());
        store.set_widget_pinned(widget.pinned);
        let hint = widget.setup_hint();
        store.set_widget_ready(hint.is_none());
        let widget_status = hint.unwrap_or_else(|| {
            if self.state.settings.output_mode == OutputMode::Desktop {
                "Ready to switch to Game Bar"
            } else if !widget.visible {
                "Pinned · hidden by Game Bar"
            } else if self.status.visible && !widget.positioned {
                "Pinned · check widget position"
            } else {
                "Pinned · connected"
            }
        });
        store.set_widget_status(widget_status.into());
        store.set_update_phase(match self.status.update.phase {
            UpdatePhase::Idle => 0,
            UpdatePhase::Checking => 1,
            UpdatePhase::Current => 2,
            UpdatePhase::Available => 3,
            UpdatePhase::Downloading => 4,
            UpdatePhase::Ready => 5,
            UpdatePhase::Installing => 6,
            UpdatePhase::Failed => 7,
        });
        store.set_update_progress(
            self.status
                .update
                .total
                .filter(|total| *total > 0)
                .map(|total| (self.status.update.downloaded as f64 / total as f64).min(1.0) as f32)
                .unwrap_or(0.0),
        );
        store.set_update_total(self.status.update.total.is_some_and(|total| total > 0));
        store.set_update_status(settings::update_label(&self.status.update).into());
        store.set_update_version(
            self.status
                .update
                .version
                .clone()
                .unwrap_or_default()
                .into(),
        );
        store.set_update_bytes(settings::download_progress(&self.status.update).into());
        store.set_update_error(self.status.update.error.clone().unwrap_or_default().into());
        store.set_version(self.status.update.current_version.clone().into());
        if let Some(error) = self
            .status
            .save_error
            .as_ref()
            .or(self.status.render_error.as_ref())
        {
            store.set_error(error.into());
        }
    }

    pub(super) fn refresh_document(&mut self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let store = ui.global::<Store>();
        store.set_inspector_selection(self.selection_token().into());
        store.set_animate(self.animate);
        store.set_animation_trigger(match self.animation_trigger {
            AnimationTrigger::Aim => 0,
            AnimationTrigger::Fire => 1,
            AnimationTrigger::Movement => 2,
        });
        store.set_single_selection(self.document.selected.len() == 1);
        let selected_animation = self.document.selected_layer().and_then(|layer| {
            layer
                .animations
                .iter()
                .find(|a| a.trigger == self.animation_trigger)
                .map(|animation| (layer, animation))
        });
        store.set_has_animation(selected_animation.is_some());
        store.set_animation_target_needed(
            selected_animation.is_some_and(|(layer, a)| a.enabled && !a.effective_for(layer)),
        );
        let can_preview = |trigger| {
            self.document.draft.as_ref().is_some_and(|preset| {
                preset
                    .layers
                    .iter()
                    .filter(|layer| layer.visible)
                    .any(|layer| {
                        layer
                            .animations
                            .iter()
                            .any(|a| a.trigger == trigger && a.effective_for(layer))
                    })
            })
        };
        store.set_can_preview_aim(can_preview(AnimationTrigger::Aim));
        store.set_can_preview_fire(can_preview(AnimationTrigger::Fire));
        store.set_can_preview_movement(can_preview(AnimationTrigger::Movement));
        store.set_document_open(self.document.draft.is_some());
        store.set_dirty(self.draft_needs_saving());
        store.set_save_paused(self.document.save_paused || self.document.conflict);
        store.set_selection_editable(self.document.draft.as_ref().is_some_and(|preset| {
            preset
                .layers
                .iter()
                .any(|layer| self.document.selected.contains(&layer.id) && !layer.locked)
        }));
        if let Some(preset) = &self.document.draft {
            store.set_document_id(preset.id.to_string().into());
            store.set_document_name(preset.name.clone().into());
            let layers: Vec<_> = preset
                .layers
                .iter()
                .rev()
                .map(|layer| LayerRow {
                    id: layer.id.to_string().into(),
                    name: layer.name.clone().into(),
                    kind: layer.content.kind_name().into(),
                    selected: self.document.selected.contains(&layer.id),
                    shown: layer.visible,
                    locked: layer.locked,
                })
                .collect();
            if !update_rows(&store.get_layers(), &layers, |a, b| a.id == b.id) {
                store.set_layers(model(layers));
            }
        }
        if !self.group_open || self.finish_group {
            self.fields = self
                .document
                .selected_layer()
                .map(|layer| {
                    if self.animate {
                        if self.document.selected.len() == 1 {
                            designer::animation_fields(layer, &self.fonts, self.animation_trigger)
                        } else {
                            Vec::new()
                        }
                    } else {
                        designer::fields(layer, &self.fonts, self.document.selected.len() > 1)
                    }
                })
                .unwrap_or_default();
            let mut collapsed = false;
            let selection: SharedString = self.selection_token().into();
            let rows: Vec<FieldRow> = self
                .fields
                .iter()
                .filter_map(|field| {
                    if matches!(field.kind, FieldKind::Section) {
                        collapsed = self.collapsed.contains(&field.key);
                    } else if collapsed {
                        return None;
                    }
                    let mut row = FieldRow {
                        selection: selection.clone(),
                        key: field.key.clone().into(),
                        label: field.label.clone().into(),
                        value: field.value.clone().into(),
                        reset: self.animate
                            && self.document.selected_layer().is_some_and(|layer| {
                                designer::animation_changed(
                                    layer,
                                    &field.key,
                                    self.animation_trigger,
                                )
                            }),
                        ..Default::default()
                    };
                    match &field.kind {
                        FieldKind::Section => {
                            row.kind = 0;
                            row.checked = collapsed;
                        }
                        FieldKind::Text => row.kind = 1,
                        FieldKind::Number { min, max, .. } => {
                            row.kind = 2;
                            row.minimum = *min;
                            row.maximum = *max;
                            row.step = if matches!(
                                field.key.trim_start_matches("@animated:"),
                                "/transform/scale" | "/opacity"
                            ) || field.key.contains("/crop/")
                            {
                                0.01
                            } else {
                                1.0
                            };
                            row.numeric = field.value.parse().unwrap_or_default();
                            row.pixel_size = row.step == 1.0
                                && matches!(
                                    field.key.rsplit('/').next(),
                                    Some(
                                        "length"
                                            | "thickness"
                                            | "gap"
                                            | "diameter"
                                            | "radius"
                                            | "depth"
                                            | "width"
                                            | "height"
                                            | "size"
                                            | "blur"
                                    )
                                );
                        }
                        FieldKind::Toggle => {
                            row.kind = 3;
                            row.checked = field.value == "true";
                        }
                        FieldKind::Color => {
                            row.kind = 4;
                            if let Some(color) = Color::from_hex(&field.value) {
                                row.swatch =
                                    slint::Color::from_argb_u8(color.a, color.r, color.g, color.b);
                            }
                        }
                        FieldKind::Choice(choices) => {
                            row.kind = 5;
                            row.selected = choices
                                .iter()
                                .position(|(value, _)| value == &field.value)
                                .unwrap_or_default()
                                as i32;
                            row.choices = strings(choices.iter().map(|(_, label)| label.clone()));
                        }
                        FieldKind::Action => row.kind = 6,
                    }
                    Some(row)
                })
                .collect();
            let rows = inspector_groups(rows);
            if !update_rows(&store.get_fields(), &rows, |a, b| {
                a.first.key == b.first.key
                    && a.first.selection == b.first.selection
                    && a.first.kind == b.first.kind
                    && a.paired == b.paired
                    && a.second.key == b.second.key
            }) {
                store.set_fields(model(rows));
            }
        }
        self.refresh_bounds();
        self.refresh_status();
    }
    pub(super) fn selection_token(&self) -> String {
        self.document
            .draft
            .iter()
            .map(|document| document.id)
            .chain(self.document.selected.iter().copied())
            .map(|id| id.to_string())
            .chain(std::iter::once(if self.animate {
                format!("animate:{:?}", self.animation_trigger)
            } else {
                "design".to_owned()
            }))
            .collect::<Vec<_>>()
            .join(":")
    }

    pub(super) fn refresh_bounds(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        ui.global::<Store>().set_selection_bounds(
            self.selection_bounds()
                .map(|selection| selection.oriented.unwrap_or((selection.painted, 0.0)))
                .map(|(bounds, rotation)| SelectionBounds {
                    rotation,
                    x: bounds.left,
                    y: bounds.top,
                    width: bounds.width(),
                    height: bounds.height(),
                    active: true,
                })
                .unwrap_or_default(),
        );
    }

    pub(super) fn refresh_bindings(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let store = ui.global::<Store>();
        store.set_preset_names(strings(
            self.state.presets.iter().map(|preset| preset.name.clone()),
        ));
        let settings = &self.state.settings;
        let mouse = |chord: &Option<InputChord>| {
            chord.as_ref().is_some_and(|c| {
                matches!(c.trigger, InputKey::Mouse { .. } | InputKey::Wheel { .. })
            })
        };
        let mut movement = Vec::new();
        let mut favorites = Vec::new();
        let mut rows = vec![BindingRow {
            id: "global".into(),
            direction: Default::default(),
            name: SharedString::default(),
            action: "Global toggle".into(),
            mouse: mouse(&settings.global_toggle),
            target: SharedString::default(),
            target_index: -1,
            enabled: true,
            chord: settings
                .global_toggle
                .as_ref()
                .map(keybinds::chord_label)
                .unwrap_or_default()
                .into(),
            controller: settings
                .controller_toggle
                .map(keybinds::controller_label)
                .unwrap_or_default()
                .into(),
            shortcut: false,
            global: true,
        }];
        if let Some(profile) = self.state.active_profile() {
            store.set_aim_action(match profile.actions.aim_action {
                AimAction::None => 0,
                AimAction::ToggleVisibility => 1,
                AimAction::HideWhileHeld => 2,
                AimAction::ShowWhileHeld => 3,
                AimAction::TogglePreset { .. } => 4,
                AimAction::ShowPresetWhileHeld { .. } => 5,
            });
            let target = profile.actions.aim_action.target();
            store.set_aim_target(target.map(|id| id.to_string()).unwrap_or_default().into());
            store.set_aim_target_name(
                target
                    .and_then(|id| self.state.preset(id))
                    .map(|p| p.name.clone())
                    .unwrap_or_default()
                    .into(),
            );
            store.set_aim_target_index(
                target
                    .and_then(|id| self.state.presets.iter().position(|p| p.id == id))
                    .map_or(-1, |i| i as i32),
            );
            let keys = &profile.actions;
            let pad = &keys.controller;
            for (id, action, key, control, direction) in [
                ("aim", "Aim", &keys.aim, pad.aim, ""),
                ("fire", "Fire", &keys.fire, pad.fire, ""),
                ("reload", "Reload", &keys.reload, pad.reload, ""),
                (
                    "hide",
                    "Hold to hide",
                    &keys.hold_to_hide,
                    pad.hold_to_hide,
                    "",
                ),
                (
                    "editor",
                    "Open editor",
                    &keys.open_editor,
                    pad.open_editor,
                    "",
                ),
                (
                    "previous",
                    "Previous favorite",
                    &keys.previous_favorite,
                    pad.previous_favorite,
                    "",
                ),
                (
                    "next",
                    "Next favorite",
                    &keys.next_favorite,
                    pad.next_favorite,
                    "",
                ),
                (
                    "forward",
                    "Move forward",
                    &keys.movement[0],
                    pad.movement[0],
                    "Forward",
                ),
                (
                    "left",
                    "Move left",
                    &keys.movement[1],
                    pad.movement[1],
                    "Left",
                ),
                (
                    "backward",
                    "Move backward",
                    &keys.movement[2],
                    pad.movement[2],
                    "Back",
                ),
                (
                    "right",
                    "Move right",
                    &keys.movement[3],
                    pad.movement[3],
                    "Right",
                ),
            ] {
                let group = match id {
                    "previous" | "next" => &mut favorites,
                    _ if !direction.is_empty() => &mut movement,
                    _ => &mut rows,
                };
                group.push(BindingRow {
                    id: id.into(),
                    action: action.into(),
                    mouse: mouse(key),
                    direction: direction.into(),
                    enabled: true,
                    chord: key
                        .as_ref()
                        .map(keybinds::chord_label)
                        .unwrap_or_default()
                        .into(),
                    controller: control
                        .map(keybinds::controller_label)
                        .unwrap_or_default()
                        .into(),
                    global: true,
                    ..Default::default()
                });
            }
            rows.extend(profile.bindings.iter().map(|binding| {
                BindingRow {
                    id: binding.id.to_string().into(),
                    action: keybinds::action_name(&binding.action).into(),
                    mouse: mouse(&binding.chord),
                    name: if binding.name.is_empty() {
                        binding
                            .action
                            .target()
                            .and_then(|id| self.state.preset(id))
                            .map(|preset| preset.name.clone())
                            .unwrap_or_default()
                    } else {
                        binding.name.clone()
                    }
                    .into(),
                    target: binding
                        .action
                        .target()
                        .map(|id| id.to_string())
                        .unwrap_or_default()
                        .into(),
                    chord: binding
                        .chord
                        .as_ref()
                        .map(keybinds::chord_label)
                        .unwrap_or_default()
                        .into(),
                    controller: binding
                        .controller
                        .map(keybinds::controller_label)
                        .unwrap_or_default()
                        .into(),
                    enabled: binding.enabled,
                    target_index: binding
                        .action
                        .target()
                        .and_then(|id| self.state.presets.iter().position(|preset| preset.id == id))
                        .map(|index| index as i32)
                        .unwrap_or(-1),
                    direction: Default::default(),
                    shortcut: matches!(binding.action, BindingAction::SelectPreset { .. }),
                    global: false,
                }
            }));
        }
        if !store.get_pending_shortcut().is_empty()
            && let Ok(preset) = store.get_pending_preset().parse::<Id>()
        {
            if let Some(index) = self.state.presets.iter().position(|p| p.id == preset) {
                store.set_target_index(index as i32);
            } else {
                store.set_request_shortcut(false);
                store.set_pending_shortcut("".into());
            }
        }
        let pending_saved = rows
            .iter()
            .any(|row| row.id == store.get_pending_shortcut());
        if !update_rows(&store.get_favorite_bindings(), &favorites, |a, b| {
            a.id == b.id
        }) {
            store.set_favorite_bindings(model(favorites));
        }
        if !update_rows(&store.get_movement_bindings(), &movement, |a, b| {
            a.id == b.id
        }) {
            store.set_movement_bindings(model(movement));
        }
        if !update_rows(&store.get_bindings(), &rows, |a, b| a.id == b.id) {
            store.set_bindings(model(rows));
        }
        if pending_saved {
            store.set_pending_shortcut("".into());
        }
    }

    pub(super) fn show_modal(
        &self,
        kind: i32,
        title: &str,
        message: &str,
        confirm: &str,
        alternate: &str,
        text: &str,
    ) {
        if let Some(ui) = self.ui.upgrade() {
            let store = ui.global::<Store>();
            store.set_modal_kind(kind);
            store.set_modal_title(title.into());
            store.set_modal_message(message.into());
            store.set_modal_confirm(confirm.into());
            store.set_modal_alternate(alternate.into());
            store.set_modal_text(text.into());
        }
    }
    pub(super) fn hide_modal(&mut self) {
        if let Modal::ImportFile(token) = self.modal {
            let _ = self.send("discard-import", Command::DiscardStaging { token });
        }
        self.modal = Modal::None;
        if let Some(ui) = self.ui.upgrade() {
            let store = ui.global::<Store>();
            let was_menu = store.get_modal_kind() == 3;
            if store.get_modal_kind() == 7 {
                store.set_code_preview(slint::Image::default());
            }
            store.set_modal_kind(0);
            if was_menu {
                store.set_modal_options(ModelRc::default());
                store.set_modal_actions(ModelRc::default());
            }
        }
    }
    pub(super) fn menu(&mut self, title: &str, choices: Vec<(&str, String, String)>) {
        let labels = strings(choices.iter().map(|(label, _, _)| (*label).to_owned()));
        let actions = strings(choices.iter().map(|(_, action, _)| action.clone()));
        self.modal = Modal::Menu(
            choices
                .into_iter()
                .map(|(_, action, argument)| (action, argument))
                .collect(),
        );
        self.show_modal(3, title, "", "", "", "");
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<Store>().set_modal_options(labels);
            ui.global::<Store>().set_modal_actions(actions);
        }
    }
}

#[cfg(test)]
mod inspector_tests {
    use super::*;

    #[test]
    fn refreshing_models_notifies_only_changed_rows_and_preserves_identity() {
        let rows = vec![
            LayerRow {
                id: "a".into(),
                name: "First".into(),
                ..Default::default()
            },
            LayerRow {
                id: "b".into(),
                name: "Second".into(),
                ..Default::default()
            },
        ];
        let current = model(rows.clone());
        let notifications = Rc::new(std::cell::Cell::new(0));
        let counter = notifications.clone();
        let observed = slint::FilterModel::new(current.clone(), move |_| {
            counter.set(counter.get() + 1);
            true
        });
        assert_eq!(observed.row_count(), 2);
        notifications.set(0);
        assert!(update_rows(&current, &rows, |a, b| a.id == b.id));
        assert_eq!(notifications.get(), 0);
        let mut changed = rows;
        changed[1].selected = true;
        assert!(update_rows(&current, &changed, |a, b| a.id == b.id));
        assert_eq!(notifications.get(), 1);
        assert!(current.row_data(1).unwrap().selected);
        changed.swap(0, 1);
        assert!(!update_rows(&current, &changed, |a, b| a.id == b.id));
        assert_eq!(current.row_data(0).unwrap().id, "a");
        assert_eq!(notifications.get(), 1);
    }

    #[test]
    #[ignore = "manual software-renderer timing benchmark; run with --nocapture"]
    fn editor_frame_timings() {
        use slint::platform::{Platform, WindowAdapter, WindowEvent, software_renderer::*};
        use std::time::Instant;
        struct Headless(Rc<MinimalSoftwareWindow>);
        impl Platform for Headless {
            fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
                Ok(self.0.clone())
            }
        }
        let window = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        slint::platform::set_platform(Box::new(Headless(window.clone()))).unwrap();
        let ui = AppWindow::new().unwrap();
        ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
        let store = ui.global::<Store>();
        store.set_connected(true);
        store.set_page(1);
        store.set_document_name("Timing fixture".into());
        store.set_selection_editable(true);
        store.on_format_number(|value| designer::format_number(value).into());
        let rows = inspector_groups(
            (0..40)
                .map(|index| FieldRow {
                    selection: "fixture".into(),
                    key: format!("field-{index}").into(),
                    label: ["Length", "Thickness", "Gap", "Rotation"][index % 4].into(),
                    kind: 2,
                    numeric: 10.0,
                    maximum: 512.0,
                    step: 1.0,
                    ..Default::default()
                })
                .collect(),
        );
        store.set_fields(model(rows.clone()));
        ui.show().unwrap();
        let mut buffer = vec![slint::Rgb8Pixel::default(); 1280 * 800];
        slint::platform::update_timers_and_animations();
        window.draw_if_needed(|renderer| {
            renderer.render(&mut buffer, 1280);
        });
        for scenario in [
            "scroll",
            "inspector-update",
            "preview-resize",
            "large-preview-resize",
        ] {
            ui.window().dispatch_event(WindowEvent::PointerScrolled {
                position: slint::LogicalPosition::new(1150.0, 450.0),
                delta_x: 0.0,
                delta_y: 10000.0,
            });
            slint::platform::update_timers_and_animations();
            window.draw_if_needed(|renderer| {
                renderer.render(&mut buffer, 1280);
            });
            let mut samples = Vec::new();
            let mut draws = 0;
            for frame in 0..70 {
                let start = Instant::now();
                match scenario {
                    "scroll" => ui.window().dispatch_event(WindowEvent::PointerScrolled {
                        position: slint::LogicalPosition::new(1150.0, 450.0),
                        delta_x: 0.0,
                        delta_y: if frame % 20 < 10 { -24.0 } else { 24.0 },
                    }),
                    "inspector-update" => {
                        let mut changed = rows.clone();
                        changed[0].first.numeric = 10.0 + frame as f32;
                        update_rows(&store.get_fields(), &changed, |a, b| {
                            a.first.key == b.first.key
                        });
                    }
                    _ => {
                        let size = (if scenario == "large-preview-resize" {
                            768
                        } else {
                            224
                        }) + frame % 32;
                        let raster = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(size, size);
                        store.set_canvas_tiles(model(vec![crate::CanvasTile {
                            bitmap: slint::Image::from_rgba8_premultiplied(raster),
                            width: size as f32 / 8.0,
                            height: size as f32 / 8.0,
                            ..Default::default()
                        }]));
                    }
                }
                slint::platform::update_timers_and_animations();
                let drew = window.draw_if_needed(|renderer| {
                    renderer.render(&mut buffer, 1280);
                });
                draws += usize::from(drew);
                if frame >= 10 {
                    samples.push(start.elapsed().as_secs_f64() * 1000.0);
                }
            }
            assert!(
                draws >= 60,
                "{scenario} must exercise actual paints: {draws}"
            );
            samples.sort_by(f64::total_cmp);
            println!(
                "{scenario}: p50={:.2}ms p95={:.2}ms worst={:.2}ms",
                samples[30], samples[57], samples[59]
            );
        }
        ui.hide().unwrap();
    }

    #[test]
    fn pairing_preserves_edit_identity_and_never_crosses_sections() {
        let rows = [
            ("X", 2),
            ("Y", 2),
            ("Lines", 0),
            ("Length", 2),
            ("Thickness", 2),
            ("Gap", 2),
        ]
        .into_iter()
        .map(|(label, kind)| FieldRow {
            key: label.into(),
            label: label.into(),
            selection: "document:layer".into(),
            kind,
            ..Default::default()
        })
        .collect();
        let groups = inspector_groups(rows);
        assert_eq!(groups.len(), 4);
        assert!(groups[0].paired);
        assert_eq!(groups[0].second.key, "Y");
        assert_eq!(groups[0].second.selection, "document:layer");
        assert!(!groups[1].paired);
        assert!(groups[2].paired);
        assert_eq!(groups[2].second.key, "Thickness");
        assert!(!groups[3].paired);
    }
}
