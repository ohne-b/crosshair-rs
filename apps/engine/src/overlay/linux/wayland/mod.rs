//! Layer Shell presentation. Output selection is explicit so a pointer move
//! cannot retarget the overlay while a game has focus.

mod focus;
mod pixels;

use std::{collections::BTreeMap, sync::Arc};

use anyhow::{Context, Result};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
    backend::WaylandError,
    delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer, wl_compositor, wl_output, wl_region, wl_registry, wl_shm, wl_shm_pool,
        wl_surface,
    },
};
use wayland_protocols::wp::{
    fractional_scale::v1::client::{wp_fractional_scale_manager_v1, wp_fractional_scale_v1},
    viewporter::client::{wp_viewport, wp_viewporter},
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{self, Layer},
    zwlr_layer_surface_v1::{self, Anchor, KeyboardInteractivity},
};

use super::{DisplayInfo, Event, Frame, Inbox, Notify, Ready, Update};
use focus::Focus;
use pixels::{Buffers, Placement};

pub(super) fn run(inbox: &Arc<Inbox>, notify: &Notify, ready: &mut Ready<'_>) -> Result<()> {
    let conn = Connection::connect_to_env().context("Connect to Wayland")?;
    let (globals, mut queue) = registry_queue_init::<Desktop>(&conn)?;
    let qh = queue.handle();
    let mut desktop = Desktop {
        compositor: globals.bind(&qh, 4..=4, ())?,
        shm: globals.bind(&qh, 1..=1, ())?,
        shell: globals
            .bind(&qh, 1..=4, ())
            .context("This Wayland desktop does not support Layer Shell overlays")?,
        viewporter: globals.bind(&qh, 1..=1, ()).ok(),
        scaling: globals.bind(&qh, 1..=1, ()).ok(),
        outputs: BTreeMap::new(),
        changed: false,
        layer: None,
        frame: None,
        redraw: false,
        buffers: Buffers::default(),
        focus: Focus::default(),
    };
    for global in globals.contents().clone_list() {
        if global.interface == wl_output::WlOutput::interface().name {
            desktop.add_output(globals.registry(), &qh, global.name, global.version);
        }
    }
    queue.roundtrip(&mut desktop)?;
    ready(desktop.monitors())?;
    desktop.changed = false;

    loop {
        queue.dispatch_pending(&mut desktop)?;
        let pending = inbox.take();
        if pending.stop {
            return Ok(());
        }
        if desktop.changed {
            desktop.changed = false;
            notify(Event::Displays(desktop.monitors()));
            desktop.redraw = true;
        }
        desktop.focus.update(&pending, &globals, &qh, inbox, notify);
        match pending.update {
            Some(Update::Present(frame)) => {
                desktop.frame = Some(frame);
                desktop.redraw = true;
            }
            Some(Update::Hide) => {
                desktop.frame = None;
                desktop.redraw = true;
            }
            None => {}
        }
        desktop.draw(&qh)?;
        let writable = match queue.flush() {
            Ok(()) => false,
            Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => true,
            Err(e) => return Err(e.into()),
        };
        if let Some(read) = queue.prepare_read()
            && inbox.wait(&conn, writable)?
        {
            match read.read() {
                Ok(_) => {}
                Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e.into()),
            }
        }
    }
}

struct Desktop {
    compositor: wl_compositor::WlCompositor,
    shm: wl_shm::WlShm,
    shell: zwlr_layer_shell_v1::ZwlrLayerShellV1,
    viewporter: Option<wp_viewporter::WpViewporter>,
    scaling: Option<wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1>,
    outputs: BTreeMap<u32, Output>,
    changed: bool,
    layer: Option<Surface>,
    frame: Option<Frame>,
    redraw: bool,
    buffers: Buffers,
    focus: Focus,
}

struct Surface {
    output: wl_output::WlOutput,
    surface: wl_surface::WlSurface,
    role: zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
    viewport: Option<wp_viewport::WpViewport>,
    fractional: Option<wp_fractional_scale_v1::WpFractionalScaleV1>,
    scale: Option<i32>,
    configured: bool,
    visible: Option<Placement>,
}

