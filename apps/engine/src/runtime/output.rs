#[cfg(windows)]
mod handoff;
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ChangeKind {
    Settings,
    Theme,
    Startup,
    Import,
    Restore,
}

impl ChangeKind {
    fn affects_output(self) -> bool {
        self != Self::Theme
    }
}

pub(super) fn apply_settings(candidate: &mut AppState, settings: Settings) -> ChangeKind {
    candidate.settings.theme = settings.theme;
    if candidate.settings == settings {
        return ChangeKind::Theme;
    }
    candidate.settings = settings;
    ChangeKind::Settings
}

enum Phase {
    Prepare,
    #[cfg(windows)]
    Activate(u64),
    #[cfg(windows)]
    Blank(u64),
    Persist,
    #[cfg(windows)]
    Rollback {
        generation: u64,
        error: String,
        respond: bool,
    },
}
#[cfg(windows)]
struct PreparedFrame {
    key: render::Key,
    origin: [i32; 2],
    visible: bool,
    raster: Arc<crosshair_renderer::Raster>,
    generation: u64,
}

pub(super) struct Change {
    before: AppState,
    candidate: AppState,
    focus: Focus,
    history: Option<History>,
    kind: ChangeKind,
    context: Pending,
    phase: Phase,
    #[cfg(windows)]
    frame: Option<PreparedFrame>,
    old_hidden: bool,
    #[cfg(windows)]
    deadline: Instant,
}

impl Change {
    #[cfg(windows)]
    fn preparing_widget(&self) -> bool {
        self.before.settings.output_mode == OutputMode::Desktop
            && self.candidate.settings.output_mode == OutputMode::GameBar
    }

    pub(super) fn update_focus(&mut self, foreground: Option<&ForegroundApp>) -> bool {
        let focus = Focus::resolve(&self.candidate.settings, foreground);
        std::mem::replace(&mut self.focus, focus) != focus
    }
}

