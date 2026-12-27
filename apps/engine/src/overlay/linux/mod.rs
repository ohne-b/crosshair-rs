//! A display connection belongs to one worker. Superseded frames never queue
//! behind a compositor that is busy presenting the previous frame.

mod kwin;
mod wayland;
mod x11;

use std::{
    os::fd::{AsFd, OwnedFd},
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
};

use anyhow::{Result, ensure};
use crosshair_core::protocol::DisplayInfo;
use crosshair_platform::desktop::is_wayland;
use crosshair_renderer::Raster;
use rustix::{
    event::{EventfdFlags, PollFd, PollFlags, eventfd, poll},
    io::{Errno, read, write},
};

pub enum Event {
    Displays(Vec<DisplayInfo>),
    Focus(Option<String>),
    FocusUnavailable,
    Error(String),
}

struct Frame {
    raster: Arc<Raster>,
    center: [i32; 2],
}

impl Frame {
    fn origin(&self) -> [i32; 2] {
        let [x, y] = self.raster.origin;
        [self.center[0] + x, self.center[1] + y]
    }
}

enum Update {
    Present(Frame),
    Hide,
}

#[derive(Default)]
struct Pending {
    update: Option<Update>,
    watch_focus: Option<bool>,
    kwin_focus: Option<Option<String>>,
    stop: bool,
}

struct Inbox {
    ready: OwnedFd,
    pending: Mutex<Pending>,
}

impl Inbox {
    fn send(&self, update: impl FnOnce(&mut Pending)) {
        update(&mut self.pending.lock().unwrap());
        while write(&self.ready, &1u64.to_ne_bytes()) == Err(Errno::INTR) {}
    }

    fn take(&self) -> Pending {
        while read(&self.ready, &mut [0; 8]) == Err(Errno::INTR) {}
        std::mem::take(&mut *self.pending.lock().unwrap())
    }

    fn wait(&self, display: &impl AsFd, writable: bool) -> Result<bool> {
        let mut flags = PollFlags::IN;
        if writable {
            flags |= PollFlags::OUT;
        }
        let mut fds = [
            PollFd::new(display, flags),
            PollFd::new(&self.ready, PollFlags::IN),
        ];
        loop {
            match poll(&mut fds, None) {
                Err(Errno::INTR) => continue,
                result => result?,
            };
            let events = fds[0].revents();
            ensure!(
                !events.intersects(PollFlags::HUP | PollFlags::ERR | PollFlags::NVAL),
                "Desktop connection closed"
            );
            return Ok(events.contains(PollFlags::IN));
        }
    }
}

pub struct DesktopOverlay {
    pub(crate) error: Option<String>,
    inbox: Arc<Inbox>,
    worker: Option<JoinHandle<()>>,
    watching: std::cell::Cell<bool>,
}

type Notify = dyn Fn(Event) + Send;
type Ready<'a> = dyn FnMut(Vec<DisplayInfo>) -> Result<()> + 'a;

impl DesktopOverlay {
    pub fn start(notify: impl Fn(Event) + Send + 'static) -> Result<(Self, Vec<DisplayInfo>)> {
        let inbox = Arc::new(Inbox {
            ready: eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)?,
            pending: Mutex::default(),
        });
        let (startup, rx) = mpsc::sync_channel(1);
        let commands = inbox.clone();
        let worker = thread::Builder::new()
            .name("overlay".into())
            .spawn(move || {
                let mut started = false;
                let mut ready = |monitors| {
                    startup.send(Ok(monitors))?;
                    started = true;
                    Ok(())
                };
                let result = if is_wayland() {
                    wayland::run(&commands, &notify, &mut ready)
                } else {
                    x11::run(&commands, &notify, &mut ready)
                };
                if let Err(error) = result {
                    if started {
                        notify(Event::Error(format!("{error:#}")));
                    } else {
                        let _ = startup.send(Err(error));
                    }
                }
            })?;
        let monitors = rx
            .recv()
            .map_err(|_| anyhow::anyhow!("Unable to initialize the desktop overlay"))??;
        Ok((
            Self {
                error: None,
                inbox,
                worker: Some(worker),
                watching: std::cell::Cell::new(false),
            },
            monitors,
        ))
    }

    pub fn present(&self, raster: Arc<Raster>, center: [i32; 2]) {
        self.inbox
            .send(|p| p.update = Some(Update::Present(Frame { raster, center })));
    }

    pub fn hide(&self) {
        self.inbox.send(|p| p.update = Some(Update::Hide));
    }

    pub fn watch_focus(&self, enabled: bool) {
        if self.watching.replace(enabled) != enabled {
            self.inbox.send(|p| p.watch_focus = Some(enabled));
        }
    }
}

