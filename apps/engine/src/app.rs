use crate::Instant;
use std::{collections::BTreeMap, time::Duration};

use anyhow::Result;
use crosshair_core::{protocol::*, *};

use crate::{ipc::Client, overlay::render::Key, storage::Store};

pub struct Connection {
    pub client: Client,
    pub subscribed: bool,
    pub snapshot: Option<(Id, Vec<u8>, Instant)>,
}

#[cfg(target_os = "linux")]
pub(crate) const EDITOR_INPUT: u64 = u64::MAX;

/// Cached separately for the live settings and any pending output change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Focus {
    pub hidden: bool,
    pub profile: Option<Id>,
}

impl Focus {
    pub fn resolve(settings: &Settings, identity: Option<&str>) -> Self {
        Self {
            hidden: !settings.app_filter.allows(identity),
            profile: identity.and_then(|app| settings.assigned_profile(app)),
        }
    }

    pub fn profile_id(self, state: &AppState) -> Id {
        self.profile.unwrap_or(state.active_profile)
    }
}

pub struct App {
    pub focus: Focus,
    pub state: AppState,
    pub history: History,
    pub input: InputState,
    pub open_editor_requested: bool,
    pub animation_events: Vec<AnimationEvent>,
    pub playback_epoch: u64,
    pub browse_preset: Option<Preset>,
    pub status: EngineStatus,
    pub clients: BTreeMap<Id, Connection>,
    pub edit_owner: Option<Id>,
    pub capture_owner: Option<(Id, Id)>,
    pub started: Instant,
    pub dirty_since: Option<Instant>,
    pub save_at: Option<Instant>,
}