impl Surface {
    fn commit(&self, buffer: &wl_buffer::WlBuffer) {
        self.surface.attach(Some(buffer), 0, 0);
        self.surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
        self.surface.commit();
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        if let Some(scale) = &self.fractional {
            scale.destroy();
        }
        if let Some(viewport) = &self.viewport {
            viewport.destroy();
        }
        self.role.destroy();
        self.surface.destroy();
    }
}

struct Output {
    proxy: wl_output::WlOutput,
    name: String,
    size: [i32; 2],
    rotated: bool,
    scale: i32,
    at_origin: bool,
    ready: bool,
}

// Wayland has no global physical coordinate system. Reserve an independent
// range per output, allowing the full ±32768 profile offset on both sides.
const OUTPUT_STRIDE: i32 = 131_072;

impl Desktop {
    fn add_output(
        &mut self,
        registry: &wl_registry::WlRegistry,
        qh: &QueueHandle<Self>,
        id: u32,
        version: u32,
    ) {
        if version < 2 {
            return;
        }
        self.outputs.insert(
            id,
            Output {
                proxy: registry.bind(id, version.min(4), qh, id),
                name: format!("Display {id}"),
                size: [0; 2],
                rotated: false,
                scale: 1,
                at_origin: false,
                ready: false,
            },
        );
    }

    fn displays(&self) -> impl Iterator<Item = &Output> {
        self.outputs
            .values()
            .filter(|o| o.ready && o.size.iter().all(|n| *n > 0))
    }

    fn monitors(&self) -> Vec<DisplayInfo> {
        let primary = self
            .displays()
            .position(|o| o.at_origin)
            .unwrap_or_default();
        self.displays()
            .enumerate()
            .map(|(index, output)| {
                let [w, h] = output.size;
                let (w, h) = if output.rotated { (h, w) } else { (w, h) };
                let x = index as i32 * OUTPUT_STRIDE;
                DisplayInfo {
                    id: output.name.clone(),
                    name: format!("{} ({w} × {h})", output.name),
                    bounds: [x, 0, x + w, h],
                    primary: index == primary,
                }
            })
            .collect()
    }

    fn create_surface(&self, output: &Output, qh: &QueueHandle<Self>) -> Surface {
        let surface = self.compositor.create_surface(qh, ());
        let region = self.compositor.create_region(qh, ());
        surface.set_input_region(Some(&region));
        region.destroy();
        let role = self.shell.get_layer_surface(
            &surface,
            Some(&output.proxy),
            Layer::Overlay,
            "crosshair-rs".into(),
            qh,
            (),
        );
        role.set_keyboard_interactivity(KeyboardInteractivity::None);
        role.set_exclusive_zone(-1);
        role.set_anchor(Anchor::Top | Anchor::Left);
        role.set_size(1, 1);
        let viewport = self
            .viewporter
            .as_ref()
            .map(|v| v.get_viewport(&surface, qh, ()));
        let fractional = self
            .scaling
            .as_ref()
            .filter(|_| viewport.is_some())
            .map(|manager| manager.get_fractional_scale(&surface, qh, ()));
        // Mapping before the initial configure/ack is a protocol error.
        surface.commit();
        Surface {
            output: output.proxy.clone(),
            surface,
            role,
            viewport,
            fractional,
            scale: None,
            configured: false,
            visible: None,
        }
    }

