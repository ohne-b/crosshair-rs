mod actions;
mod animation;
mod canvas;
mod editing;
mod events;
#[cfg(test)]
mod gesture_tests;
mod keybinds;
#[cfg(test)]
mod library_tests;
mod prompts;
#[cfg(not(target_arch = "wasm32"))]
mod renderer;
mod view;

use crate::{
    AppWindow, StartupRead, Store,
    features::{
        copy_tick,
        designer::{Document, Field},
    },
    platform::{
        client::{self, Client},
        dialogs, frame, preview,
    },
};
use anyhow::{Context, Result};
use crosshair_core::{protocol::*, *};
use crosshair_renderer::{CanvasBounds, CanvasFrame, CanvasView, LayerBounds};
use slint::{ComponentHandle, SharedString};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, VecDeque},
    rc::{Rc, Weak},
    sync::Arc,
};
thread_local! { static APPLICATION: RefCell<Weak<RefCell<App>>> = const { RefCell::new(Weak::new()) }; }
thread_local! { static EVENTS: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) }; }
enum Event {
    Showcase(Result<Vec<u8>>),
    Background(Id, String, Result<crosshair_renderer::Raster>),
    ViewportChanged,
    Engine(u64, client::Event),
    Preview(preview::Event),
    Appearance(crate::platform::accessibility::Appearance),
    WorkArea([f32; 2]),
    #[cfg(windows)]
    Maximized(bool),
    #[cfg(windows)]
    CaptionHover(i32),
    Ui(UiEvent),
}
enum UiEvent {
    Action(String, String),
    Property(String, String, String, i32),
    Select(String, bool),
    Canvas(i32, Point, i32, bool),
    Shortcut(String, bool, bool, bool),
    CaptureRegion([f32; 4]),
}
fn ui_event(event: UiEvent) {
    EVENTS.with(|events| events.borrow_mut().push_back(Event::Ui(event)));
    drain_events();
}
fn post(event: Event) {
    let _ = slint::invoke_from_event_loop(move || {
        EVENTS.with(|events| events.borrow_mut().push_back(event));
        drain_events();
    });
}
#[cfg(windows)]
pub(crate) fn system_appearance_changed() {
    let _ = slint::invoke_from_event_loop(|| {
        if let Ok(appearance) = crate::platform::accessibility::current() {
            EVENTS.with(|events| events.borrow_mut().push_back(Event::Appearance(appearance)));
            drain_events();
        }
    });
}
#[cfg(windows)]
pub(crate) fn work_area_changed(hwnd: frame::Owner) {
    if let Ok(size) = frame::work_area(hwnd) {
        post(Event::WorkArea(size));
    }
}
#[cfg(windows)]
pub(crate) fn window_maximized_changed(maximized: bool) {
    post(Event::Maximized(maximized));
}
#[cfg(windows)]
pub(crate) fn caption_hover_changed(index: i32) {
    post(Event::CaptionHover(index));
}
#[cfg(target_os = "linux")]
pub(crate) fn focus_editor() {
    let _ = slint::invoke_from_event_loop(|| {
        dispatch(|app| {
            frame::focus(app.window()?);
            Ok(())
        })
    });
}

#[cfg(target_os = "linux")]
pub(crate) fn monitor_size_changed(size: [f32; 2]) {
    post(Event::WorkArea(size));
}

fn drain_events() {
    APPLICATION.with(|application| {
        let Some(application) = application.borrow().upgrade() else {
            return;
        };
        let Ok(mut app) = application.try_borrow_mut() else {
            return;
        };
        while let Some(event) = EVENTS.with(|events| events.borrow_mut().pop_front()) {
            if let Err(error) = app.event(event) {
                app.error(error.to_string());
            }
        }
        if let Err(error) = app.flush_close_if_ready() {
            app.error(error.to_string());
        }
    });
}
fn dispatch(action: impl FnOnce(&mut App) -> Result<()>) {
    APPLICATION.with(|application| {
        if let Some(application) = application.borrow().upgrade()
            && let Ok(mut app) = application.try_borrow_mut()
            && let Err(error) = action(&mut app)
        {
            app.error(error.to_string());
        }
    });
    drain_events();
}

fn finish_input(ui: &AppWindow) {
    ui.invoke_finish_input();
    // Focus-loss handlers are deferred until Slint updates its property trackers.
    slint::platform::update_timers_and_animations();
}

#[derive(Clone)]
enum Capture {
    Existing(crate::features::keybinds::Target),
    New(Id),
}

