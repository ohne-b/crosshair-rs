use anyhow::{Context, Result, ensure};
use x11rb::{
    connection::{Connection, RequestConnection},
    protocol::{
        Event as XEvent,
        randr::{ConnectionExt as _, NotifyMask},
        render::ConnectionExt as _,
        shape::{ConnectionExt as _, SK, SO},
        xfixes::{ConnectionExt as _, SelectionEventMask},
        xproto::*,
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

use super::{DisplayInfo, Event, Frame, Inbox, Notify, Ready, Update, app_id, copy_bgra};

x11rb::atom_manager! {
    Atoms: Replies {
        _NET_ACTIVE_WINDOW,
        _NET_WM_STATE,
        _NET_WM_STATE_ABOVE,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_STATE_SKIP_PAGER,
        _NET_WM_BYPASS_COMPOSITOR,
    }
}

pub(super) fn run(inbox: &Inbox, notify: &Notify, ready: &mut Ready<'_>) -> Result<()> {
    let (conn, screen) = x11rb::connect(None).context("Connect to X11")?;
    let root = conn.setup().roots[screen].root;
    let atoms = Atoms::new(&conn)?.reply()?;
    let mut surface = Surface::new(&conn, screen, &atoms)?;
    conn.randr_select_input(
        root,
        NotifyMask::SCREEN_CHANGE | NotifyMask::CRTC_CHANGE | NotifyMask::OUTPUT_CHANGE,
    )?
    .check()?;
    ready(monitors(&conn, root)?)?;
    let mut watching = false;
    let mut active = None;
    loop {
        let pending = inbox.take();
        if pending.stop {
            return Ok(());
        }
        let mut displays_changed = false;
        let mut focus_changed = false;
        if let Some(enabled) = pending.watch_focus.filter(|value| *value != watching) {
            watching = enabled;
            observe_properties(&conn, root, enabled)?;
            focus_changed = true;
        }
        while let Some(event) = conn.poll_for_event()? {
            match event {
                XEvent::RandrScreenChangeNotify(_) | XEvent::RandrNotify(_) => {
                    displays_changed = true;
                }
                XEvent::PropertyNotify(event) if watching => {
                    focus_changed |= (event.window == root
                        && event.atom == atoms._NET_ACTIVE_WINDOW)
                        || (Some(event.window) == active
                            && event.atom == Atom::from(AtomEnum::WM_CLASS));
                }
                XEvent::DestroyNotify(event) if Some(event.window) == active => {
                    focus_changed = true
                }
                XEvent::XfixesSelectionNotify(event) if event.owner == x11rb::NONE => {
                    anyhow::bail!("X11 desktop compositing stopped");
                }
                XEvent::Error(error) => anyhow::bail!("X11 overlay error: {:?}", error.error_kind),
                _ => {}
            }
        }
        if displays_changed {
            notify(Event::Displays(monitors(&conn, root)?));
        }
        if focus_changed {
            let id = foreground(&conn, root, &atoms, watching, &mut active);
            notify(Event::Focus(id));
            // Replies can enqueue events while we read the focused window.
        }
        match pending.update {
            Some(Update::Present(frame)) => surface.present(&frame)?,
            Some(Update::Hide) => surface.hide()?,
            None => {}
        }
        conn.flush()?;
        if !focus_changed && !displays_changed {
            inbox.wait(conn.stream(), false)?;
        }
    }
}

fn monitors(conn: &RustConnection, root: Window) -> Result<Vec<DisplayInfo>> {
    let infos = conn.randr_get_monitors(root, true)?.reply()?.monitors;
    let mut monitors = Vec::new();
    for info in infos {
        let name =
            String::from_utf8_lossy(&conn.get_atom_name(info.name)?.reply()?.name).into_owned();
        let x = i32::from(info.x);
        let y = i32::from(info.y);
        monitors.push(DisplayInfo {
            id: name.clone(),
            name: format!("{name} ({} × {})", info.width, info.height),
            bounds: [x, y, x + i32::from(info.width), y + i32::from(info.height)],
            primary: info.primary,
        });
    }
    if !monitors.iter().any(|m| m.primary)
        && let Some(first) = monitors.first_mut()
    {
        first.primary = true;
    }
    Ok(monitors)
}

fn observe_properties(conn: &RustConnection, window: Window, enable: bool) -> Result<()> {
    let mut mask = EventMask::NO_EVENT;
    if enable {
        mask = EventMask::PROPERTY_CHANGE;
        if !conn
            .setup()
            .roots
            .iter()
            .any(|screen| screen.root == window)
        {
            mask |= EventMask::STRUCTURE_NOTIFY;
        }
    }
    conn.change_window_attributes(window, &ChangeWindowAttributesAux::new().event_mask(mask))?
        .check()?;
    Ok(())
}

fn foreground(
    conn: &RustConnection,
    root: Window,
    atoms: &Atoms,
    watching: bool,
    active: &mut Option<Window>,
) -> Option<String> {
    let current = if watching {
        conn.get_property(
            false,
            root,
            atoms._NET_ACTIVE_WINDOW,
            AtomEnum::WINDOW,
            0,
            1,
        )
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32()?.next())
        .filter(|id| *id != x11rb::NONE && *id != root)
    } else {
        None
    };
    if current != *active {
        if let Some(old) = active.take() {
            // The previous window may already be destroyed.
            let _ = observe_properties(conn, old, false);
        }
        observe_properties(conn, current?, true).ok()?;
        *active = current;
    }
    let class = conn
        .get_property(
            false,
            current?,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            0,
            128,
        )
        .ok()?
        .reply()
        .ok()?;
    let mut fields = class.value.split(|&v| v == 0);
    let instance = fields.next()?;
    let class = fields.next().filter(|s| !s.is_empty()).unwrap_or(instance);
    app_id(std::str::from_utf8(class).ok()?)
}

struct Surface<'a> {
    conn: &'a RustConnection,
    window: Window,
    gc: Gcontext,
    pixmap: Option<(Pixmap, u16, u16)>,
    visible: bool,
    pixels: Vec<u8>,
}