    fn draw(&mut self, qh: &QueueHandle<Self>) -> Result<()> {
        if !self.redraw {
            return Ok(());
        }
        let Some(frame) = &self.frame else {
            // Unmapping can trigger a compositor fade. Clear the mapped surface
            // once, retrying on buffer release if both slots are busy.
            if let Some(layer) = &mut self.layer
                && let Some(placement) = &layer.visible
            {
                let Some(buffer) = self.buffers.write(&self.shm, qh, placement, None)? else {
                    return Ok(());
                };
                layer.commit(buffer);
                layer.visible = None;
            }
            self.redraw = false;
            return Ok(());
        };
        let index = (frame.center[0] + OUTPUT_STRIDE / 2).div_euclid(OUTPUT_STRIDE);
        let Some(output) = self.displays().nth(index as usize) else {
            self.layer = None;
            return Ok(());
        };
        if self
            .layer
            .as_ref()
            .is_none_or(|layer| layer.output != output.proxy)
        {
            self.layer = Some(self.create_surface(output, qh));
            return Ok(());
        }
        let output_scale = output.scale * 120;
        let layer = self.layer.as_mut().unwrap();
        if !layer.configured {
            return Ok(());
        }
        let mut origin = frame.origin();
        origin[0] -= index * OUTPUT_STRIDE;
        let scale = layer.scale.unwrap_or(output_scale);
        let placement = Placement::new(origin, &frame.raster, scale);
        let Some(buffer) = self
            .buffers
            .write(&self.shm, qh, &placement, Some(&frame.raster))?
        else {
            // A release will wake the queue. Keep only the latest requested frame.
            return Ok(());
        };
        let [w, h] = placement.logical_size;
        if let Some(viewport) = &layer.viewport {
            viewport.set_destination(w, h);
        } else {
            layer.surface.set_buffer_scale(scale / 120);
        }
        layer.role.set_size(w as u32, h as u32);
        layer
            .role
            .set_margin(placement.margin[1], 0, 0, placement.margin[0]);
        layer.commit(buffer);
        layer.visible = Some(placement);
        self.redraw = false;
        Ok(())
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Desktop {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == wl_output::WlOutput::interface().name => {
                state.add_output(registry, qh, name, version)
            }
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(output) = state.outputs.remove(&name) {
                    if state
                        .layer
                        .as_ref()
                        .is_some_and(|s| s.output == output.proxy)
                    {
                        state.layer = None;
                    }
                    if output.proxy.version() >= 3 {
                        output.proxy.release();
                    }
                    state.changed = true;
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_output::WlOutput, u32> for Desktop {
    fn event(
        state: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(output) = state.outputs.get_mut(id) else {
            return;
        };
        match event {
            wl_output::Event::Name { name } => output.name = name,
            wl_output::Event::Mode {
                flags: WEnum::Value(flags),
                width,
                height,
                ..
            } if flags.contains(wl_output::Mode::Current) => {
                output.size = [width, height];
            }
            wl_output::Event::Geometry {
                x, y, transform, ..
            } => {
                use wl_output::Transform;
                output.at_origin = (x, y) == (0, 0);
                output.rotated = matches!(
                    transform,
                    WEnum::Value(
                        Transform::_90
                            | Transform::_270
                            | Transform::Flipped90
                            | Transform::Flipped270
                    )
                );
            }
            wl_output::Event::Scale { factor } => output.scale = factor.clamp(1, 8),
            wl_output::Event::Done => {
                output.ready = true;
                state.changed = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, ()> for Desktop {
    fn event(
        state: &mut Self,
        role: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(layer) = state.layer.as_mut().filter(|s| s.role == *role) else {
            return;
        };
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, .. } => {
                role.ack_configure(serial);
                layer.configured = true;
            }
            zwlr_layer_surface_v1::Event::Closed => {
                state.layer = None;
                state.redraw = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<wp_fractional_scale_v1::WpFractionalScaleV1, ()> for Desktop {
    fn event(
        state: &mut Self,
        object: &wp_fractional_scale_v1::WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event
            && let Some(layer) = state
                .layer
                .as_mut()
                .filter(|s| s.fractional.as_ref() == Some(object))
        {
            layer.scale = Some(scale.clamp(30, 960) as i32);
            state.redraw = true;
        }
    }
}

delegate_noop!(Desktop: ignore wl_compositor::WlCompositor);
delegate_noop!(Desktop: ignore wl_surface::WlSurface);
delegate_noop!(Desktop: ignore wl_region::WlRegion);
delegate_noop!(Desktop: ignore wl_shm::WlShm);
delegate_noop!(Desktop: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Desktop: ignore zwlr_layer_shell_v1::ZwlrLayerShellV1);
delegate_noop!(Desktop: ignore wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1);
delegate_noop!(Desktop: ignore wp_viewporter::WpViewporter);
delegate_noop!(Desktop: ignore wp_viewport::WpViewport);
