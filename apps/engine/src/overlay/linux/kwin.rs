//! Plasma restricts window enumeration. The optional KWin script supplies
//! only the currently active class while a filter is listening.

use std::sync::Arc;

use anyhow::Result;
use zbus::{blocking::Connection, message::Header};

use super::{Inbox, app_id};

const SERVICE: &str = "io.github.ohne_b.Crosshair.Focus";
const PATH: &str = "/io/github/ohne_b/Crosshair/Focus";

struct Listener {
    inbox: Arc<Inbox>,
    owner: zbus::names::OwnedUniqueName,
}

#[zbus::interface(name = "io.github.ohne_b.Crosshair.Focus")]
impl Listener {
    fn activated(&self, class: &str, #[zbus(header)] header: Header<'_>) {
        if header
            .sender()
            .is_some_and(|s| s.as_str() == self.owner.as_str())
        {
            self.inbox.send(|p| p.kwin_focus = Some(app_id(class)));
        }
    }
}

pub(super) fn listen(inbox: Arc<Inbox>) -> Result<Connection> {
    let conn = Connection::session()?;
    let owner =
        zbus::blocking::fdo::DBusProxy::new(&conn)?.get_name_owner("org.kde.KWin".try_into()?)?;
    conn.object_server().at(PATH, Listener { inbox, owner })?;
    conn.request_name(SERVICE)?;
    Ok(conn)
}