enum Modal {
    None,
    ImportCode(Box<Preset>),
    ImportFile(Id),
    Menu(Vec<(String, String)>),
    RenamePreset(Id),
    RenameLayer(Id),
    NewProfile,
    RenameProfile(Id),
    SavePosition,
    DeletePreset(Id, Id),
    DeleteProfile(Id, Id),
    ReplaceData(std::path::PathBuf),
    Reset,
    Close,
    OpenDocument(Id),
    Install,
    Conflict(Capture, InputChord, Id),
    DraftConflict,
    Recovery,
}
enum ImageTarget {
    New {
        document: Id,
    },
    Layer {
        document: Id,
        layer: Id,
        prefix: String,
    },
    Arm {
        document: Id,
        layer: Id,
    },
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum ResizePreview {
    Unchanged,
    Current,
    Queued,
}

enum Drag {
    Move {
        origin: Point,
    },
    Resize {
        preview: ResizePreview,
        origin: Point,
        center: Point,
        span: f32,
        handle_center: Point,
        corner: Point,
    },
    Rotate {
        angle: f32,
        center: Point,
    },
    Pan {
        origin: Point,
        pan: Point,
    },
    Draw {
        layer: Id,
        inverse: [Point; 3],
        stroke: Stroke,
    },
}

pub(crate) struct App {
    ui: slint::Weak<AppWindow>,
    client: Client,
    preview: preview::Preview,
    state: AppState,
    status: EngineStatus,
    document: Document,
    fonts: Vec<String>,
    fields: Vec<Field>,
    animate: bool,
    animation_trigger: AnimationTrigger,
    playback: Playback,
    playback_started: crate::Instant,
    playback_timer: slint::Timer,
    playback_generation: u64,
    playback_next: Option<u64>,
    playing: bool,
    collapsed: BTreeSet<String>,
    thumbnails: BTreeMap<Id, (u64, slint::Image, slint::Image)>,
    palette: Vec<Preset>,
    browse: Vec<Preset>,
    browse_save_feedback_timer: slint::Timer,
    bounds: Vec<(Id, CanvasBounds)>,
    hits: crosshair_renderer::CanvasHitMap,
    inverses: BTreeMap<Id, [Point; 3]>,
    anchors: BTreeMap<Id, Point>,
    preview_generation: u64,
    canvas_coverage: Option<(CanvasView, LayerBounds)>,
    inflight: Option<Preset>,
    preview_inflight: Option<Preset>,
    preview_sent: Option<Preset>,
    preview_scale: u32,
    preview_inflight_scale: u32,
    last_valid: Option<Preset>,
    preview_error: Option<String>,
    save_requested: bool,
    save_flushes: VecDeque<Option<Id>>,
    group_open: bool,
    group_ending: bool,
    finish_group: bool,
    cancel_group: bool,
    pending_command: Option<Command>,
    open_after_refresh: Option<Id>,
    open_after_save: Option<Id>,
    deferred_ui: VecDeque<UiEvent>,
    image_target: Option<ImageTarget>,
    image_ready: Option<(Id, u32, u32)>,
    capture: Option<(Capture, InputSource)>,
    capture_token: Option<Id>,
    capture_profile: Option<Id>,
    pending_aim: Option<(Id, i32)>,
    capture_region: Option<[f32; 4]>,
    failed_shortcut: Option<Id>,
    modal: Modal,
    drag: Option<Drag>,
    pivot_base: Option<Layer>,
    closing: bool,
    close_flush_pending: bool,
    recovery_shown: bool,
    connection_epoch: u64,
    pending_theme: Option<AppTheme>,
    output_ack_revision: Option<u64>,
    install_requested: bool,
    shutdown_requested: Option<bool>,
    preview_pending: bool,
    new_connection: bool,
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn connect_web(ui: &AppWindow) -> Rc<RefCell<App>> {
    let client = Client::start(
        client::Options,
        Arc::new(|epoch, event| post(Event::Engine(epoch, event))),
    );
    let app = connect(ui, client);
    app.borrow().client.refresh();
    app
}

fn connect(ui: &AppWindow, client: Client) -> Rc<RefCell<App>> {
    let preview = preview::Preview::start(
        client.clone(),
        Arc::new(|event| post(Event::Preview(event))),
    );
    let app = Rc::new(RefCell::new(App {
        collapsed: BTreeSet::from(["Timing".to_owned()]),
        palette: crate::features::presets::presets(),
        browse: crate::features::browse::presets(),
        ..App::new(ui, client, preview)
    }));
    APPLICATION.with(|application| *application.borrow_mut() = Rc::downgrade(&app));
    ui.global::<Store>()
        .on_commit_focused_input(slint::platform::update_timers_and_animations);
    ui.global::<Store>()
        .on_action(|action, value| ui_event(UiEvent::Action(action.into(), value.into())));
    ui.global::<Store>().on_copy_frame(copy_tick::frame);
    #[cfg(windows)]
    ui.global::<Store>().on_app_picker_options(|icon_size| {
        let mut apps = Vec::new();
        dispatch(|app| {
            apps = crosshair_platform::foreground::visible_apps();
            apps.retain(|candidate| !app.state.settings.app_filter.contains(&candidate.name));
            Ok(())
        });
        crate::platform::app_picker::options(apps, icon_size)
    });
    ui.global::<Store>()
        .on_format_number(|value| crate::features::designer::format_number(value).into());
    ui.global::<Store>()
        .on_scale_thumbnail(preview::scale_thumbnail);
    ui.global::<Store>()
        .on_property_edit(|selection, key, value, phase| {
            ui_event(UiEvent::Property(
                selection.into(),
                key.into(),
                value.into(),
                phase,
            ))
        });
    ui.global::<Store>()
        .on_select_layer(|id, extend| ui_event(UiEvent::Select(id.into(), extend)));
    ui.global::<Store>()
        .on_property_color(|selection, key, color, phase| {
            let value = format!(
                "#{:02X}{:02X}{:02X}{:02X}",
                color.red(),
                color.green(),
                color.blue(),
                color.alpha()
            );
            if key == "@brush" {
                ui_event(UiEvent::Action("brush-color".into(), value));
            } else {
                ui_event(UiEvent::Property(
                    selection.into(),
                    key.into(),
                    value,
                    phase,
                ));
            }
        });
    ui.global::<Store>().on_viewport_changed(|| {
        EVENTS.with(|events| events.borrow_mut().push_back(Event::ViewportChanged));
        drain_events();
    });
    ui.global::<Store>()
        .on_canvas_event(|kind, x, y, button, shift| {
            ui_event(UiEvent::Canvas(kind, Point { x, y }, button, shift))
        });
    ui.global::<Store>()
        .on_capture_region(|x, y, width, height| {
            ui_event(UiEvent::CaptureRegion([x, y, width, height]))
        });
    ui.global::<Store>()
        .on_shortcut(|text, control, shift, alt| {
            let mut handled = false;
            dispatch(|app| {
                handled = app.shortcut(&text, control, shift, alt)?;
                Ok(())
            });
            handled
        });
    app
}

#[cfg(not(target_arch = "wasm32"))]
pub fn run() -> Result<()> {
    let (options, link) = client::Options::parse()?;
    let normal = options.scope == "app";
    let scope = crosshair_platform::identity::instance_scope(&options.scope)?;
    let Some(instance) =
        frame::Instance::acquire(&scope).context("Could not initialize the editor instance")?
    else {
        if let Some(link) = link {
            crate::platform::showcase::forward(&link)?;
        } else if cfg!(target_os = "linux") && normal {
            crate::platform::showcase::forward("")?;
        }
        return Ok(());
    };
    #[cfg(windows)]
    let _com = crate::platform::Com::initialize()?;
    let (client, startup) = renderer::connect(options);
    let renderer = startup.renderer;
    let ready = Rc::new(std::cell::Cell::new(false));
    let result = renderer.run(&ready, || {
        run_window(
            #[cfg(windows)]
            scope,
            client.clone(),
            startup,
            ready.clone(),
            normal.then_some(link),
        )
    });
    client.stop();
    if let Err(error) = &result
        && renderer.should_retry(ready.get())
    {
        // Slint installs its backend once per process. Retry once with a fresh event loop.
        drop(instance);
        let executable = std::env::current_exe()?;
        #[cfg(target_os = "linux")]
        let executable = std::env::var_os("APPIMAGE")
            .map(std::path::PathBuf::from)
            .unwrap_or(executable);
        std::process::Command::new(executable)
            .args(std::env::args_os().skip(1))
            .arg("--software-rendering")
            .spawn()
            .with_context(|| {
                format!("Could not restart with software rendering after {error:#}")
            })?;
        return Ok(());
    }
    result
}

#[cfg(not(target_arch = "wasm32"))]
fn run_window(
    #[cfg(windows)] scope: String,
    client: Client,
    startup: renderer::Startup,
    ready: Rc<std::cell::Cell<bool>>,
    activation: Option<Option<String>>,
) -> Result<()> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name(startup.renderer.name().into())
        .with_winit_window_attributes_hook(frame::window_attributes)
        .select()
        .context("Could not initialize the editor renderer")?;
    let ui = AppWindow::new().context("Could not create the editor interface")?;
    ui.global::<Store>()
        .set_software_fallback(startup.renderer == renderer::Renderer::SoftwareFallback);
    #[cfg(target_os = "linux")]
    let accelerated = startup.renderer == renderer::Renderer::FemtoVG;
    startup.forward();
    let app = connect(&ui, client);
    let diagnostics_app = Rc::downgrade(&app);
    crate::diagnostics::attach(&ui, move || {
        let app = diagnostics_app.upgrade()?;
        let app = app.borrow();
        Some(crate::diagnostics::overlay(&app.state, &app.status))
    });
    let _accessibility = crate::platform::accessibility::Watcher::new(Arc::new(|appearance| {
        post(Event::Appearance(appearance))
    }))
    .context("Could not read accessibility settings")?;
    ui.global::<Store>()
        .set_version(env!("CARGO_PKG_VERSION").into());
    #[cfg(target_os = "linux")]
    {
        let store = ui.global::<Store>();
        store.set_linux(true);
        store.set_wayland(
            std::env::var_os("WAYLAND_DISPLAY").is_some()
                || std::env::var_os("WAYLAND_SOCKET").is_some(),
        );
        // Softbuffer presents opaque XRGB buffers on Wayland.
        store.set_transparent_frame(!store.get_wayland() || accelerated);
        store.set_appimage(std::env::var_os("APPIMAGE").is_some());
    }
    #[cfg(windows)]
    ui.global::<Store>().set_installed(
        crosshair_platform::desktop::current_installation()
            .ok()
            .flatten()
            .is_some(),
    );
    let close_ui = ui.as_weak();
    ui.window().on_close_requested(move || {
        let close_ui = close_ui.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = close_ui.upgrade() {
                finish_input(&ui);
            }
            ui_event(UiEvent::Action("request-close".into(), String::new()));
        });
        slint::CloseRequestResponse::KeepWindowShown
    });
    use slint::winit_030::{EventResult, WinitWindowAccessor};
    let drop_ui = ui.as_weak();
    let pointer_ui = ui.as_weak();
    ui.on_file_pointer(move || {
        let Some(ui) = pointer_ui.upgrade() else {
            return (-1.0, -1.0);
        };
        let window = ui.window();
        let position = frame::owner(ui.clone_strong()).and_then(frame::pointer_position);
        let [x, y] = position.unwrap_or([-1.0, -1.0]);
        (x / window.scale_factor(), y / window.scale_factor())
    });

    // A zero-delay timer may run before Winit has created its native window.
    ui.window().on_winit_window_event(move |window, event| {
        #[cfg(target_os = "linux")]
        {
            use slint::winit_030::winit::event::WindowEvent;
            frame::observe(window, event);
            if matches!(
                event,
                WindowEvent::KeyboardInput { .. }
                    | WindowEvent::MouseInput { .. }
                    | WindowEvent::MouseWheel { .. }
            ) && window.with_winit_window(|native| native.has_focus()) == Some(true)
            {
                let mut recorded = false;
                dispatch(|app| {
                    recorded = app.record_focused_input(event)?;
                    Ok(())
                });
                if recorded {
                    return EventResult::PreventDefault;
                }
            }
        }
        if matches!(
            event,
            slint::winit_030::winit::event::WindowEvent::Focused(false)
                | slint::winit_030::winit::event::WindowEvent::Occluded(true)
        ) {
            ui_event(UiEvent::Action("animation-stop".into(), String::new()));
        }
        if let Some(ui) = drop_ui.upgrade() {
            use slint::winit_030::winit::event::WindowEvent;
            let accepts = |path: &std::path::Path| {
                let kind = if ui.get_image_drop_target() {
                    dialogs::FileKind::Image
                } else {
                    dialogs::FileKind::Document
                };
                kind.accepts(path)
            };
            match event {
                WindowEvent::HoveredFile(path) if accepts(path) => {
                    ui.set_dragging_import_file(true)
                }
                WindowEvent::HoveredFileCancelled => ui.set_dragging_import_file(false),
                WindowEvent::DroppedFile(path) => {
                    ui.set_dragging_import_file(false);
                    ui.invoke_file_dropped(path.to_string_lossy().as_ref().into(), accepts(path));
                }
                _ => {}
            }
        }
        if !ready.get() && window.has_winit_window() {
            ready.set(true);
            #[cfg(windows)]
            if let Err(error) = frame::install(window, &scope) {
                dispatch(|app| {
                    app.error(format!("Could not initialize the window frame: {error}"));
                    Ok(())
                });
            }
            #[cfg(windows)]
            if let Some(ui) = drop_ui.upgrade() {
                frame::apply_colors(&ui);
            }
        }
        EventResult::Propagate
    });
    ui.show().context("Could not show the editor window")?;
    if let Some(link) = activation {
        crate::platform::showcase::listen(link, |result| post(Event::Showcase(result)))?;
    }
    let result = slint::run_event_loop();
    app.borrow().preview.stop();
    result?;
    ui.hide()?;
    Ok(())
}

