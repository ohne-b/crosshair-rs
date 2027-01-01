mod animation;
mod commands;
mod completion;
#[cfg(target_os = "linux")]
mod linux;
mod output;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux::{Dispatcher, dispatch, foreground, open_directory};
#[cfg(windows)]
use windows::{Dispatcher, dispatch, foreground, open_directory};

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver, SyncSender},
    },
    time::{Duration, Instant},
};

#[cfg(windows)]
use crate::lifecycle;
#[cfg(windows)]
use crate::overlay::{
    enumerate_monitors,
    widget::{self, Widget},
};
use crate::{
    app::{App, Connection, Focus},
    input, ipc,
    lifecycle::Options,
    overlay::{DesktopOverlay, render},
    storage::{Store, default_data_directory},
    tray,
    updates::{self, Updates},
    work::{self, Job, Work, WorkReply},
};
use anyhow::{Result, ensure};
use commands::{After, Pending, SaveNext};
use crosshair_core::{protocol::*, *};
use crosshair_platform::identity::{Identity, control_pipe_name};

const SAVE_TIMER: usize = 1;
const CAPTURE_TIMER: usize = 2;
const CLOSE_TIMER: usize = 3;
const CLOSE_TIMEOUT: Duration = Duration::from_secs(120);
#[cfg(windows)]
const OUTPUT_TIMER: usize = 4;
const ANIMATION_TIMER: usize = 5;

enum Event {
    Ipc(ipc::Event),
    #[cfg(windows)]
    Widget(widget::Status),
    #[cfg(target_os = "linux")]
    Display(crate::overlay::linux::Event),
    #[cfg(target_os = "linux")]
    Input(u64, input::Change),
    #[cfg(target_os = "linux")]
    Session(crate::lifecycle::session::Event),
    Update(UpdateStatus),
    Work(work::Completed),
    Render(render::Completed),
    Installed(Result<()>),
    Tray(tray::Action),
}

#[derive(Clone)]
struct Wake {
    sender: SyncSender<Event>,
    #[cfg(windows)]
    hwnd: usize,
}
impl Wake {
    fn send(&self, event: Event) -> bool {
        if self.sender.try_send(event).is_err() {
            return false;
        }
        #[cfg(windows)]
        return self.post();
        #[cfg(target_os = "linux")]
        true
    }
    fn complete(&self, event: Event) {
        if self.sender.send(event).is_ok() {
            #[cfg(windows)]
            self.post();
        }
    }
}

struct Runtime {
    // Disconnect before dropping any worker that may be posting a completion.
    events: Receiver<Event>,
    discord: crate::discord::Presence,
    app: App,
    root: PathBuf,
    dispatcher: Dispatcher,
    foreground: Option<foreground::Foreground>,
    #[cfg(windows)]
    cursor: Option<foreground::CursorWatch>,
    overlay: DesktopOverlay,
    input: Option<input::Registration>,
    gamepads: Option<input::gamepad::Gamepads>,
    next_gamepad_poll: Option<Instant>,
    gamepad_epoch: u64,
    tray: tray::Worker,
    server: ipc::Server,
    wake: Wake,
    options: Options,
    stopped: bool,
    frozen: bool,
    shutdown_pending: bool,
    suspended: bool,
    last_image: Option<(Arc<crosshair_renderer::Raster>, [i32; 2])>,
    capture_timer: bool,
    #[cfg(windows)]
    game_bar: windows::GameBar,
    updates: Updates,
    work: Work,
    pending: BTreeMap<u64, Pending>,
    next_ticket: u64,
    render: render::Worker,
    rendering: Option<render::Key>,
    failed_render: BTreeSet<render::Key>,
    cache: render::Cache,
    warm: Vec<render::Key>,
    warmed_profile: Option<(Id, Vec<render::Key>)>,
    editor_launch: Option<Instant>,
    close_request: Option<(SaveNext, Instant)>,
    change: Option<output::Change>,
    preview: Option<LivePreview>,
    preview_generation: u64,
    animation: animation::AnimationOutput,
}

struct LivePreview {
    owner: Id,
    key: render::Key,
    preset: Preset,
    raster: Arc<crosshair_renderer::Raster>,
}

