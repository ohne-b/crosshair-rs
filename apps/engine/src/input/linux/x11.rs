use super::*;
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xinput::{ConnectionExt, Device, EventMask, HierarchyMask, XIEventMask},
    },
    rust_connection::RustConnection,
};

pub(crate) struct Reader {
    connection: Arc<RustConnection>,
    root: u32,
    mouse: bool,
}

impl Reader {
    pub(super) fn new(notify: Notify) -> Result<Self> {
        let (conn, screen) = x11rb::connect(None)?;
        let version = conn.xinput_xi_query_version(2, 1)?.reply()?;
        ensure!(
            (version.major_version, version.minor_version) >= (2, 1),
            "XInput 2.1 is required for passive input"
        );
        let root = conn.setup().roots[screen].root;
        let conn = Arc::new(conn);
        let mut reader = Self {
            connection: conn.clone(),
            root,
            mouse: true,
        };
        reader.update(false)?;
        std::thread::Builder::new()
            .name("XInput".into())
            .spawn(move || {
                notify(Change::Connected);
                while let Ok(event) = conn.wait_for_event() {
                    match event {
                        Event::XinputRawKeyPress(e) => {
                            emit(&notify, e.sourceid, key(e.detail), true)
                        }
                        Event::XinputRawKeyRelease(e) => {
                            emit(&notify, e.sourceid, key(e.detail), false)
                        }
                        Event::XinputRawButtonPress(e) => {
                            emit(&notify, e.sourceid, button(e.detail), true)
                        }
                        Event::XinputRawButtonRelease(e) => {
                            emit(&notify, e.sourceid, button(e.detail), false)
                        }
                        Event::XinputHierarchy(e) => {
                            for info in e.infos {
                                if info.flags.contains(HierarchyMask::DEVICE_DISABLED)
                                    || info.flags.contains(HierarchyMask::SLAVE_REMOVED)
                                {
                                    notify(Change::Removed(info.deviceid.into()));
                                }
                            }
                        }
                        _ => {}
                    }
                }
                notify(Change::Error("The X11 input connection closed".into()));
            })?;
        Ok(reader)
    }
    pub(super) fn update(&mut self, mouse: bool) -> Result<()> {
        if self.mouse == mouse {
            return Ok(());
        }
        let mut keys = XIEventMask::RAW_KEY_PRESS | XIEventMask::RAW_KEY_RELEASE;
        if mouse {
            keys |= XIEventMask::RAW_BUTTON_PRESS | XIEventMask::RAW_BUTTON_RELEASE;
        }
        self.connection
            .xinput_xi_select_events(
                self.root,
                &[
                    EventMask {
                        deviceid: Device::ALL_MASTER.into(),
                        mask: vec![keys],
                    },
                    EventMask {
                        deviceid: Device::ALL.into(),
                        mask: vec![XIEventMask::HIERARCHY],
                    },
                ],
            )?
            .check()?;
        self.mouse = mouse;
        Ok(())
    }
}

fn emit(notify: &Notify, device: u16, key: Option<InputKey>, down: bool) {
    if let Some(key) = key
        && (down || !matches!(key, InputKey::Wheel { .. } | InputKey::Pause))
    {
        notify(Change::Edge(InputEvent {
            device: device.into(),
            key,
            down,
        }));
    }
}

fn key(detail: u32) -> Option<InputKey> {
    keyboard(detail.checked_sub(8)?.try_into().ok()?)
}

fn button(detail: u32) -> Option<InputKey> {
    let button = match detail {
        1 => 1,
        2 => 3,
        3 => 2,
        4 | 5 => return Some(InputKey::Wheel { up: detail == 4 }),
        8 => 4,
        9 => 5,
        _ => return None,
    };
    Some(InputKey::Mouse { button })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn translates_xorg_button_order_and_scroll() {
        assert_eq!(key(25), keyboard(17));
        assert_eq!(key(0), None);
        assert_eq!(button(3), Some(InputKey::Mouse { button: 2 }));
        assert_eq!(button(8), Some(InputKey::Mouse { button: 4 }));
        assert_eq!(button(5), Some(InputKey::Wheel { up: false }));
        assert_eq!(button(6), None);
    }
}