impl App {
    fn new(ui: &AppWindow, client: Client, preview: preview::Preview) -> Self {
        Self {
            ui: ui.as_weak(),
            client,
            preview,
            state: AppState::default(),
            status: EngineStatus::default(),
            document: Document::default(),
            fonts: Vec::new(),
            fields: Vec::new(),
            animate: false,
            animation_trigger: AnimationTrigger::Fire,
            playback: Playback::default(),
            playback_started: crate::Instant::now(),
            playback_timer: slint::Timer::default(),
            playback_generation: 0,
            playback_next: None,
            playing: false,
            collapsed: BTreeSet::new(),
            thumbnails: BTreeMap::new(),
            palette: Vec::new(),
            browse: Vec::new(),
            browse_save_feedback_timer: slint::Timer::default(),
            bounds: Vec::new(),
            hits: Default::default(),
            inverses: BTreeMap::new(),
            anchors: BTreeMap::new(),
            preview_generation: 0,
            canvas_coverage: None,
            inflight: None,
            preview_inflight: None,
            preview_sent: None,
            preview_scale: 0,
            preview_inflight_scale: 0,
            last_valid: None,
            preview_error: None,
            save_requested: false,
            save_flushes: VecDeque::new(),
            group_open: false,
            group_ending: false,
            finish_group: false,
            cancel_group: false,
            pending_command: None,
            open_after_refresh: None,
            open_after_save: None,
            deferred_ui: VecDeque::new(),
            image_target: None,
            image_ready: None,
            capture: None,
            capture_token: None,
            capture_profile: None,
            pending_aim: None,
            capture_region: None,
            failed_shortcut: None,
            modal: Modal::None,
            drag: None,
            pivot_base: None,
            closing: false,
            close_flush_pending: false,
            recovery_shown: false,
            connection_epoch: 0,
            pending_theme: None,
            output_ack_revision: None,
            install_requested: false,
            shutdown_requested: None,
            preview_pending: false,
            new_connection: false,
        }
    }