pub fn run(options: Options) -> Result<()> {
    #[cfg(windows)]
    if options.configure_startup.is_some() {
        return lifecycle::configure_startup(&options);
    }
    let identity = Identity::current()?;
    if options.existing(&identity)? {
        return Ok(());
    }
    #[cfg(windows)]
    let _com = windows::initialize(&options)?;
    let root = options
        .test_data
        .clone()
        .map_or_else(default_data_directory, Ok)?;
    #[cfg(windows)]
    let widget_channel =
        crosshair_platform::desktop::current_installation()?.map(|app| app.channel);
    #[cfg(windows)]
    let registration = widget::installed(widget_channel);
    #[cfg(windows)]
    let recovery = updates::recover(&root)?;
    let store = Store::open(&root)?;
    #[cfg(target_os = "linux")]
    let recovery = updates::recover(store.root())?;
    let root = store.root().to_path_buf();
    let mut app = App::open(&store, options.restore_visibility || recovery.is_some())?;
    if let Some(recovery) = &recovery {
        app.state.base_visible = recovery.restart.visible;
    }
    if !app.status.recovery_required {
        #[cfg(windows)]
        if app.state.settings.output_mode == OutputMode::GameBar
            && widget_channel.is_some()
            && matches!(&registration, Ok(None))
        {
            app.state.settings.output_mode = OutputMode::Desktop;
            app.state.revision = app
                .state
                .revision
                .checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("Settings revision exhausted"))?;
        }
        #[cfg(target_os = "linux")]
        {
            app.state.settings.output_mode = OutputMode::Desktop;
        }
        match store.save(&app.state) {
            Ok(()) => {
                app.saved(app.state.revision);
                #[cfg(windows)]
                if let Some(recovery) = &recovery {
                    updates::acknowledge_recovery(&root, recovery)?;
                }
            }
            Err(error) => app.save_failed(format!("{error:#}")),
        }
    }
    #[cfg(windows)]
    let dispatcher = windows::create_dispatcher()?;
    #[cfg(windows)]
    let overlay = DesktopOverlay::new()?;
    #[cfg(windows)]
    let input = if options.no_input {
        None
    } else {
        Some(input::Registration::new(dispatcher.0)?)
    };
    let (sender, events) = mpsc::sync_channel(64);
    let wake = Wake {
        sender,
        #[cfg(windows)]
        hwnd: dispatcher.0.0 as usize,
    };
    #[cfg(target_os = "linux")]
    let (dispatcher, overlay, input, monitors) = linux::initialize(&options, &wake)?;
    let tray_wake = wake.clone();
    let tray = tray::Worker::start(move |action| {
        #[cfg(windows)]
        tray_wake.complete(Event::Tray(action));
        // StatusNotifier callbacks hold the same lock as Worker::update.
        #[cfg(target_os = "linux")]
        tray_wake.send(Event::Tray(action));
    })?;
    let update_wake = wake.clone();
    let updates = Updates::new(root.clone(), move |status| {
        update_wake.complete(Event::Update(status));
    })?;
    app.status.update = match &recovery {
        Some(recovery) => updates.report_recovery(recovery),
        None => updates.status(),
    };
    let work_wake = wake.clone();
    let work = Work::start(store, move |result| work_wake.complete(Event::Work(result)))?;
    let render_wake = wake.clone();
    let render = render::Worker::start(root.clone(), move |result| {
        render_wake.complete(Event::Render(result))
    })?;
    let control_wake = wake.clone();
    let server = ipc::Server::start(control_pipe_name(&options.scope)?, identity, move |event| {
        if matches!(event, ipc::Event::Disconnected(_)) {
            control_wake.complete(Event::Ipc(event));
            true
        } else {
            control_wake.send(Event::Ipc(event))
        }
    })?;
    let mut runtime = Runtime {
        discord: crate::discord::Presence::default(),
        app,
        root,
        dispatcher,
        foreground: None,
        #[cfg(windows)]
        cursor: None,
        overlay,
        input,
        gamepads: None,
        next_gamepad_poll: None,
        gamepad_epoch: 0,
        tray,
        server,
        events,
        wake,
        options,
        stopped: false,
        frozen: false,
        shutdown_pending: false,
        suspended: false,
        last_image: None,
        capture_timer: false,
        #[cfg(windows)]
        game_bar: windows::GameBar::new(widget_channel),
        updates,
        work,
        pending: BTreeMap::new(),
        next_ticket: 1,
        render,
        rendering: None,
        failed_render: BTreeSet::new(),
        cache: render::Cache::default(),
        warm: Vec::new(),
        warmed_profile: None,
        editor_launch: None,
        close_request: None,
        change: None,
        preview: None,
        preview_generation: 0,
        animation: animation::AnimationOutput::default(),
    };
    runtime.restore_visibility();
    if recovery.as_ref().is_some_and(|r| r.restart.reopen_editor) {
        runtime.open_editor()?;
    }
    #[cfg(windows)]
    if let Err(error) = registration.and_then(|registration| runtime.connect_widget(registration)) {
        runtime.widget_error(error);
    }
    #[cfg(windows)]
    runtime.displays();
    #[cfg(target_os = "linux")]
    runtime.set_monitors(monitors);
    runtime.refresh();
    #[cfg(target_os = "linux")]
    if let Some(recovery) = &recovery
        && !runtime.app.status.recovery_required
        && runtime.app.status.save_error.is_none()
    {
        updates::acknowledge_recovery(&runtime.root, recovery)?;
    }
    dispatch(&mut runtime)?;
    runtime.overlay.hide();
    #[cfg(windows)]
    if let Some(widget) = &runtime.game_bar.widget {
        widget.close();
    }
    runtime.updates.cancel();
    runtime.render.cancel();
    runtime.app.broadcast(ServerMessage::Closing);
    for connection in runtime.app.clients.values() {
        connection.client.flush();
    }
    runtime.app.clients.clear();
    // Unblock background completion senders before joining the native transports.
    let (_, empty) = mpsc::sync_channel(1);
    runtime.events = empty;
    runtime.server.stop();
    runtime.work.join()?;
    Ok(())
}

