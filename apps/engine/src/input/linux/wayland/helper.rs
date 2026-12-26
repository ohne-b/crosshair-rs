//! Entry point for the system-installed reader, invoked only by pkexec.
//! Open read-only, seat-local devices, then permanently discard privilege
//! before reading commands or events. No device handle crosses the process boundary.
use super::*;
use crate::lifecycle::session::{self, SERVICE};
use evdev::{EventType, KeyCode, raw_stream::RawDevice};
use rustix::event::{PollFd, PollFlags, poll};
use std::{
    fs::{self, File},
    io,
    os::{
        fd::AsRawFd,
        unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
    },
};
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::OwnedObjectPath,
};

fn devices() -> Result<Vec<RawDevice>> {
    let mut devices = Vec::new();
    for entry in fs::read_dir("/dev/input")? {
        let entry = entry?;
        if !entry.file_name().as_encoded_bytes().starts_with(b"event")
            || !entry.file_type()?.is_char_device()
        {
            continue;
        }
        let file = File::options()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
            .open(entry.path())?;
        let id = file.metadata()?.rdev();
        let data = fs::read_to_string(format!(
            "/run/udev/data/c{}:{}",
            libc::major(id),
            libc::minor(id)
        ))
        .unwrap_or_default();
        if !data
            .lines()
            .any(|s| matches!(s, "E:ID_INPUT_KEYBOARD=1" | "E:ID_INPUT_MOUSE=1"))
            || data
                .lines()
                .any(|s| s.starts_with("E:ID_SEAT=") && s != "E:ID_SEAT=seat0")
        {
            continue;
        }
        devices.push(RawDevice::from_fd(file.into())?);
    }
    ensure!(
        !devices.is_empty() && devices.len() < 256,
        "No usable local devices"
    );
    Ok(devices)
}

fn watch_session(uid: u32, id: &str) -> Result<()> {
    let bus = Connection::system()?;
    let manager = session::manager(&bus)?;
    let mut owners = manager.receive_owner_changed()?;
    let path = session::path(&manager, uid, id)?;
    let session = Proxy::new(
        &bus,
        SERVICE,
        path.clone(),
        "org.freedesktop.login1.Session",
    )?;
    let properties = Proxy::new(&bus, SERVICE, path, "org.freedesktop.DBus.Properties")?;
    let mut changes = properties.receive_signal("PropertiesChanged")?;
    let mut locks = session.receive_signal("Lock")?;
    let mut sleep = manager.receive_signal("PrepareForSleep")?;
    let user: (u32, OwnedObjectPath) = session.get_property("User")?;
    let seat: (String, OwnedObjectPath) = session.get_property("Seat")?;
    ensure!(
        user.0 == uid
            && seat.0 == "seat0"
            && session.get_property::<bool>("Active")?
            && !session.get_property::<bool>("Remote")?
            && !session.get_property::<bool>("LockedHint")?,
        "An active, unlocked local session is required"
    );
    // All access ends on lock, suspend, seat switch or a lost login manager.
    std::thread::spawn(move || {
        let _ = owners.next();
        std::process::exit(0);
    });
    std::thread::spawn(move || {
        let _ = locks.next();
        std::process::exit(0);
    });
    std::thread::spawn(move || {
        let _ = sleep.next();
        std::process::exit(0);
    });
    std::thread::spawn(move || {
        for event in &mut changes {
            let Ok((_, values, invalidated)) = event.body().deserialize::<session::Properties>()
            else {
                break;
            };
            if ["Active", "LockedHint", "Seat", "State"]
                .iter()
                .any(|&field| values.contains_key(field) || invalidated.iter().any(|s| s == field))
            {
                break;
            }
        }
        std::process::exit(0);
    });
    Ok(())
}

#[repr(C)]
struct EventMask {
    kind: u32,
    bytes: u32,
    codes: u64,
}