    fn window(&self) -> Result<AppWindow> {
        self.ui.upgrade().context("The editor window has closed")
    }
    fn native_window(&self) -> Result<frame::Owner> {
        frame::owner(self.window()?)
    }
    fn error(&self, message: String) {
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<Store>().set_error(message.into());
        }
    }
    fn send(&self, tag: &str, command: Command) -> Result<()> {
        self.client.command(tag, command)
    }
    fn active_profile(&self) -> Result<Profile> {
        self.state
            .active_profile()
            .cloned()
            .context("No active profile")
    }
    fn document_id(&self) -> Result<Id> {
        Ok(self
            .document
            .draft
            .as_ref()
            .context("Open a crosshair first")?
            .id)
    }
    fn profile_edit(&mut self, profile: Profile) -> Result<()> {
        self.send(
            "profile",
            Command::UpsertProfile {
                profile: Box::new(profile),
                expected_revision: self.state.revision,
            },
        )
    }
    fn select_theme(&mut self, theme: AppTheme) -> Result<()> {
        // Queue only the latest choice until the engine publishes the next settings revision.
        if self.pending_theme.is_none() {
            if theme == self.state.settings.theme {
                return Ok(());
            }
            let mut settings = self.state.settings.clone();
            settings.theme = theme;
            self.settings_edit("theme", settings)?;
        }
        self.pending_theme = Some(theme);
        frame::set_theme(&self.window()?, theme);
        Ok(())
    }

    fn settings_edit(&self, tag: &str, settings: Settings) -> Result<()> {
        self.send(
            tag,
            Command::SetSettings {
                settings,
                expected_revision: self.state.revision,
            },
        )
    }
    fn browse_previews(&self) -> impl Iterator<Item = &Preset> {
        let index = self
            .ui
            .upgrade()
            .map_or(0, |ui| ui.global::<Store>().get_browse_section());
        let section = crosshair_core::browse::section(&self.browse, index);
        let active = self.status.selected_preset.and_then(|id| {
            self.browse
                .iter()
                .find(|p| p.id == id && !section.iter().any(|item| item.id == id))
        });
        section.iter().chain(active)
    }

    fn request_missing_browse_previews(&mut self) {
        if self
            .browse_previews()
            .any(|p| !self.thumbnails.contains_key(&p.id))
        {
            self.render();
        }
    }

    fn render(&mut self) {
        if self.animate {
            self.stop_playback();
        } else {
            self.playback_generation = self.preview.cancel_bitmap();
        }
        self.preview_pending = self.document.draft.is_some();
        if self.image_target.is_none() {
            self.client.pin_assets(self.document.asset_ids());
        }
        let presets = self
            .state
            .presets
            .iter()
            .chain(self.palette.iter())
            .chain(self.browse_previews())
            .filter(|preset| {
                self.thumbnails
                    .get(&preset.id)
                    .is_none_or(|(revision, _, _)| *revision != preset.revision)
            })
            .cloned()
            .collect();
        let resizing = if let Some(Drag::Resize { preview, .. }) = &mut self.drag {
            *preview = ResizePreview::Current;
            true
        } else {
            false
        };
        self.preview_generation = self.preview.request(preview::Request {
            resizing,
            code_preview: match &self.modal {
                Modal::ImportCode(preset)
                    if self.ui.upgrade().is_some_and(|ui| {
                        ui.global::<Store>().get_code_preview().size().width == 0
                    }) =>
                {
                    Some((**preset).clone())
                }
                _ => None,
            },
            view: self.canvas_view(),
            document: self.document.draft.clone(),
            presets,
            assets: self.state.assets.clone(),
            pivot_base: self.pivot_base.clone(),
            max_output_scale: self
                .state
                .profiles
                .iter()
                .flat_map(|profile| {
                    std::iter::once(profile.scale)
                        .chain(profile.positions.iter().map(|position| position.scale))
                })
                .fold(1.0f32, f32::max),
        });
    }
    fn request_close(&mut self) -> Result<()> {
        if matches!(self.modal, Modal::ImportFile(_) | Modal::ImportCode(_)) {
            self.hide_modal();
        }
        self.stop_playback();
        self.show_animated_target()?;
        self.cancel_capture()?;
        if self.document.dirty
            || self.inflight.is_some()
            || self.document.conflict
            || !self.deferred_ui.is_empty()
        {
            self.modal = Modal::Close;
            self.show_modal(
                1,
                "Save this crosshair?",
                "Save your edits before closing, or discard them.",
                "Save",
                "Discard",
                "",
            );
            return Ok(());
        }
        self.closing = true;
        if self.group_open {
            self.finish_group = true;
            self.finish_edit()?;
        }
        Ok(())
    }
    fn flush_close_if_ready(&mut self) -> Result<()> {
        if self.closing
            && self.pending_theme.is_none()
            && !self.close_flush_pending
            && !self.group_open
            && self.inflight.is_none()
            && !self.document.dirty
            && self.deferred_ui.is_empty()
        {
            if !self.window()?.global::<Store>().get_connected() {
                return self.close_now();
            }
            self.send("close-flush", Command::Flush)?;
            self.close_flush_pending = true;
            self.window()?.global::<Store>().set_read_only(true);
        }
        Ok(())
    }
    fn close_now(&mut self) -> Result<()> {
        self.stop_playback();
        self.closing = true;
        self.close_flush_pending = true;
        self.preview.stop();
        self.client.stop();
        slint::quit_event_loop()?;
        Ok(())
    }
    fn export(&self, kind: ExportKind) -> Result<()> {
        let png = matches!(kind, ExportKind::Png { .. });
        if let Some(path) = dialogs::choose(
            self.native_window()?,
            true,
            if png {
                dialogs::FileKind::Png
            } else {
                dialogs::FileKind::Document
            },
            if png {
                "crosshair.png"
            } else {
                "crosshair-rs.json"
            },
        )? {
            self.send(
                "export",
                Command::Export {
                    kind,
                    destination: path.to_string_lossy().into(),
                },
            )?;
        }
        Ok(())
    }
}