impl Runtime {
    fn restore_visibility(&mut self) {
        foreground::restore(&mut self.app, &mut self.foreground);
        #[cfg(windows)]
        self.watch_cursor(self.app.state.settings.hide_while_cursor_visible);
    }

    fn input_event(&mut self, event: InputEvent) -> bool {
        let changed = if self.frozen || self.suspended {
            let mouse_held = self.app.input.mouse_buttons_held();
            self.app.input.observe_suspended(event);
            self.app.reset_playback();
            mouse_held != self.app.input.mouse_buttons_held()
        } else {
            let changed = self.app.input(event);
            if std::mem::take(&mut self.app.open_editor_requested) {
                let _ = self.open_editor();
            }
            changed
        };
        if self.animation.needs_input_sync(&self.app, changed) {
            self.sync_animation();
        }
        changed
    }

    fn controller_status(&mut self, error: Option<&str>) {
        if self.app.status.controller_error.as_deref() != error {
            self.app.status.controller_error = error.map(Into::into);
            self.app.changed(None, false);
        }
    }

    fn poll_gamepads(&mut self) -> bool {
        let mut pads = match self.gamepads.take() {
            Some(pads) => pads,
            None => match input::gamepad::Gamepads::new() {
                Ok(pads) => pads,
                Err(_) => {
                    self.controller_status(Some("Controller input could not start. Retrying."));
                    self.next_gamepad_poll = Some(Instant::now() + Duration::from_secs(5));
                    return false;
                }
            },
        };
        let mut changed = false;
        // A profile change, capture or visibility reset can precede SDL's next sample.
        let reset = self.gamepad_epoch != self.app.playback_epoch;
        pads.poll(|change| match change {
            input::gamepad::Change::Edge(event) if reset => self.app.input.observe_suspended(event),
            input::gamepad::Change::Edge(event) => changed |= self.input_event(event),
            input::gamepad::Change::AlreadyHeld(event) => self.app.input.observe_suspended(event),
            input::gamepad::Change::Removed(device) => {
                changed |= self
                    .app
                    .remove_input_device(InputSource::Controller, device);
                self.sync_animation();
            }
        });
        self.controller_status(
            pads.has_open_error()
                .then_some("Could not open a controller. Retrying."),
        );
        self.next_gamepad_poll = Some(Instant::now() + pads.interval());
        self.gamepads = Some(pads);
        self.gamepad_epoch = self.app.playback_epoch;
        changed
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Tray(action) => self.tray_action(action),
            Event::Work(result) => self.completed(result),
            Event::Render(result) => {
                if result.frame.is_some() {
                    self.animation_completed(result);
                    return;
                }
                if self.rendering == Some(result.key) {
                    self.rendering = None;
                }
                let active = self.change_needs(result.key)
                    || self
                        .app
                        .presentation()
                        .is_some_and(|(key, _)| key == result.key);
                match result.result {
                    Ok(raster) => {
                        self.failed_render.remove(&result.key);
                        if active {
                            self.cache.insert(result.key, raster);
                        } else if !self.cache.warm(result.key, raster) {
                            self.warm.clear();
                        }
                    }
                    Err(error) => {
                        self.failed_render.insert(result.key);
                        if active {
                            self.app.status.render_error = Some(error.to_string());
                            self.hide();
                        }
                    }
                }
                self.refresh();
                self.app.changed(None, false);
            }
            Event::Installed(result) => match result {
                Ok(()) => self.begin_shutdown(),
                Err(error) => {
                    self.frozen = false;
                    self.app
                        .publish_update(self.updates.installation_failed(format!("{error:#}")));
                    self.app.broadcast(ServerMessage::CloseCancelled);
                    self.refresh();
                }
            },
            #[cfg(target_os = "linux")]
            Event::Display(event) => self.display_event(event),
            #[cfg(target_os = "linux")]
            Event::Input(epoch, event) => self.linux_input(epoch, event),
            #[cfg(target_os = "linux")]
            Event::Session(event) => self.session_event(event),
            #[cfg(windows)]
            Event::Widget(mut status) => {
                status.widget.window_open = self.app.status.widget.window_open;
                let semantic = self.app.status.widget != status.widget;
                self.app.status.widget = status.widget.clone();
                self.game_bar.status = status;
                if semantic || self.changing_output() {
                    self.refresh();
                    self.app.changed(None, false);
                }
            }
            Event::Update(status) => self.app.publish_update(status),
            Event::Ipc(ipc::Event::Connected(client)) => {
                self.app.clients.insert(
                    client.id,
                    Connection {
                        client,
                        subscribed: false,
                        snapshot: None,
                    },
                );
            }
            Event::Ipc(ipc::Event::Disconnected(id)) => {
                if self
                    .preview
                    .as_ref()
                    .is_some_and(|preview| preview.owner == id)
                {
                    self.preview = None;
                    self.preview_generation = self.preview_generation.wrapping_add(1);
                }
                self.app.disconnect(id);
                self.change_owner_disconnected(id);
                let _ = self.queue(
                    Job::Disconnect { owner: id },
                    Pending::internal(After::Ignore, self.app.state.revision),
                );
                if !self.app.clients.values().any(|c| c.subscribed) {
                    if let Some(next) = self.take_close_request()
                        && let Err(error) = self.save(None, next)
                    {
                        self.close_rejected(next, error);
                    }
                    let _ = self.queue(
                        Job::ClearCaches,
                        Pending::internal(After::Ignore, self.app.state.revision),
                    );
                }
                self.refresh();
            }
            Event::Ipc(ipc::Event::Request(owner, request)) => self.request(owner, *request),
        }
    }

    fn hide(&mut self) {
        self.overlay.hide();
        self.last_image = None;
        #[cfg(windows)]
        if let Some(widget) = &self.game_bar.widget {
            widget.present(None, [0, 0], false);
        }
    }

    fn refresh(&mut self) {
        #[cfg(target_os = "linux")]
        self.overlay.watch_focus(self.foreground.is_some());
        self.sync_animation();
        let status = self.app.status();
        self.discord
            .update(self.app.discord_style(), status.visible && !self.suspended);
        self.tray.update(&self.app.state, &status, !self.frozen);
        let mut presets: Vec<_> = self.app.browse_preset.iter().collect();
        presets.extend(self.preview.as_ref().map(|p| &p.preset));
        let profile = self.app.profile_id();
        let mouse = input::needs_mouse(
            &self.app.state,
            profile,
            &presets,
            self.app.input.capturing(),
            self.app.input.mouse_buttons_held(),
        );
        #[cfg(target_os = "linux")]
        if let Some(input) = &mut self.input
            && let Err(error) =
                input.update(mouse, &self.app.state, profile, self.app.input.capturing())
        {
            self.release_game_controls();
            self.app.status.game_input = false;
            self.app.status.game_input_error = Some(error.to_string().into());
            self.app.changed(None, false);
        }
        #[cfg(windows)]
        if let Some(input) = &mut self.input
            && let Err(error) = input.update(mouse)
        {
            self.app.status.render_error = Some(error.to_string());
        }
        if self.input.is_some()
            && !self.suspended
            && !self.frozen
            && input::gamepad::needed(&self.app.state, profile, self.app.input.capture_source())
        {
            self.next_gamepad_poll.get_or_insert_with(Instant::now);
            if self.gamepads.is_some() && self.gamepad_epoch != self.app.playback_epoch {
                self.poll_gamepads();
            }
        } else if self.next_gamepad_poll.take().is_some() {
            if let Some(pads) = self.gamepads.take() {
                for device in pads.device_ids() {
                    self.app
                        .remove_input_device(InputSource::Controller, device);
                }
                self.sync_animation();
            }
            self.controller_status(None);
        }
        self.refresh_presentation();
        self.advance_change();
        if self.rendering.is_none() && !self.changing_output() && !self.animation.busy() {
            self.prewarm();
        }
        self.refresh_timers();
    }

    fn refresh_presentation(&mut self) {
        #[cfg(windows)]
        self.acknowledge_widget_blank();
        self.stop_animation_timer();
        #[cfg(target_os = "linux")]
        if let Some(error) = &self.overlay.error {
            self.app.status.render_error = Some(error.clone());
            self.cancel_animation_frame();
            self.last_image = None;
            return;
        }
        if self.suspended || self.frozen {
            self.cancel_animation_frame();
            self.hide();
            return;
        }
        #[cfg(windows)]
        if self.game_bar.clear_required.is_some()
            && self.app.state.settings.output_mode == OutputMode::Desktop
        {
            self.cancel_animation_frame();
            self.overlay.hide();
            self.last_image = None;
            self.app.status.render_error = Some(
                "Reconnect the Game Bar widget so it can confirm its previous crosshair is hidden"
                    .into(),
            );
            return;
        }
        if !self.previous_output_hidden() {
            if let Some((key, center)) = self.app.presentation() {
                if self.animation.active() && !self.changing_output() {
                    self.present_animation(key, center);
                    return;
                }
                let preview = self
                    .preview
                    .as_ref()
                    .filter(|preview| preview.key == key)
                    .map(|preview| preview.raster.clone());
                if let Some(raster) = preview.or_else(|| self.cache.get(key)) {
                    self.present_raster(raster, center);
                } else if self.rendering != Some(key) && !self.failed_render.contains(&key) {
                    self.render_key(key);
                }
            } else {
                self.cancel_animation_frame();
                self.overlay.hide();
                self.last_image = None;
                #[cfg(windows)]
                if !self.preparing_widget()
                    && let Some(widget) = &self.game_bar.widget
                {
                    widget.present(None, [0, 0], false);
                }
            }
        }
    }

    fn refresh_timers(&mut self) {
        self.dispatcher.cancel(SAVE_TIMER);
        if self.change.is_none()
            && let Some(when) = self.app.save_at
        {
            self.dispatcher.set(
                SAVE_TIMER,
                when.saturating_duration_since(Instant::now())
                    .as_millis()
                    .clamp(1, 2000) as u32,
            );
        }
        if self.app.input.capturing() && !self.capture_timer {
            self.dispatcher.set(CAPTURE_TIMER, 30_000);
            self.capture_timer = true;
        } else if !self.app.input.capturing() {
            self.dispatcher.cancel(CAPTURE_TIMER);
            self.capture_timer = false;
        }
    }

    fn render_key(&mut self, key: render::Key) {
        if let Some(preset) = self
            .app
            .render_preset(&self.app.state, key.preset)
            .filter(|p| p.revision == key.revision)
        {
            self.render.submit(render::Job::new(
                key,
                None,
                preset.clone(),
                &self.app.state.assets,
            ));
            self.rendering = Some(key);
        }
    }

    fn prewarm(&mut self) {
        if self.animation.changing() {
            return;
        }
        let Some(profile) = self.app.state.profile(self.app.profile_id()) else {
            return;
        };
        let mut targets: Vec<_> = profile
            .bindings
            .iter()
            .filter(|b| b.enabled)
            .filter_map(|b| b.action.target())
            .chain(profile.actions.aim_action.target())
            .chain(Some(profile.selected_preset))
            .chain(self.app.browse_preset.as_ref().map(|p| p.id))
            .collect();
        targets.sort_unstable();
        targets.dedup();
        let keys: Vec<_> = targets
            .into_iter()
            .filter_map(|id| {
                self.app
                    .render_preset(&self.app.state, id)
                    .map(|p| render::Key::new(p, profile.scale))
            })
            .collect();
        let signature = (profile.id, keys);
        if self.warmed_profile.as_ref() != Some(&signature) {
            self.cache.retain(&signature.1);
            self.failed_render.retain(|key| signature.1.contains(key));
            self.warm = signature.1.clone();
            self.warmed_profile = Some(signature);
        }
        while let Some(key) = self.warm.pop() {
            if self.cache.get(key).is_none() && !self.failed_render.contains(&key) {
                self.render_key(key);
                break;
            }
        }
    }

    fn timer(&mut self, timer: usize) {
        self.dispatcher.cancel(timer);
        if timer == SAVE_TIMER {
            self.app.save_at = None;
            if let Err(error) = self.save(None, SaveNext::None) {
                self.app.save_failed(format!("{error:#}"));
                self.app.changed(None, false);
            }
        }
        if timer == CAPTURE_TIMER {
            self.capture_timer = false;
            if let Some(outcome) = self.app.input.expire_capture(self.app.elapsed_ms()) {
                self.app.captured(outcome);
            }
            self.refresh();
        }
        if timer == CLOSE_TIMER
            && let Some(remaining) =
                commands::close_timeout(&mut self.close_request, Instant::now())
        {
            if remaining.is_zero() {
                self.app.broadcast(ServerMessage::CloseCancelled);
            } else {
                self.dispatcher
                    .set(CLOSE_TIMER, remaining.as_millis().max(1) as u32);
            }
        }
        #[cfg(windows)]
        if timer == OUTPUT_TIMER {
            self.output_timeout();
        }
        if timer == ANIMATION_TIMER {
            self.refresh_presentation();
        }
    }

    fn open_editor(&mut self) -> Result<()> {
        if self.app.clients.values().any(|c| c.subscribed) {
            self.app.broadcast(ServerMessage::FocusEditor);
        } else if self
            .editor_launch
            .is_none_or(|started| started.elapsed() >= Duration::from_secs(5))
        {
            self.options.open_editor()?;
            self.editor_launch = Some(Instant::now());
        }
        Ok(())
    }

    fn close_rejected(&mut self, next: SaveNext, error: anyhow::Error) {
        let message = error.to_string();
        if matches!(next, SaveNext::Quit { tray: true }) {
            self.tray.save_error(&message);
        }
        // Keep the recovery diagnosis and any scheduled autosave intact.
        self.app.status.save_error.get_or_insert(message);
    }

    fn tray_action(&mut self, action: tray::Action) {
        if self.frozen {
            return;
        }
        match action {
            tray::Action::Open => {
                let _ = self.open_editor();
            }
            tray::Action::Toggle if !self.app.status.recovery_required => {
                self.app.toggle_visibility();
                self.app.dirty();
                self.app.changed(None, false);
            }
            tray::Action::Preset(preset) if !self.app.status.recovery_required => {
                if self
                    .app
                    .select_preset(self.app.profile_id(), preset)
                    .is_ok()
                {
                    self.app.dirty();
                    self.app.changed(None, false);
                }
            }
            tray::Action::Quit | tray::Action::RetryQuit if self.close_request.is_none() => {
                let next = SaveNext::Quit { tray: true };
                if let Err(error) = self.request_close(next) {
                    self.close_rejected(next, error);
                }
            }
            tray::Action::DiscardQuit => self.begin_shutdown(),
            _ => {}
        }
        self.refresh();
    }
}