impl Drop for DesktopOverlay {
    fn drop(&mut self) {
        self.inbox.send(|p| p.stop = true);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn app_id(id: &str) -> Option<String> {
    let id = format!("linux:{id}");
    crosshair_core::validate_executable(&id).ok().map(|_| id)
}

fn copy_bgra(source: &[u8], destination: &mut [u8]) {
    for (rgba, bgra) in source.chunks_exact(4).zip(destination.chunks_exact_mut(4)) {
        bgra.copy_from_slice(&[rgba[2], rgba[1], rgba[0], rgba[3]]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        process::Command,
        time::{Duration, Instant},
    };
    use x11rb::{
        connection::Connection,
        protocol::{
            shape::{ConnectionExt as _, SK},
            xproto::{ConnectionExt as _, ImageFormat},
        },
    };

    /// Run only in an empty disposable Xvfb or headless Sway session.
    #[test]
    #[ignore = "requires a private display and compositor"]
    fn native_overlay_pixels() -> Result<()> {
        let (overlay, displays) = DesktopOverlay::start(|_| {})?;
        let [display] = displays.as_slice() else {
            anyhow::bail!("Expected exactly one test output")
        };
        let [left, top, right, bottom] = display.bounds;
        let x = (left + right) / 2;
        let y = (top + bottom) / 2;
        let x11 = if is_wayland() {
            None
        } else {
            Some(x11rb::connect(None)?)
        };
        let sample = || -> Result<[u8; 9]> {
            let mut rgb = [0; 9];
            if let Some((conn, index)) = &x11 {
                let root = conn.setup().roots[*index].root;
                let image = conn
                    .get_image(
                        ImageFormat::Z_PIXMAP,
                        root,
                        (x - 1) as i16,
                        y as i16,
                        3,
                        1,
                        !0,
                    )?
                    .reply()?;
                for (src, dst) in image.data.chunks_exact(4).zip(rgb.chunks_exact_mut(3)) {
                    dst.copy_from_slice(&[src[2], src[1], src[0]]);
                }
            } else {
                // Inspect three pixels of the synthetic desktop in memory.
                let image = Command::new("grim").args(["-t", "ppm", "-"]).output()?;
                ensure!(image.status.success(), "grim could not capture test output");
                let header = format!("P6\n{right} {bottom}\n255\n");
                ensure!(
                    image.stdout.starts_with(header.as_bytes()),
                    "Unexpected headless output dimensions"
                );
                let offset = header.len() + (y * right + x - 1) as usize * 3;
                rgb.copy_from_slice(&image.stdout[offset..offset + 9]);
            }
            Ok(rgb)
        };
        let wait_for = |expected| -> Result<()> {
            let until = Instant::now() + Duration::from_secs(5);
            while sample()? != expected {
                ensure!(
                    Instant::now() < until,
                    "Unexpected pixels on the test display"
                );
                thread::sleep(Duration::from_millis(40));
            }
            Ok(())
        };
        let baseline = sample()?;
        // Keep the dot distinct even if the compositor already painted a red center.
        let [r, g, b] = if baseline[3..6] == [255, 0, 0] {
            [0, 0, 255]
        } else {
            [255, 0, 0]
        };
        let mut visible = baseline;
        visible[3..6].copy_from_slice(&[r, g, b]);
        let dot = Arc::new(Raster {
            width: 1,
            height: 1,
            origin: [0; 2],
            pixels: vec![r, g, b, 255],
        });
        overlay.present(dot.clone(), [x, y]);
        wait_for(visible)?;
        if let Some((conn, index)) = &x11 {
            let root = conn.setup().roots[*index].root;
            let mut found = false;
            for id in conn.query_tree(root)?.reply()?.children {
                let geometry = conn.get_geometry(id)?.reply()?;
                if (
                    geometry.x as i32,
                    geometry.y as i32,
                    geometry.width,
                    geometry.height,
                ) == (x, y, 1, 1)
                {
                    assert!(
                        conn.shape_get_rectangles(id, SK::INPUT)?
                            .reply()?
                            .rectangles
                            .is_empty()
                    );
                    found = true;
                }
            }
            assert!(found, "Missing X11 overlay window");
        }
        overlay.hide();
        wait_for(baseline)?;
        overlay.present(dot, [x, y]);
        wait_for(visible)?;
        overlay.hide();
        wait_for(baseline)
    }

    #[test]
    fn swizzle_preserves_premultiplication_and_alpha() {
        let mut bytes = [0; 8];
        copy_bgra(&[11, 12, 13, 30, 0, 0, 0, 0], &mut bytes);
        assert_eq!(bytes, [13, 12, 11, 30, 0, 0, 0, 0]);
    }

    #[test]
    fn empty_or_malformed_app_ids_are_unknown() {
        assert_eq!(app_id("game.launcher"), Some("linux:game.launcher".into()));
        assert!(app_id("").is_none());
        assert!(app_id("foo\nbar").is_none());
        assert!(app_id(&"x".repeat(256)).is_none());
    }
}