impl<'a> Surface<'a> {
    fn new(conn: &'a RustConnection, screen: usize, atoms: &Atoms) -> Result<Self> {
        let root = conn.setup().roots[screen].root;
        let selection = conn
            .intern_atom(false, format!("_NET_WM_CM_S{screen}").as_bytes())?
            .reply()?
            .atom;
        conn.xfixes_query_version(2, 0)?.reply()?;
        conn.xfixes_select_selection_input(
            root,
            selection,
            SelectionEventMask::SET_SELECTION_OWNER
                | SelectionEventMask::SELECTION_WINDOW_DESTROY
                | SelectionEventMask::SELECTION_CLIENT_CLOSE,
        )?
        .check()?;
        ensure!(
            conn.get_selection_owner(selection)?.reply()?.owner != x11rb::NONE,
            "Enable X11 desktop compositing to display a transparent overlay"
        );
        let formats = conn.render_query_pict_formats()?.reply()?;
        let visual = formats.screens[screen]
            .depths
            .iter()
            .filter(|d| d.depth == 32)
            .flat_map(|d| &d.visuals)
            .find(|v| {
                formats.formats.iter().any(|f| {
                    let d = &f.direct;
                    f.id == v.format
                        && d.red_shift == 16
                        && d.green_shift == 8
                        && d.blue_shift == 0
                        && d.alpha_shift == 24
                        && d.alpha_mask == 255
                })
            })
            .context("X11 requires a 32-bit ARGB visual")?
            .visual;
        ensure!(
            conn.setup().image_byte_order == ImageOrder::LSB_FIRST,
            "Unsupported X11 image byte order"
        );
        let colormap = conn.generate_id()?;
        conn.create_colormap(ColormapAlloc::NONE, colormap, root, visual)?
            .check()?;
        let window = conn.generate_id()?;
        conn.create_window(
            32,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            visual,
            &CreateWindowAux::new()
                .border_pixel(0)
                .background_pixel(0)
                .override_redirect(1)
                .colormap(colormap),
        )?
        .check()?;
        // Never map the window until the server confirms the empty input shape.
        conn.shape_rectangles(
            SO::SET,
            SK::INPUT,
            ClipOrdering::UNSORTED,
            window,
            0,
            0,
            &[],
        )?
        .check()?;
        conn.change_property32(
            PropMode::REPLACE,
            window,
            atoms._NET_WM_STATE,
            AtomEnum::ATOM,
            &[
                atoms._NET_WM_STATE_ABOVE,
                atoms._NET_WM_STATE_SKIP_TASKBAR,
                atoms._NET_WM_STATE_SKIP_PAGER,
            ],
        )?;
        conn.change_property32(
            PropMode::REPLACE,
            window,
            atoms._NET_WM_BYPASS_COMPOSITOR,
            AtomEnum::CARDINAL,
            &[2],
        )?;
        let gc = conn.generate_id()?;
        conn.create_gc(gc, window, &CreateGCAux::new())?.check()?;
        Ok(Self {
            conn,
            window,
            gc,
            pixmap: None,
            visible: false,
            pixels: Vec::new(),
        })
    }

    fn hide(&mut self) -> Result<()> {
        if self.visible {
            self.conn.unmap_window(self.window)?;
            self.visible = false;
        }
        Ok(())
    }

    fn present(&mut self, frame: &Frame) -> Result<()> {
        let [x, y] = frame.origin();
        if i16::try_from(x).is_err() || i16::try_from(y).is_err() {
            return self.hide();
        }
        let raster = &frame.raster;
        let (width, height) = (raster.width as u16, raster.height as u16);
        let conn = self.conn;
        let pixmap = match self.pixmap {
            Some((id, w, h)) if (w, h) == (width, height) => id,
            old => {
                if let Some((id, _, _)) = old {
                    conn.free_pixmap(id)?;
                }
                let id = conn.generate_id()?;
                conn.create_pixmap(32, id, self.window, width, height)?;
                self.pixmap = Some((id, width, height));
                id
            }
        };
        self.pixels.resize(raster.pixels.len(), 0);
        copy_bgra(&raster.pixels, &mut self.pixels);
        let stride = usize::from(width) * 4;
        let rows = (conn.maximum_request_bytes() - 32) / stride;
        for (i, chunk) in self.pixels.chunks(rows * stride).enumerate() {
            conn.put_image(
                ImageFormat::Z_PIXMAP,
                pixmap,
                self.gc,
                width,
                (chunk.len() / stride) as u16,
                0,
                (i * rows) as i16,
                0,
                32,
                chunk,
            )?;
        }
        conn.change_window_attributes(
            self.window,
            &ChangeWindowAttributesAux::new().background_pixmap(pixmap),
        )?;
        conn.configure_window(
            self.window,
            &ConfigureWindowAux::new()
                .x(x)
                .y(y)
                .width(raster.width)
                .height(raster.height)
                .stack_mode(StackMode::ABOVE),
        )?;
        if !self.visible {
            conn.map_window(self.window)?;
            self.visible = true;
        }
        conn.clear_area(false, self.window, 0, 0, 0, 0)?;
        Ok(())
    }
}