fn defer_ui(queue: &mut VecDeque<UiEvent>, event: UiEvent) -> Result<()> {
    let replace = matches!(
        (queue.back(), &event),
        (
            Some(UiEvent::Canvas(1, _, _, _)),
            UiEvent::Canvas(1, _, _, _)
        )
    ) || matches!((queue.back(), &event), (Some(UiEvent::Property(before_selection, before, _, phase)), UiEvent::Property(after_selection, after, _, next)) if before_selection == after_selection && before == after && phase == next && *phase < 2);
    if replace {
        queue.pop_back();
    }
    anyhow::ensure!(
        queue.len() < 256,
        "The editor is waiting for the engine. Retry after it responds."
    );
    queue.push_back(event);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_shortcut_records_in_its_own_row_and_can_be_cancelled() {
        use crate::{BindingRow, PresetRow};
        use slint::Model;
        use slint::platform::{Platform, WindowAdapter, WindowEvent, software_renderer::*};
        use std::time::Duration;
        struct Headless;
        impl Platform for Headless {
            fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
                Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
            }
        }
        fn click(ui: &AppWindow, x: f32, y: f32) {
            let position = slint::LogicalPosition::new(x, y);
            for event in [
                WindowEvent::PointerPressed {
                    position,
                    button: slint::platform::PointerEventButton::Left,
                },
                WindowEvent::PointerReleased {
                    position,
                    button: slint::platform::PointerEventButton::Left,
                },
            ] {
                ui.window().dispatch_event(event);
            }
        }
        slint::platform::set_platform(Box::new(Headless)).unwrap();
        let ui = AppWindow::new().unwrap();
        ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
        let store = ui.global::<Store>();
        store.set_connected(true);
        store.set_page(2);
        store.set_bindings(
            Rc::new(slint::VecModel::from(vec![
                BindingRow {
                    id: "global".into(),
                    global: true,
                    action: "Toggle visibility".into(),
                    ..Default::default()
                },
                BindingRow {
                    id: "saved".into(),
                    shortcut: true,
                    name: "Saved".into(),
                    chord: "J".into(),
                    ..Default::default()
                },
            ]))
            .into(),
        );
        store.set_preset_names(
            Rc::new(slint::VecModel::from(vec!["Classic".into(), "Dot".into()])).into(),
        );
        store.set_selector_presets(
            Rc::new(slint::VecModel::from(vec![
                PresetRow {
                    id: "classic".into(),
                    name: "Classic".into(),
                    ..Default::default()
                },
                PresetRow {
                    id: "dot".into(),
                    name: "Dot".into(),
                    ..Default::default()
                },
            ]))
            .into(),
        );
        let events = Rc::new(RefCell::new(Vec::new()));
        let recorded = events.clone();
        let weak = ui.as_weak();
        store.on_action(move |action, value| {
            recorded
                .borrow_mut()
                .push((action.to_string(), value.to_string()));
            let ui = weak.upgrade().unwrap();
            let store = ui.global::<Store>();
            match action.as_str() {
                "preset-keybind" => {
                    assert_eq!(value, "dot");
                    store.set_target_index(1);
                    store.set_pending_shortcut("new-shortcut".into());
                    store.set_request_shortcut(true);
                }
                "capture" | "capture-controller" => {
                    store.set_capture_id(value.clone());
                    store.set_capture_controller(action == "capture-controller");
                }
                "discard-shortcut" => {
                    store.set_capture_id("".into());
                    store.set_pending_shortcut("".into());
                }
                _ => {}
            }
        });
        let region = Rc::new(RefCell::new(None));
        let captured_region = region.clone();
        store.on_capture_region(move |x, y, width, height| {
            *captured_region.borrow_mut() = Some([x, y, width, height])
        });
        ui.show().unwrap();
        click(&ui, 200.0, 392.0);
        assert!(
            events
                .borrow()
                .iter()
                .any(|(action, _)| action == "selector-filter")
        );
        click(&ui, 710.0, 300.0);
        assert_eq!(store.get_target_index(), 1);
        slint::platform::update_timers_and_animations();
        std::thread::sleep(Duration::from_millis(20));
        slint::platform::update_timers_and_animations();
        assert!(store.get_capture_id().is_empty());
        let enter = slint::SharedString::from(slint::platform::Key::Return);
        ui.window().dispatch_event(WindowEvent::KeyPressed {
            text: enter.clone(),
        });
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text: enter });
        assert_eq!(store.get_capture_id(), "new-shortcut");
        let [x, y, width, height] = region.borrow().unwrap();
        assert!(y > 420.0, "recording must be below the New row: {y}");
        events.borrow_mut().clear();
        for text in [
            slint::SharedString::from(slint::platform::Key::Return),
            " ".into(),
        ] {
            ui.window()
                .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            ui.window()
                .dispatch_event(WindowEvent::KeyReleased { text });
        }
        assert!(
            events.borrow().is_empty(),
            "recording must not reopen the New picker"
        );
        click(&ui, x + width / 2.0, y + height / 2.0);
        // The engine captures Mouse 1 on press; release must not replace its token.
        assert!(events.borrow().is_empty());
        store.set_capture_id("".into());
        click(&ui, x + width / 2.0, y + height / 2.0);
        assert_eq!(
            *events.borrow(),
            [("capture".into(), "new-shortcut".into())]
        );
        events.borrow_mut().clear();
        click(&ui, x + width + 50.0, y + height / 2.0);
        assert_eq!(
            *events.borrow(),
            [("capture-controller".into(), "new-shortcut".into())]
        );
        assert!(store.get_capture_controller());
        let delete_x = ui.window().size().width as f32 - 48.0;
        // Capture cancellation can arrive before the UI press or between press/release.
        for before_press in [true, false] {
            store.set_pending_shortcut("new-shortcut".into());
            store.set_capture_id("new-shortcut".into());
            events.borrow_mut().clear();
            let position = slint::LogicalPosition::new(delete_x, y + height / 2.0);
            if before_press {
                store.set_capture_id("".into());
            }
            ui.window().dispatch_event(WindowEvent::PointerPressed {
                position,
                button: slint::platform::PointerEventButton::Left,
            });
            store.set_capture_id("".into());
            ui.window().dispatch_event(WindowEvent::PointerReleased {
                position,
                button: slint::platform::PointerEventButton::Left,
            });
            assert_eq!(
                *events.borrow(),
                [("discard-shortcut".into(), "new-shortcut".into())]
            );
            assert_eq!(store.get_pending_shortcut(), "");
            assert_eq!(store.get_bindings().row_count(), 2);
        }
        store.set_pending_shortcut("saving-binding-id".into());
        events.borrow_mut().clear();
        click(&ui, x + width / 2.0, y + height / 2.0);
        click(&ui, delete_x, y + height / 2.0);
        assert!(
            events.borrow().is_empty(),
            "saving must not resubmit or discard the row"
        );
        ui.hide().unwrap();
    }

    #[test]
    fn profile_menu_selects_profiles_and_opens_settings() {
        use slint::platform::{Key, Platform, WindowAdapter, WindowEvent, software_renderer::*};
        struct Headless;
        impl Platform for Headless {
            fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
                Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
            }
        }
        fn press(ui: &AppWindow, text: impl Into<SharedString>) {
            let text = text.into();
            ui.window()
                .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            ui.window()
                .dispatch_event(WindowEvent::KeyReleased { text });
        }
        fn click(ui: &AppWindow, x: f32, y: f32) {
            let position = slint::LogicalPosition::new(x, y);
            ui.window().dispatch_event(WindowEvent::PointerPressed {
                position,
                button: slint::platform::PointerEventButton::Left,
            });
            ui.window().dispatch_event(WindowEvent::PointerReleased {
                position,
                button: slint::platform::PointerEventButton::Left,
            });
        }
        slint::platform::set_platform(Box::new(Headless)).unwrap();
        let ui = AppWindow::new().unwrap();
        ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
        let store = ui.global::<Store>();
        store.set_connected(true);
        store.on_commit_focused_input(slint::platform::update_timers_and_animations);
        store.set_profiles(
            Rc::new(slint::VecModel::from(vec![
                "Default".into(),
                "Second".into(),
            ]))
            .into(),
        );
        let events = Rc::new(RefCell::new(Vec::new()));
        let recorded = events.clone();
        store.on_action(move |action, value| {
            recorded
                .borrow_mut()
                .push((action.to_string(), value.to_string()))
        });
        ui.show().unwrap();
        click(&ui, 900.0, 24.0);
        press(&ui, Key::DownArrow);
        press(&ui, Key::Return);
        assert_eq!(
            events.borrow().last(),
            Some(&("select-profile".into(), "1".into()))
        );
        events.borrow_mut().clear();
        click(&ui, 900.0, 24.0);
        press(&ui, Key::End);
        press(&ui, Key::Escape);
        assert!(events.borrow().is_empty());
        assert_eq!(store.get_settings_category(), 0);
        click(&ui, 900.0, 24.0);
        press(&ui, Key::End);
        press(&ui, Key::Return);
        assert_eq!(*events.borrow(), [("navigate".into(), "3".into())]);
        assert_eq!(store.get_settings_category(), 2);
        events.borrow_mut().clear();
        store.set_settings_category(0);
        click(&ui, 900.0, 24.0);
        click(&ui, 950.0, 168.0);
        assert_eq!(*events.borrow(), [("navigate".into(), "3".into())]);
        assert_eq!(store.get_settings_category(), 2);
        ui.hide().unwrap();
    }

    #[test]
    fn focused_name_commits_before_save_and_close() {
        use slint::platform::{Key, Platform, WindowAdapter, WindowEvent, software_renderer::*};
        struct Headless;
        impl Platform for Headless {
            fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
                Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
            }
        }
        fn press(ui: &AppWindow, text: impl Into<SharedString>) {
            let text = text.into();
            ui.window()
                .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            ui.window()
                .dispatch_event(WindowEvent::KeyReleased { text });
        }
        fn click(ui: &AppWindow, x: f32, y: f32) {
            let position = slint::LogicalPosition::new(x, y);
            ui.window().dispatch_event(WindowEvent::PointerPressed {
                position,
                button: slint::platform::PointerEventButton::Left,
            });
            ui.window().dispatch_event(WindowEvent::PointerReleased {
                position,
                button: slint::platform::PointerEventButton::Left,
            });
        }
        fn replace_name(ui: &AppWindow, name: &str) {
            click(ui, 160.0, 70.0);
            ui.window().dispatch_event(WindowEvent::KeyPressed {
                text: Key::Control.into(),
            });
            press(ui, "a");
            ui.window().dispatch_event(WindowEvent::KeyReleased {
                text: Key::Control.into(),
            });
            press(ui, name);
        }
        slint::platform::set_platform(Box::new(Headless)).unwrap();
        let ui = AppWindow::new().unwrap();
        ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
        let store = ui.global::<Store>();
        store.set_connected(true);
        store.set_page(1);
        store.set_document_name("Classic".into());
        store.on_commit_focused_input(slint::platform::update_timers_and_animations);
        let events = Rc::new(RefCell::new(Vec::new()));
        let committed = events.clone();
        store.on_action(move |action, value| {
            committed
                .borrow_mut()
                .push((action.to_string(), value.to_string()))
        });
        let saved = events.clone();
        store.on_shortcut(move |text, control, _, _| {
            if control && text == "s" {
                saved.borrow_mut().push(("save".into(), String::new()));
                true
            } else {
                false
            }
        });
        ui.show().unwrap();
        slint::platform::update_timers_and_animations();
        replace_name(&ui, "Typed name");
        assert!(events.borrow().is_empty());
        ui.window().dispatch_event(WindowEvent::KeyPressed {
            text: Key::Control.into(),
        });
        press(&ui, "s");
        ui.window().dispatch_event(WindowEvent::KeyReleased {
            text: Key::Control.into(),
        });
        assert_eq!(
            *events.borrow(),
            [
                ("rename-document".into(), "Typed name".into()),
                ("save".into(), String::new())
            ]
        );
        events.borrow_mut().clear();
        replace_name(&ui, "Clicked save");
        assert!(events.borrow().is_empty());
        click(&ui, 1000.0, 70.0);
        assert_eq!(
            *events.borrow(),
            [
                ("rename-document".into(), "Clicked save".into()),
                ("save".into(), String::new())
            ]
        );
        events.borrow_mut().clear();
        replace_name(&ui, "Pending close");
        assert!(events.borrow().is_empty());
        finish_input(&ui);
        assert_eq!(
            *events.borrow(),
            [("rename-document".into(), "Pending close".into())]
        );
        ui.hide().unwrap();
    }

    #[test]
    fn queued_pointer_moves_keep_gesture_boundaries_and_the_latest_position() {
        let mut queue = VecDeque::new();
        defer_ui(&mut queue, UiEvent::Canvas(0, Point::default(), 1, false)).unwrap();
        for x in 1..1000 {
            defer_ui(
                &mut queue,
                UiEvent::Canvas(
                    1,
                    Point {
                        x: x as f32,
                        y: 2.0,
                    },
                    1,
                    false,
                ),
            )
            .unwrap();
        }
        defer_ui(
            &mut queue,
            UiEvent::Canvas(2, Point { x: 999.0, y: 2.0 }, 1, false),
        )
        .unwrap();
        assert_eq!(queue.len(), 3);
        assert!(matches!(queue[0], UiEvent::Canvas(0, _, _, _)));
        assert!(
            matches!(&queue[1], UiEvent::Canvas(1, point, _, _) if point.x == 999.0 && point.y == 2.0)
        );
        assert!(matches!(queue[2], UiEvent::Canvas(2, _, _, _)));
    }

    #[test]
    fn queued_text_commits_and_selection_changes_are_not_coalesced_away() {
        let mut queue = VecDeque::new();
        for value in ["1", "12", "123"] {
            defer_ui(
                &mut queue,
                UiEvent::Property("layer-a".into(), "x".into(), value.into(), 0),
            )
            .unwrap();
        }
        defer_ui(
            &mut queue,
            UiEvent::Property("layer-a".into(), "x".into(), "123".into(), 2),
        )
        .unwrap();
        defer_ui(&mut queue, UiEvent::Select("layer-b".into(), false)).unwrap();
        defer_ui(
            &mut queue,
            UiEvent::Property("layer-b".into(), "x".into(), "4".into(), 0),
        )
        .unwrap();
        assert_eq!(queue.len(), 4);
        assert!(
            matches!(&queue[0], UiEvent::Property(selection, _, value, 0) if selection == "layer-a" && value == "123")
        );
        assert!(matches!(queue[1], UiEvent::Property(_, _, _, 2)));
        assert!(matches!(queue[2], UiEvent::Select(_, false)));
    }

    #[test]
    fn queued_shortcuts_preserve_save_and_undo_boundaries() {
        let mut queue = VecDeque::new();
        for key in ["s", "d", "d", "z", "s"] {
            defer_ui(
                &mut queue,
                UiEvent::Shortcut(key.into(), true, false, false),
            )
            .unwrap();
        }
        let keys: Vec<_> = queue
            .iter()
            .map(|event| match event {
                UiEvent::Shortcut(key, true, false, false) => key.as_str(),
                _ => panic!("shortcut changed while queued"),
            })
            .collect();
        assert_eq!(keys, ["s", "d", "d", "z", "s"]);
    }
}