impl Runtime {
    pub(super) fn begin_change(
        &mut self,
        mut candidate: AppState,
        context: Pending,
        kind: ChangeKind,
    ) -> Result<()> {
        ensure!(
            self.change.is_none(),
            "A settings operation is already running"
        );
        ensure!(
            self.app.history.editing().is_none(),
            "Finish the current edit before changing settings"
        );
        candidate.revision = candidate.revision.max(
            self.app
                .state
                .revision
                .checked_add(1)
                .ok_or(HistoryError::RevisionExhausted)?,
        );
        if kind == ChangeKind::Restore {
            for preset in &mut candidate.presets {
                if let Some(live) = self.app.state.preset(preset.id) {
                    if live.name == preset.name
                        && live.favorite == preset.favorite
                        && live.layers == preset.layers
                    {
                        preset.revision = live.revision;
                        preset.modified_order = live.modified_order;
                    } else {
                        preset.revision = preset
                            .revision
                            .max(live.revision)
                            .checked_add(1)
                            .ok_or(HistoryError::RevisionExhausted)?;
                        preset.modified_order = candidate.revision;
                    }
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            candidate.settings.output_mode = OutputMode::Desktop;
        }
        validate_state(&candidate)?;
        if candidate.settings.allow_prereleases != self.app.state.settings.allow_prereleases {
            self.updates.ensure_idle()?;
        }
        let history = match kind {
            ChangeKind::Settings
                if candidate.settings.app_profiles == self.app.state.settings.app_profiles =>
            {
                None
            }
            ChangeKind::Theme | ChangeKind::Startup => None,
            ChangeKind::Import | ChangeKind::Settings => {
                let mut history = self.app.history.clone();
                history.record(&self.app.state, &candidate)?;
                Some(history)
            }
            ChangeKind::Restore => Some(History::default()),
        };

        #[cfg(windows)]
        if candidate.settings.output_mode == OutputMode::GameBar
            && candidate.settings.output_mode != self.app.state.settings.output_mode
        {
            self.ensure_widget()?;
            if let Some(hint) = self.app.status.widget.setup_hint() {
                anyhow::bail!(hint);
            }
        }
        // A theme still needs a durable commit, but it never changes the live overlay.
        let focus = if !kind.affects_output() {
            self.app.focus
        } else {
            let focus = foreground::resolve(&candidate.settings, &mut self.foreground)?;
            // Installing the Windows hook may have restored the live filter too.
            #[cfg(windows)]
            if self.app.status.app_filter_unavailable && self.foreground.is_some() {
                foreground::restore(&mut self.app, &mut self.foreground);
                self.app.changed(None, false);
            }
            self.app.reset_input();
            self.sync_animation();
            focus
        };
        self.change = Some(Change {
            before: self.app.state.clone(),
            candidate,
            focus,
            history,
            kind,
            context,
            phase: Phase::Prepare,
            #[cfg(windows)]
            frame: None,
            old_hidden: false,
            #[cfg(windows)]
            deadline: Instant::now() + std::time::Duration::from_secs(15),
        });
        #[cfg(windows)]
        self.dispatcher.set(OUTPUT_TIMER, 15_000);
        Ok(())
    }

    pub(super) fn changing_output(&self) -> bool {
        self.change
            .as_ref()
            .is_some_and(|change| change.kind.affects_output())
    }

    #[cfg(windows)]
    pub(super) fn preparing_widget(&self) -> bool {
        self.change.as_ref().is_some_and(Change::preparing_widget)
    }

    pub(super) fn previous_output_hidden(&self) -> bool {
        self.change.as_ref().is_some_and(|change| change.old_hidden)
    }

    pub(super) fn change_needs(&self, key: render::Key) -> bool {
        self.change.as_ref().is_some_and(|change| {
            self.app
                .frame_of(&change.candidate, change.focus)
                .is_some_and(|(wanted, _)| wanted == key)
        })
    }

    pub(super) fn advance_change(&mut self) {
        let Some(mut change) = self.change.take() else {
            return;
        };
        #[cfg(windows)]
        if let Phase::Rollback {
            generation,
            ref error,
            respond,
        } = change.phase
        {
            if self.widget_blank(generation) {
                let error = error.clone();
                self.finish_cancel(change, &error, respond);
            } else {
                self.change = Some(change);
            }
            return;
        }
        let result = self.advance(&mut change);
        let persisting = matches!(change.phase, Phase::Persist);
        self.change = Some(change);
        if let Err(error) = result {
            if persisting {
                self.app.status.render_error = Some(format!("{error:#}"));
            } else {
                self.cancel_change(&format!("{error:#}"), true);
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn advance(&mut self, change: &mut Change) -> Result<()> {
        if matches!(change.phase, Phase::Persist) {
            return Ok(());
        }
        merge_input(&mut change.before, &self.app.state, &mut change.candidate);
        self.persist_change(change)
    }
    fn persist_change(&mut self, change: &mut Change) -> Result<()> {
        let mut context = change.context.clone();
        let reconcile_startup = matches!(change.kind, ChangeKind::Startup | ChangeKind::Restore)
            || change.candidate.settings.launch_at_login != change.before.settings.launch_at_login;
        context.after = After::Commit { reconcile_startup };
        change.candidate.revision = change.candidate.revision.max(
            self.app
                .state
                .revision
                .checked_add(1)
                .ok_or(HistoryError::RevisionExhausted)?,
        );
        self.queue(
            Job::CommitState {
                state: Box::new(change.candidate.clone()),
                restore: change.kind == ChangeKind::Restore,
                reconcile_startup,
            },
            context,
        )?;
        change.phase = Phase::Persist;
        #[cfg(windows)]
        self.dispatcher.cancel(OUTPUT_TIMER);
        Ok(())
    }

    pub(super) fn finish_change(&mut self, state: AppState) -> Result<()> {
        let mut change = self
            .change
            .take()
            .ok_or_else(|| anyhow::anyhow!("The settings operation was cancelled"))?;
        let saved = state.revision;
        merge_input(&mut change.before, &self.app.state, &mut change.candidate);
        let mut state = change.candidate;
        state.revision = state.revision.max(
            self.app
                .state
                .revision
                .checked_add(1)
                .ok_or(HistoryError::RevisionExhausted)?,
        );
        self.app.replace_state(state);
        if !change.kind.affects_output() {
            self.app.saved(saved);
            return Ok(());
        }
        foreground::restore(&mut self.app, &mut self.foreground);
        if change.before.settings.allow_prereleases != self.app.state.settings.allow_prereleases {
            self.app.publish_update(self.updates.reset_offer());
        }
        if let Some(history) = change.history {
            self.app.history = history;
        }
        if !self.app.clients.values().any(|client| client.subscribed) {
            self.app.history.clear();
        }
        self.app.reset_input();
        if change.kind == ChangeKind::Restore {
            self.app.edit_owner = None;
        }
        self.app.status.recovery_required = false;
        self.app.status.render_error = None;
        #[cfg(windows)]
        if change.before.settings.output_mode != self.app.state.settings.output_mode {
            self.game_bar.clear_required = None;
        }
        self.app.saved(saved);
        self.frozen = false;
        #[cfg(windows)]
        {
            self.game_bar.center = true;
        }
        Ok(())
    }

    pub(super) fn cancel_change(&mut self, error: &str, respond: bool) {
        let Some(change) = self.change.take() else {
            return;
        };
        #[cfg(windows)]
        let mut change = change;
        #[cfg(windows)]
        {
            self.dispatcher.cancel(OUTPUT_TIMER);
            if matches!(change.phase, Phase::Rollback { .. }) {
                if let Phase::Rollback {
                    generation,
                    error,
                    respond,
                } = &change.phase
                {
                    let error = error.clone();
                    let respond = *respond;
                    self.game_bar.clear_required = Some(*generation);
                    if let Some(widget) = &self.game_bar.widget {
                        widget.disconnect();
                    }
                    self.finish_cancel(change, &error, respond);
                }
                return;
            }
            if change.candidate.settings.output_mode == OutputMode::GameBar
                && change.before.settings.output_mode != change.candidate.settings.output_mode
                && let Some(widget) = &self.game_bar.widget
            {
                let generation = widget.present(None, [0, 0], false);
                if change.old_hidden && !self.widget_blank(generation) {
                    change.phase = Phase::Rollback {
                        generation,
                        error: error.into(),
                        respond,
                    };
                    change.deadline = Instant::now() + std::time::Duration::from_secs(3);
                    self.change = Some(change);
                    self.dispatcher.set(OUTPUT_TIMER, 3_000);
                    return;
                }
            }
        }
        self.finish_cancel(change, error, respond);
    }

    fn finish_cancel(&mut self, change: Change, error: &str, respond: bool) {
        #[cfg(windows)]
        self.dispatcher.cancel(OUTPUT_TIMER);
        if change.kind.affects_output() {
            foreground::restore(&mut self.app, &mut self.foreground);
            if change.before.settings.output_mode == OutputMode::GameBar {
                self.overlay.hide();
                self.last_image = None;
            }
            #[cfg(windows)]
            {
                self.game_bar.center = true;
            }
            self.app.status.render_error = Some(error.into());
        }
        self.frozen = false;
        if respond && let Some(owner) = change.context.owner {
            self.respond(
                owner,
                change.context.request,
                Err(commands::service_error(anyhow::anyhow!(error.to_owned()))),
            );
        }
        self.app.changed(None, false);
        self.refresh();
    }

    pub(super) fn change_owner_disconnected(&mut self, owner: Id) {
        if self.change.as_ref().is_some_and(|change| {
            change.context.owner == Some(owner) && !matches!(change.phase, Phase::Persist)
        }) {
            self.cancel_change(
                "The editor disconnected before its settings were applied",
                false,
            );
        }
    }
}
fn merge_input(before: &mut AppState, live: &AppState, candidate: &mut AppState) {
    if live.base_visible != before.base_visible {
        candidate.base_visible = live.base_visible;
        before.base_visible = live.base_visible;
    }
    if live.active_profile != before.active_profile {
        if candidate
            .profiles
            .iter()
            .any(|p| p.id == live.active_profile)
        {
            candidate.active_profile = live.active_profile;
        }
        before.active_profile = live.active_profile;
    }
    for profile in &mut candidate.profiles {
        if let (Some(old), Some(now)) = (
            before.profiles.iter_mut().find(|p| p.id == profile.id),
            live.profiles.iter().find(|p| p.id == profile.id),
        ) && old.selected_preset != now.selected_preset
        {
            if candidate
                .presets
                .iter()
                .any(|p| p.id == now.selected_preset)
            {
                profile.selected_preset = now.selected_preset;
            }
            old.selected_preset = now.selected_preset;
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    use super::handoff::*;
    use super::*;

    #[test]
    fn theme_changes_keep_the_current_animation_and_input_active() {
        let mut candidate = AppState::default();
        let mut settings = candidate.settings.clone();
        settings.theme = AppTheme::OhneB;
        assert!(!apply_settings(&mut candidate, settings.clone()).affects_output());
        assert_eq!(candidate.settings, settings);

        settings.theme = AppTheme::Oled;
        settings.output_mode = OutputMode::GameBar;
        assert!(apply_settings(&mut candidate, settings.clone()).affects_output());
        assert_eq!(candidate.settings, settings);
    }

    #[test]
    #[cfg(windows)]
    fn handoff_tracks_candidate_focus_and_blanks_only_the_source_widget() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = App::open(&Store::open(directory.path())?, true)?;
        let mut candidate = app.state.clone();
        candidate.settings.output_mode = OutputMode::GameBar;
        candidate.settings.app_filter = AppFilter {
            mode: AppFilterMode::Only,
            apps: vec!["game.exe".into()],
            ..Default::default()
        };
        let mut change = Change {
            before: app.state.clone(),
            candidate,
            focus: Focus {
                hidden: true,
                profile: None,
            },
            history: None,
            kind: ChangeKind::Settings,
            context: Pending::internal(After::Ignore, 0),
            phase: Phase::Prepare,
            #[cfg(windows)]
            frame: None,
            old_hidden: false,
            #[cfg(windows)]
            deadline: Instant::now(),
        };
        assert!(change.preparing_widget());
        let game = ForegroundApp::from_windows_path("game.exe".as_ref());
        assert!(!app.update_focus(game.as_ref(), false));
        assert!(change.update_focus(game.as_ref()));
        assert!(app.visible_in(&change.candidate, change.focus));
        assert!(change.update_focus(None));
        assert!(!app.visible_in(&change.candidate, change.focus));
        assert!(app.status().visible);

        // In the other direction a still-visible Game Bar source may be blanked
        // before the Desktop raster is ready. Cancelling leaves the live gate intact.
        std::mem::swap(&mut change.before, &mut change.candidate);
        assert!(!change.preparing_widget());
        app.replace_state(change.before.clone());
        app.update_focus(None, false);
        drop(change);
        assert!(!app.status().visible);
        Ok(())
    }
    #[test]
    #[cfg(windows)]
    fn queued_timers_cannot_cancel_a_durable_commit_or_a_newer_preparation() {
        let now = Instant::now();
        assert!(
            timeout_remaining(
                &Phase::Persist,
                now,
                now + std::time::Duration::from_secs(30)
            )
            .is_none()
        );
        assert_eq!(
            timeout_remaining(
                &Phase::Prepare,
                now + std::time::Duration::from_secs(15),
                now
            ),
            Some(std::time::Duration::from_secs(15))
        );
        assert_eq!(
            timeout_remaining(&Phase::Prepare, now, now),
            Some(std::time::Duration::ZERO)
        );
    }
    #[test]
    #[cfg(windows)]
    fn a_handoff_requires_the_exact_prepared_and_presented_generations() {
        let mut status = widget::Status {
            generation: 9,
            prepared: true,
            presented: false,
            widget: WidgetStatus {
                connected: true,
                pinned: true,
                click_through: true,
                positioned: true,
                visible: true,
                ..Default::default()
            },
        };
        assert!(ready(&status, 9, false));
        assert!(!ready(&status, 8, false));
        assert!(!ready(&status, 9, true));
        status.generation = 10;
        status.presented = true;
        assert!(ready(&status, 10, true));
        status.widget.positioned = false;
        assert!(!ready(&status, 10, true));
        status.widget.positioned = true;
        status.widget.click_through = false;
        assert!(!ready(&status, 10, true));
        status.presented = false;
        status.prepared = false;
        assert!(blank(&status, 10));
        status.widget.connected = false;
        assert!(!blank(&status, 10));
    }
    #[test]
    fn input_during_preparation_survives_without_overwriting_restored_selection() {
        let mut before = AppState::default();
        let original = before.clone();
        let mut restored = before.clone();
        restored.profiles[0].selected_preset = restored.presets[1].id;
        merge_input(&mut before, &original, &mut restored);
        assert_eq!(restored.profiles[0].selected_preset, restored.presets[1].id);
        let mut live = before.clone();
        live.profiles[0].selected_preset = live.presets[2].id;
        live.base_visible = false;
        merge_input(&mut before, &live, &mut restored);
        assert_eq!(restored.profiles[0].selected_preset, live.presets[2].id);
        assert!(!restored.base_visible);
        merge_input(&mut before, &original, &mut restored);
        assert_eq!(
            restored.profiles[0].selected_preset,
            original.profiles[0].selected_preset
        );
        assert!(restored.base_visible);
    }
}
