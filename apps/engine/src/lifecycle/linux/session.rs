//! One event stream for desktop session transitions. The privileged input
//! reader has a separate, fail-closed lifetime independent of the engine.
use anyhow::{Result, ensure};
use zbus::{
    MatchRule,
    blocking::{Connection, MessageIterator, Proxy, proxy::Builder},
    message::Type,
    proxy::CacheProperties,
    zvariant::{OwnedObjectPath, OwnedValue},
};

pub(crate) const SERVICE: &str = "org.freedesktop.login1";
const MANAGER: &str = "/org/freedesktop/login1";

pub(crate) fn manager(bus: &Connection) -> Result<Proxy<'static>> {
    Ok(Proxy::new(
        bus,
        SERVICE,
        MANAGER,
        "org.freedesktop.login1.Manager",
    )?)
}

pub(crate) fn path(manager: &Proxy<'_>, uid: u32, id: &str) -> Result<OwnedObjectPath> {
    if !id.is_empty() {
        return Ok(manager.call("GetSession", &(id,))?);
    }
    // Applications started by the systemd user manager may not inherit
    // XDG_SESSION_ID. Ask logind for this user's graphical session.
    let path: OwnedObjectPath = manager.call("GetUser", &(uid,))?;
    let user = Proxy::new(
        manager.connection(),
        SERVICE,
        path,
        "org.freedesktop.login1.User",
    )?;
    let (id, path): (String, OwnedObjectPath) = user.get_property("Display")?;
    ensure!(!id.is_empty(), "No graphical login session");
    Ok(path)
}

pub(crate) type Properties = (
    String,
    std::collections::HashMap<String, OwnedValue>,
    Vec<String>,
);

#[derive(Default)]
struct State {
    sleeping: bool,
    lock_requested: bool,
}

impl State {
    fn suspended(&self, active: bool, locked: bool) -> bool {
        self.sleeping || self.lock_requested || !active || locked
    }

    fn session_signal(&mut self, signal: &str, hint_changed: bool) {
        match signal {
            "Lock" => self.lock_requested = true,
            // A locker may report a completed unlock via LockedHint alone.
            "Unlock" => self.lock_requested = false,
            "PropertiesChanged" if hint_changed => self.lock_requested = false,
            _ => {}
        }
    }
}

pub(crate) enum Event {
    Suspended(bool),
    Shutdown,
}

pub(crate) fn monitor(notify: impl Fn(Event)) -> Result<()> {
    let bus = Connection::system()?;
    let manager = manager(&bus)?;
    let id = std::env::var("XDG_SESSION_ID").unwrap_or_default();
    let path = path(&manager, rustix::process::getuid().as_raw(), &id)?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(SERVICE)?
        .path_namespace(MANAGER)?
        .build();
    let signals = MessageIterator::for_match_rule(rule, &bus, None)?;
    // Read after subscribing and bypass the proxy cache when a property is
    // invalidated. Signals from other seats must never resume this session.
    let session: Proxy = Builder::new(&bus)
        .destination(SERVICE)?
        .path(path.clone())?
        .interface("org.freedesktop.login1.Session")?
        .cache_properties(CacheProperties::No)
        .build()?;
    let inactive = |state: &State| -> Result<bool> {
        Ok(state.suspended(
            session.get_property("Active")?,
            session.get_property("LockedHint")?,
        ))
    };
    let mut state = State::default();
    let mut suspended = inactive(&state)?;
    if suspended {
        notify(Event::Suspended(true));
    }
    for message in signals {
        let message = message?;
        let header = message.header();
        let Some(member) = header.member() else {
            continue;
        };
        match (header.path().map(|p| p.as_str()), member.as_str()) {
            (Some(MANAGER), "PrepareForSleep") => state.sleeping = message.body().deserialize()?,
            (Some(MANAGER), "PrepareForShutdown") if message.body().deserialize::<bool>()? => {
                notify(Event::Shutdown);
                break;
            }
            (Some(p), name) if p == path.as_str() => {
                let changed = match name {
                    "Lock" | "Unlock" => false,
                    "PropertiesChanged" => {
                        let (_, values, invalidated): Properties = message.body().deserialize()?;
                        values.contains_key("LockedHint")
                            || invalidated.iter().any(|s| s == "LockedHint")
                    }
                    _ => continue,
                };
                state.session_signal(name, changed);
            }
            _ => continue,
        }
        let next = inactive(&state)?;
        if suspended != next {
            suspended = next;
            notify(Event::Suspended(next));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn completed_unlock_does_not_require_a_second_request() {
        let mut state = State::default();
        state.session_signal("Lock", false);
        assert!(state.suspended(true, false));
        state.session_signal("PropertiesChanged", false);
        assert!(state.suspended(true, false));
        state.session_signal("PropertiesChanged", true);
        assert!(state.suspended(true, true));
        state.session_signal("PropertiesChanged", true);
        assert!(!state.suspended(true, false));
        assert!(state.suspended(false, false));
        state.sleeping = true;
        assert!(state.suspended(true, false));
    }
}
