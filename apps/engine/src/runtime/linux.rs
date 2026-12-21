pub(super) mod foreground;

use super::*;
use crate::lifecycle::session;
use crate::overlay::{Monitor, linux::Event as DisplayEvent};
use std::{cell::RefCell, path::Path, sync::mpsc::RecvTimeoutError};

// No periodic wakeups. The owner waits for a worker event or the first live deadline.
#[derive(Default)]
pub(super) struct Dispatcher(RefCell<BTreeMap<usize, Instant>>);

impl Dispatcher {
    pub(super) fn set(&self, id: usize, ms: u32) {
        self.0
            .borrow_mut()
            .insert(id, Instant::now() + Duration::from_millis(ms.into()));
    }
    pub(super) fn cancel(&self, id: usize) {
        self.0.borrow_mut().remove(&id);
    }
    fn next(&self) -> Option<(usize, Instant)> {
        self.0
            .borrow()
            .iter()
            .min_by_key(|(_, at)| *at)
            .map(|(&id, &at)| (id, at))
    }
}
pub(super) fn open_directory(_: &Dispatcher, root: &Path) -> Result<Reply> {
    let mut child = std::process::Command::new("xdg-open").arg(root).spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(Reply::Ack {
        document_revision: None,
    })
}

pub(super) fn initialize(
    options: &Options,
    wake: &Wake,
) -> Result<(
    Dispatcher,
    DesktopOverlay,
    Option<input::Registration>,
    Vec<Monitor>,
)> {
    let session_wake = wake.clone();
    std::thread::Builder::new()
        .name("login session".into())
        .spawn(move || {
            // A compositor can run without logind. Such sessions still support
            // normal overlay and editor use, but cannot authorize game controls.
            let _ = session::monitor(|event| session_wake.complete(Event::Session(event)));
        })?;
    let display = wake.clone();
    let (overlay, monitors) =
        DesktopOverlay::start(move |event| display.complete(Event::Display(event)))?;
    let input = if options.no_input {
        None
    } else {
        let wake = wake.clone();
        Some(input::Registration::start(move |epoch, event| {
            wake.complete(Event::Input(epoch, event))
        })?)
    };
    Ok((Dispatcher::default(), overlay, input, monitors))
}

pub(super) fn dispatch(runtime: &mut Runtime) -> Result<()> {
    while !runtime.stopped {
        let now = Instant::now();
        if runtime.next_gamepad_poll.is_some_and(|at| at <= now) && runtime.poll_gamepads() {
            runtime.refresh();
        }
        let timer = runtime.dispatcher.next();
        if let Some((id, at)) = timer
            && at <= now
        {
            runtime.timer(id);
            continue;
        }
        let deadline = timer
            .map(|(_, at)| at)
            .into_iter()
            .chain(runtime.next_gamepad_poll)
            .min();
        let event = if let Some(at) = deadline {
            match runtime
                .events
                .recv_timeout(at.saturating_duration_since(Instant::now()))
            {
                Ok(event) => event,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            runtime.events.recv()?
        };
        runtime.event(event);
    }
    Ok(())
}

impl Runtime {
    pub(super) fn session_event(&mut self, event: session::Event) {
        match event {
            session::Event::Suspended(suspended) => {
                self.suspended = suspended;
                self.app.reset_input();
                self.refresh();
            }
            session::Event::Shutdown => {
                let _ = self.save(None, SaveNext::Quit { tray: false });
            }
        }
    }

    pub(super) fn set_monitors(&mut self, monitors: Vec<Monitor>) {
        self.app.reset_input();
        self.failed_render.clear();
        self.last_image = None;
        self.app.status.monitors = monitors
            .into_iter()
            .map(|m| DisplayInfo {
                id: m.id,
                name: m.name,
                bounds: m.bounds,
                primary: m.primary,
            })
            .collect();
    }
    pub(super) fn display_event(&mut self, event: DisplayEvent) {
        match event {
            DisplayEvent::Displays(monitors) => self.set_monitors(monitors),
            DisplayEvent::Focus(identity) => {
                let Some(focus) = &mut self.foreground else {
                    return;
                };
                let restored = focus.unavailable;
                focus.identity = identity;
                focus.unavailable = false;
                let id = focus.identity.as_deref();
                self.app.status.app_filter_unavailable = false;
                let changed = self.app.update_app_filter(id);
                let candidate = self
                    .change
                    .as_mut()
                    .is_some_and(|c| c.update_app_filter(id));
                if !changed && !candidate && !restored {
                    return;
                }
            }
            DisplayEvent::FocusUnavailable => {
                let Some(focus) = &mut self.foreground else {
                    return;
                };
                focus.identity = None;
                focus.unavailable = true;
                self.app.update_app_filter(None);
                if let Some(change) = &mut self.change {
                    change.update_app_filter(None);
                }
                self.app.status.app_filter_unavailable = true;
            }
            DisplayEvent::Error(error) => {
                self.overlay.error =
                    Some(format!("Overlay stopped. Restart Crosshair-RS. {error}"));
                self.last_image = None;
            }
        }
        self.refresh();
        self.app.changed(None, false);
    }

    pub(super) fn release_game_controls(&mut self) {
        self.app.reset_input();
        self.app.input.clear_keyboard_mouse();
    }

    pub(super) fn linux_input(&mut self, epoch: u64, change: input::Change) {
        if !self
            .input
            .as_mut()
            .is_some_and(|reader| reader.accepts(epoch, &change))
        {
            return;
        }
        match change {
            input::Change::Edge(event) => {
                if !self.input_event(event) {
                    return;
                }
            }
            input::Change::Removed(id) => {
                self.app.remove_input_device(InputSource::KeyboardMouse, id);
            }
            input::Change::AlreadyHeld(event) => {
                self.app.input.observe_suspended(event);
                return;
            }
            input::Change::Connected => {
                if !self.app.status.game_input {
                    self.app.status.game_input = true;
                    self.app.status.game_input_error = None;
                    self.app.changed(None, false);
                }
            }
            input::Change::Error(error) => {
                if let Some(input) = &mut self.input {
                    let _ = input.enable(false);
                }
                self.release_game_controls();
                self.app.status.game_input = false;
                self.app.status.game_input_error = Some(error.into());
                self.refresh();
                self.app.changed(None, false);
                return;
            }
        }
        self.refresh();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_has_no_wakeups_and_rearming_replaces_deadline() {
        let timers = Dispatcher::default();
        assert_eq!(timers.next(), None);
        timers.set(SAVE_TIMER, 1000);
        timers.set(ANIMATION_TIMER, 1);
        assert_eq!(timers.next().unwrap().0, ANIMATION_TIMER);
        timers.set(ANIMATION_TIMER, 5000);
        assert_eq!(timers.next().unwrap().0, SAVE_TIMER);
        timers.cancel(SAVE_TIMER);
        timers.cancel(ANIMATION_TIMER);
        assert_eq!(timers.next(), None);
    }
}