impl App {
    pub fn open(store: &Store, restore_visibility: bool) -> Result<Self> {
        let loaded = store.load();
        let error = loaded.as_ref().err().map(|error| format!("{error:#}"));
        let mut state = loaded.unwrap_or_default();
        if error.is_none() && crate::storage::prune_asset_index(&mut state, &Default::default()) {
            state.revision = state
                .revision
                .checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("Settings revision exhausted"))?;
        }
        if !restore_visibility {
            state.base_visible = state.settings.show_on_launch;
        }
        let status = EngineStatus {
            recovery_required: error.is_some(),
            save_error: error,
            ..Default::default()
        };
        Ok(Self {
            focus: Focus::resolve(&state.settings, None),
            state,
            history: History::default(),
            input: InputState::default(),
            open_editor_requested: false,
            animation_events: Vec::new(),
            playback_epoch: 0,
            browse_preset: None,
            status,
            clients: BTreeMap::new(),
            edit_owner: None,
            capture_owner: None,
            started: Instant::now(),
            dirty_since: None,
            save_at: None,
        })
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.started.elapsed().as_millis().min(u64::MAX as u128) as u64
    }

    pub fn status(&self) -> EngineStatus {
        EngineStatus {
            enabled: self.state.base_visible,
            active_profile: self.profile_id(),
            automatic_profile: self.focus.profile.is_some(),
            app_filter_hidden: self.focus.hidden,
            selected_preset: self
                .selected_preset_of(&self.state, self.focus)
                .map(|p| p.id),
            visible: !self.status.recovery_required && self.visible_in(&self.state, self.focus),
            can_undo: self.history.can_undo(),
            can_redo: self.history.can_redo(),
            ..self.status.clone()
        }
    }

    pub fn discord_style(&self) -> Option<DiscordStyle> {
        let settings = &self.state.settings;
        (!self.status.recovery_required && settings.discord_presence)
            .then_some(settings.discord_style)
    }

    pub fn dirty(&mut self) {
        let now = Instant::now();
        let first = *self.dirty_since.get_or_insert(now);
        self.save_at = Some((now + Duration::from_millis(300)).min(first + Duration::from_secs(2)));
        self.status.unsaved = true;
    }

    pub fn saved(&mut self, revision: u64) {
        self.status.unsaved = revision != self.state.revision;
        self.status.save_error = None;
        if !self.status.unsaved {
            self.dirty_since = None;
            self.save_at = None;
        } else if self.save_at.is_none() {
            self.dirty();
        }
    }

    pub fn save_failed(&mut self, message: String) {
        self.status.save_error = Some(message);
        self.status.unsaved = true;
        self.save_at = None;
    }

    pub fn changed(&mut self, document: Option<Id>, structure: bool) {
        self.status.revision = self.status.revision.saturating_add(1);
        self.broadcast(ServerMessage::Changed {
            revision: self.state.revision,
            document,
            structure,
            status: self.status(),
        });
    }

    pub fn publish_update(&mut self, status: UpdateStatus) {
        if status.revision > self.status.update.revision {
            self.status.update = status.clone();
            self.broadcast(ServerMessage::Update { status });
        }
    }

    pub fn broadcast(&self, message: ServerMessage) {
        for connection in self.clients.values().filter(|c| c.subscribed) {
            connection.client.send(message.clone());
        }
    }

    pub fn input(&mut self, event: InputEvent) -> bool {
        if self.status.recovery_required {
            return false;
        }
        let mouse_held = self.input.mouse_buttons_held();
        let presentation = self.resolved_presentation(&self.state, self.focus);
        let visible = self.state.base_visible;
        let profile = self.profile_id();
        let outcome = self
            .input
            .handle_for(event, self.elapsed_ms(), &mut self.state, profile);
        self.open_editor_requested |= outcome.open_editor;
        if visible != self.state.base_visible {
            self.reset_playback();
        }
        let animated = !outcome.animation_events.is_empty();
        self.animation_events.extend(outcome.animation_events);
        let browse_cleared = outcome.preset_selected && self.browse_preset.take().is_some();
        let presentation_changed =
            presentation != self.resolved_presentation(&self.state, self.focus);
        let captured = outcome.capture.is_some();
        if let Some(capture) = outcome.capture {
            self.captured(capture);
        }
        if outcome.state_changed {
            self.dirty();
        }
        if outcome.state_changed || presentation_changed || browse_cleared {
            self.changed(None, false);
        }
        captured
            || animated
            || outcome.state_changed
            || presentation_changed
            || browse_cleared
            || mouse_held != self.input.mouse_buttons_held()
    }

    pub fn remove_input_device(&mut self, source: InputSource, device: u64) -> bool {
        let before = self.resolved_presentation(&self.state, self.focus);
        let releases = self.input.remove_device(source, device);
        let animated = !releases.is_empty();
        self.animation_events.extend(releases);
        let changed = before != self.resolved_presentation(&self.state, self.focus);
        if changed {
            self.changed(None, false);
        }
        changed || animated
    }

    pub fn captured(&mut self, outcome: CaptureOutcome) {
        // The focused editor stops forwarding releases as soon as capture
        // ends, including timeout, cancellation and client disconnect.
        #[cfg(target_os = "linux")]
        self.input
            .remove_device(InputSource::KeyboardMouse, EDITOR_INPUT);
        let (chord, cancelled) = match outcome {
            CaptureOutcome::Captured(chord) => (Some(chord), false),
            CaptureOutcome::Cleared => (None, false),
            CaptureOutcome::Cancelled | CaptureOutcome::Expired => (None, true),
        };
        if let Some((owner, token)) = self.capture_owner.take()
            && let Some(owner) = self.clients.get(&owner)
        {
            owner.client.send(ServerMessage::Captured {
                token,
                chord,
                cancelled,
            });
        }
    }

    fn cancel_capture(&mut self) {
        if let Some(outcome) = self.input.cancel_capture() {
            self.captured(outcome);
        }
    }

    pub fn toggle_visibility(&mut self) {
        self.cancel_capture();
        self.input.toggle_visibility(&mut self.state);
        self.reset_playback();
    }

    pub fn reset_input(&mut self) {
        self.cancel_capture();
        self.input.reset();
        self.reset_playback();
    }

    pub fn reset_playback(&mut self) {
        self.playback_epoch = self.playback_epoch.wrapping_add(1);
        self.animation_events.clear();
    }

    pub fn disconnect(&mut self, id: Id) {
        self.clients.remove(&id);
        if self.capture_owner.is_some_and(|(owner, _)| owner == id) {
            self.cancel_capture();
            self.reset_playback();
        }
        if self.edit_owner == Some(id) {
            if let Err(error) = self.history.end(&self.state) {
                self.status.save_error = Some(error.to_string());
            }
            self.edit_owner = None;
        }
        if !self.clients.values().any(|c| c.subscribed) {
            self.history.clear();
        }
    }

    pub fn presentation(&self) -> Option<(Key, [i32; 2])> {
        if self.status.recovery_required || !self.visible_in(&self.state, self.focus) {
            return None;
        }
        self.frame_of(&self.state, self.focus)
    }

    pub fn profile_id(&self) -> Id {
        self.focus.profile_id(&self.state)
    }

    pub fn visible_in(&self, state: &AppState, focus: Focus) -> bool {
        if focus.hidden
            || (state.settings.hide_while_cursor_visible
                && self.status.cursor_visible == Some(true))
        {
            return false;
        }
        self.resolved_presentation(state, focus)
            .is_some_and(|p| p.visible)
    }

    pub fn set_focus(&mut self, focus: Focus, unavailable: bool) -> bool {
        if self.focus == focus && self.status.app_filter_unavailable == unavailable {
            return false;
        }
        if self.profile_id() != focus.profile_id(&self.state) {
            self.reset_input();
            self.browse_preset = None;
        }
        self.focus = focus;
        self.status.app_filter_unavailable = unavailable;
        true
    }

    pub fn update_focus(&mut self, identity: Option<&str>, unavailable: bool) -> bool {
        let focus = Focus::resolve(&self.state.settings, identity);
        if self.set_focus(focus, unavailable) {
            self.changed(None, false);
            return true;
        }
        false
    }

    pub fn selected_preset_of<'a>(
        &'a self,
        state: &'a AppState,
        focus: Focus,
    ) -> Option<&'a Preset> {
        self.render_preset(state, self.resolved_presentation(state, focus)?.preset)
    }

    fn resolved_presentation(&self, state: &AppState, focus: Focus) -> Option<Presentation> {
        let browse = self
            .browse_preset
            .as_ref()
            .filter(|_| self.same_selection(state, focus))
            .map(|p| p.id);
        self.input
            .presentation_for(state, focus.profile_id(state), browse)
    }

    pub fn render_preset<'a>(&'a self, state: &'a AppState, id: Id) -> Option<&'a Preset> {
        self.browse_preset
            .as_ref()
            .filter(|p| p.id == id && self.same_selection(state, self.focus))
            .or_else(|| state.preset(id))
    }

    fn same_selection(&self, state: &AppState, focus: Focus) -> bool {
        let id = self.profile_id();
        id == focus.profile_id(state)
            && self.state.profile(id).map(|p| p.selected_preset)
                == state.profile(id).map(|p| p.selected_preset)
    }

    pub fn replace_state(&mut self, next: AppState) {
        if input_configuration_changed(&self.state, &next, self.focus) {
            self.reset_input();
        }
        if !self.same_selection(&next, self.focus) {
            self.browse_preset = None;
            self.input.clear_preset_latch();
        }
        self.state = next;
    }

    pub fn frame_of(&self, state: &AppState, focus: Focus) -> Option<(Key, [i32; 2])> {
        let profile = state.profile(focus.profile_id(state))?;
        let preset = self.selected_preset_of(state, focus)?;
        let monitor = self
            .status
            .target_monitor(state.settings.monitor.as_deref())?;
        let [x, y] = monitor.center();
        let center = [
            x + profile.offset.x.round() as i32,
            y + profile.offset.y.round() as i32,
        ];
        Some((Key::new(preset, profile.scale), center))
    }
}

fn input_configuration_changed(before: &AppState, after: &AppState, focus: Focus) -> bool {
    let a = before.profile(focus.profile_id(before));
    let b = after.profile(focus.profile_id(after));
    before.settings.global_toggle != after.settings.global_toggle
        || before.settings.controller_toggle != after.settings.controller_toggle
        || before.settings.output_mode != after.settings.output_mode
        || before.settings.monitor != after.settings.monitor
        || a.map(|p| (p.id, p.scale, p.offset, &p.bindings, &p.actions))
            != b.map(|p| (p.id, p.scale, p.offset, &p.bindings, &p.actions))
}