fn restrict(device: &RawDevice, kind: EventType, bits: &[u8]) -> Result<()> {
    let mask = EventMask {
        kind: kind.0.into(),
        bytes: bits.len() as u32,
        codes: bits.as_ptr() as u64,
    };
    // Linux EVIOCSMASK (_IOW('E', 0x93, struct input_mask)). The kernel copies
    // the bitset during this call. It changes only this reader's subscription.
    let result = unsafe { libc::ioctl(device.as_raw_fd(), 0x40104593, &mask) };
    if result < 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

fn configure(device: &RawDevice, mask: &Mask) -> Result<()> {
    for kind in device.supported_events().iter() {
        match kind {
            EventType::SYNCHRONIZATION => {}
            EventType::KEY => {
                let mut keys = *mask;
                keys[WHEEL] = 0;
                restrict(device, kind, &keys)?;
            }
            EventType::RELATIVE => {
                let wheel = if mask[WHEEL] == 1 { 1u64 << 8 } else { 0 };
                restrict(device, kind, &wheel.to_ne_bytes())?;
            }
            _ => restrict(device, kind, &[0; 16])?,
        }
    }
    Ok(())
}

fn packet(out: &mut impl Write, device: usize, code: u16, value: u8) -> Result<()> {
    let [lo, hi] = code.to_le_bytes();
    out.write_all(&[device as u8, lo, hi, value])?;
    out.flush()?;
    Ok(())
}

pub fn run_helper() -> Result<()> {
    let uid: u32 = std::env::var("PKEXEC_UID")?.parse()?;
    let session = std::env::args().nth(2).context("Missing login session")?;
    ensure!(
        uid != 0 && rustix::process::geteuid().is_root(),
        "Use Settings to enable game controls"
    );
    let mut devices = devices()?;
    // The helper is single threaded here. Clear supplementary groups and all
    // saved IDs before starting D-Bus threads or processing untrusted input.
    unsafe {
        ensure!(
            libc::setgroups(0, std::ptr::null()) == 0
                && libc::setresgid(65534, 65534, 65534) == 0
                && libc::setresuid(uid, uid, uid) == 0
                && libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0,
            "Could not drop input reader privileges"
        );
    }
    watch_session(uid, &session)?;
    // Read exactly one control frame per poll. A buffered StdinLock could
    // consume the following frame too, leaving poll waiting indefinitely.
    let mut input = File::from(rustix::io::dup(io::stdin())?);
    let mut output = io::stdout().lock();
    let mut mask = [0; MASK_BYTES];
    loop {
        if input.read_exact(&mut mask).is_err() {
            return Ok(());
        }
        ensure!(valid_mask(&mask), "Unrecognized game control");
        for (index, device) in devices.iter_mut().enumerate() {
            configure(device, &mask)?;
            // Drop old packets and reconstruct held controls without firing actions.
            loop {
                match device.fetch_events() {
                    Ok(_) => continue,
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                    Err(error) => return Err(error.into()),
                }
            }
            packet(&mut output, index, 1000, 0)?;
            for KeyCode(code) in device.get_key_state()?.iter() {
                if selected(&mask, code) {
                    packet(&mut output, index, code, 2)?;
                }
            }
        }
        packet(&mut output, 0, 0, 0)?;
        loop {
            let mut fds = vec![PollFd::new(&input, PollFlags::IN)];
            fds.extend(devices.iter().map(|d| PollFd::new(d, PollFlags::IN)));
            poll(&mut fds, None)?;
            if !fds[0].revents().is_empty() {
                break;
            }
            let ready: Vec<_> = fds[1..].iter().map(PollFd::revents).collect();
            for (index, events) in ready.into_iter().enumerate() {
                if events.is_empty() {
                    continue;
                }
                ensure!(events == PollFlags::IN, "Game control device disconnected");
                for event in devices[index].fetch_events()? {
                    let code = event.code();
                    let value = event.value();
                    match event.event_type() {
                        EventType::KEY if selected(&mask, code) && matches!(value, 0 | 1) => {
                            packet(&mut output, index, code, value as u8)?
                        }
                        EventType::RELATIVE if mask[WHEEL] == 1 && code == 8 && value != 0 => {
                            packet(&mut output, index, 1001, u8::from(value > 0))?
                        }
                        EventType::SYNCHRONIZATION if code == 3 => {
                            anyhow::bail!("Game input lost synchronization")
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}
