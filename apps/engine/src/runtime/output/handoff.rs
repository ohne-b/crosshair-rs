use super::*;
use ::windows::Win32::UI::WindowsAndMessaging::SetTimer;
impl Runtime {
    pub(super) fn advance(&mut self, change: &mut Change) -> Result<()> {
        merge_input(&mut change.before, &self.app.state, &mut change.candidate);
        if matches!(change.phase, Phase::Persist) {
            return self.present_committing(change);
        }
        if change.before.settings.output_mode == change.candidate.settings.output_mode {
            return self.persist_change(change);
        }
        ensure!(
            !self.suspended,
            "Unlock or wake Windows before changing output"
        );
        let (key, center) = self
            .app
            .frame_of(&change.candidate)
            .ok_or_else(|| anyhow::anyhow!("No display is available for the selected output"))?;
        let visible = self
            .app
            .visible_in(&change.candidate, change.app_filter_hidden);
        let Some(raster) = self.cache.get(key) else {
            // A new preset can still be rendering when focus invalidates an activation.
            if !visible && matches!(change.phase, Phase::Activate(_)) {
                self.game_bar
                    .widget
                    .as_ref()
                    .unwrap()
                    .present(None, [0, 0], false);
                change.frame = None;
                change.phase = Phase::Prepare;
            }
            ensure!(
                !self.failed_render.contains(&key),
                "The destination crosshair could not be rendered"
            );
            if self.rendering != Some(key) {
                let preset = self
                    .app
                    .render_preset(&change.candidate, key.preset)
                    .ok_or(HistoryError::Missing)?;
                self.render.submit(render::Job {
                    key,
                    frame: None,
                    preset: preset.clone(),
                    assets: change.candidate.assets.clone(),
                });
                self.rendering = Some(key);
            }
            return Ok(());
        };
        let origin = [center[0] + raster.origin[0], center[1] + raster.origin[1]];
        let changed = change.frame.as_ref().is_none_or(|frame| {
            frame.key != key || frame.origin != origin || frame.visible != visible
        });
        if changed {
            change.phase = Phase::Prepare;
            let generation = if change.candidate.settings.output_mode == OutputMode::GameBar {
                self.game_bar
                    .widget
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("Game Bar output is unavailable"))?
                    .prepare(raster.clone(), origin)
            } else {
                self.overlay
                    .prepare_at([raster.width, raster.height], &raster.pixels, origin)?;
                0
            };
            change.frame = Some(PreparedFrame {
                key,
                origin,
                visible,
                raster,
                generation,
            });
        }
        let frame = change
            .frame
            .as_ref()
            .expect("destination frame was prepared");
        match change.candidate.settings.output_mode {
            OutputMode::GameBar => {
                let status = &self.game_bar.status;
                match change.phase {
                    Phase::Prepare if ready(status, frame.generation, false) => {
                        self.overlay.hide();
                        self.last_image = None;
                        change.old_hidden = true;
                        if frame.visible {
                            let generation = self.game_bar.widget.as_ref().unwrap().present(
                                Some(frame.raster.clone()),
                                frame.origin,
                                false,
                            );
                            change.phase = Phase::Activate(generation);
                        } else {
                            self.persist_change(change)?;
                        }
                    }
                    Phase::Activate(generation) if ready(status, generation, true) => {
                        self.persist_change(change)?
                    }
                    _ => {}
                }
            }
            OutputMode::Desktop => match change.phase {
                Phase::Prepare => {
                    let generation = self
                        .game_bar
                        .widget
                        .as_ref()
                        .map_or(0, |widget| widget.present(None, [0, 0], false));
                    change.old_hidden = true;
                    change.phase = Phase::Blank(generation);
                    if self.widget_blank(generation) {
                        self.activate_desktop(change)?;
                    }
                }
                Phase::Blank(generation) if self.widget_blank(generation) => {
                    self.activate_desktop(change)?
                }
                _ => {}
            },
        }
        Ok(())
    }

    fn activate_desktop(&mut self, change: &mut Change) -> Result<()> {
        let frame = change.frame.as_ref().expect("desktop frame was prepared");
        if frame.visible {
            self.overlay.show();
            self.last_image = Some((frame.raster.clone(), frame.origin));
        }
        self.persist_change(change)
    }

    fn present_committing(&mut self, change: &Change) -> Result<()> {
        if !change.old_hidden {
            return Ok(());
        }
        if self.suspended
            || !self
                .app
                .visible_in(&change.candidate, change.app_filter_hidden)
        {
            self.hide();
            return Ok(());
        }
        let Some((key, center)) = self.app.frame_of(&change.candidate) else {
            self.hide();
            return Ok(());
        };
        let Some(raster) = self.cache.get(key) else {
            if self.rendering != Some(key) && !self.failed_render.contains(&key) {
                let preset = self
                    .app
                    .render_preset(&change.candidate, key.preset)
                    .ok_or(HistoryError::Missing)?;
                self.render.submit(render::Job {
                    key,
                    frame: None,
                    preset: preset.clone(),
                    assets: change.candidate.assets.clone(),
                });
                self.rendering = Some(key);
            }
            return Ok(());
        };
        let origin = [center[0] + raster.origin[0], center[1] + raster.origin[1]];
        if change.candidate.settings.output_mode == OutputMode::GameBar {
            if let Some(widget) = &self.game_bar.widget {
                widget.present(Some(raster), origin, false);
            }
        } else if self
            .last_image
            .as_ref()
            .is_none_or(|(old, position)| !Arc::ptr_eq(old, &raster) || *position != origin)
        {
            self.overlay
                .present_at([raster.width, raster.height], &raster.pixels, origin)?;
            self.last_image = Some((raster, origin));
        }
        Ok(())
    }

    pub(in crate::runtime) fn invalidate_output_geometry(&mut self) {
        if let Some(change) = &mut self.change
            && !matches!(change.phase, Phase::Persist | Phase::Rollback { .. })
        {
            change.frame = None;
        }
    }

    pub(in crate::runtime) fn output_timeout(&mut self) {
        let Some(change) = &self.change else {
            return;
        };
        let Some(remaining) = timeout_remaining(&change.phase, change.deadline, Instant::now())
        else {
            return;
        };
        if !remaining.is_zero() {
            unsafe {
                SetTimer(
                    Some(self.dispatcher.0),
                    OUTPUT_TIMER,
                    remaining.as_millis().clamp(1, 15_000) as u32,
                    None,
                );
            }
            return;
        }
        if let Phase::Blank(generation) | Phase::Rollback { generation, .. } = change.phase
            && self.widget_blank(generation)
        {
            self.refresh();
            return;
        }
        let message = match change.candidate.settings.output_mode {
            OutputMode::Desktop => "Reopen the Game Bar widget so it can clear its crosshair before switching to Desktop",
            OutputMode::GameBar => self.app.status.widget.setup_hint().unwrap_or(
                "Game Bar could not present the crosshair. Check the widget's position on the selected monitor and its opacity",
            ),
        };
        self.cancel_change(message, true);
        self.refresh();
    }

    pub(super) fn widget_blank(&self, generation: u64) -> bool {
        blank(&self.game_bar.status, generation)
            || self.game_bar.widget.as_ref().is_none_or(Widget::host_gone)
    }

    pub(in crate::runtime) fn acknowledge_widget_blank(&mut self) {
        if self
            .game_bar
            .clear_required
            .is_some_and(|generation| self.widget_blank(generation))
        {
            self.game_bar.clear_required = None;
        }
    }
}

pub(super) fn ready(status: &widget::Status, generation: u64, presented: bool) -> bool {
    status.generation == generation
        && status.prepared
        && status.presented == presented
        && status.widget.connected
        && status.widget.pinned
        && status.widget.click_through
        && status.widget.positioned
        && (!presented || status.widget.visible)
}

pub(super) fn blank(status: &widget::Status, generation: u64) -> bool {
    status.widget.connected
        && status.generation == generation
        && !status.presented
        && !status.prepared
}

pub(super) fn timeout_remaining(
    phase: &Phase,
    deadline: Instant,
    now: Instant,
) -> Option<std::time::Duration> {
    if matches!(phase, Phase::Persist) {
        None
    } else {
        Some(deadline.saturating_duration_since(now))
    }
}
