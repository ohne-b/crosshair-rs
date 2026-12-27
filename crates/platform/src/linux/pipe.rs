use std::{
    fs::{self, File},
    io::{self, Read, Write},
    net::Shutdown,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Result, bail, ensure};
use rustix::{
    event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll},
    io::Errno,
    net::{self, AddressFamily, SocketAddrUnix, SocketFlags, SocketType, sockopt::socket_peercred},
};

use super::identity::{Identity, runtime_dir};

#[derive(Clone)]
pub struct StopSignal(Arc<OwnedFd>);

impl StopSignal {
    pub fn new() -> Result<Self> {
        Ok(Self(Arc::new(eventfd(
            0,
            EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK,
        )?)))
    }

    pub fn signal(&self) {
        let _ = rustix::io::write(&self.0, &1u64.to_ne_bytes());
    }

    pub fn reset(&self) {
        let _ = rustix::io::read(&self.0, &mut [0u8; 8]);
    }

    pub fn wait(&self, timeout: Option<Duration>) {
        let _ = ready(
            &self.0,
            PollFlags::IN,
            timeout.map(|d| Instant::now() + d),
            None,
        );
    }
}

fn ready(
    fd: &impl AsFd,
    flags: PollFlags,
    deadline: Option<Instant>,
    wake: Option<&StopSignal>,
) -> Result<bool> {
    let mut fds = [PollFd::new(fd, flags), PollFd::new(fd, flags)];
    let count = if let Some(wake) = wake {
        fds[1] = PollFd::new(&wake.0, PollFlags::IN);
        2
    } else {
        1
    };
    loop {
        let timeout = if let Some(end) = deadline {
            let Some(remaining) = end.checked_duration_since(Instant::now()) else {
                if wake.is_some() {
                    return Ok(false);
                }
                bail!("IPC operation timed out");
            };
            Some(Timespec::try_from(remaining)?)
        } else {
            None
        };
        match poll(&mut fds[..count], timeout.as_ref()) {
            Ok(0) if wake.is_some() => return Ok(false),
            Ok(0) => bail!("IPC operation timed out"),
            Ok(_) => return Ok(fds[1].revents().is_empty()),
            Err(Errno::INTR) => continue,
            Err(error) => return Err(error.into()),
        }
    }
}

#[derive(Clone)]
pub struct Pipe(Arc<UnixStream>);

impl Pipe {
    fn open(path: &Path) -> Result<Self> {
        // A stalled service with a full listen backlog must not block shutdown.
        let fd = net::socket_with(
            AddressFamily::UNIX,
            SocketType::STREAM,
            SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
            None,
        )?;
        net::connect(&fd, &SocketAddrUnix::new(path)?)?;
        Ok(Self(Arc::new(fd.into())))
    }

    pub fn connect(name: &str, identity: &Identity, server_files: &[&str]) -> Result<Self> {
        let pipe = Self::open(Path::new(name))?;
        identity.verify_peer(socket_peercred(&pipe.0)?, server_files)?;
        Ok(pipe)
    }

    pub fn connect_discord(index: u8, identity: &Identity) -> Result<Self> {
        ensure!(index < 10, "Invalid Discord socket index");
        let dir = runtime_dir()?;
        let root = dir.parent().unwrap();
        for folder in ["", "app/com.discordapp.Discord", "snap.discord"] {
            if let Ok(pipe) = Self::open(&root.join(folder).join(format!("discord-ipc-{index}"))) {
                identity.verify_session(socket_peercred(&pipe.0)?)?;
                return Ok(pipe);
            }
        }
        bail!("Discord socket unavailable")
    }

    pub fn cancel(&self) {
        let _ = self.0.shutdown(Shutdown::Both);
    }

    pub fn read(&self, buffer: &mut [u8], deadline: Option<Instant>) -> Result<usize> {
        self.read_inner(buffer, deadline, None)?
            .ok_or_else(|| anyhow::anyhow!("IPC read interrupted"))
    }

    pub fn read_or_wake(
        &self,
        buffer: &mut [u8],
        deadline: Option<Instant>,
        wake: &StopSignal,
    ) -> Result<Option<usize>> {
        self.read_inner(buffer, deadline, Some(wake))
    }

    fn read_inner(
        &self,
        buffer: &mut [u8],
        deadline: Option<Instant>,
        wake: Option<&StopSignal>,
    ) -> Result<Option<usize>> {
        while ready(&self.0, PollFlags::IN, deadline, wake)? {
            match self.0.as_ref().read(buffer) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) =>
                {
                    continue;
                }
                result => return Ok(Some(result?)),
            }
        }
        Ok(None)
    }

    pub(crate) fn write(&self, buffer: &[u8], deadline: Instant) -> Result<usize> {
        loop {
            ready(&self.0, PollFlags::OUT, Some(deadline), None)?;
            match self.0.as_ref().write(buffer) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) =>
                {
                    continue;
                }
                result => return Ok(result?),
            }
        }
    }
}

pub struct Listener {
    socket: UnixListener,
    path: PathBuf,
    _lock: File,
    identity: Identity,
    stop: StopSignal,
}

impl Listener {
    pub fn bind(name: &str, identity: Identity) -> Result<Self> {
        let path = PathBuf::from(name);
        ensure!(
            path.parent() == Some(runtime_dir()?.as_path()),
            "Unexpected listener directory"
        );
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(format!("{name}.lock"))?;
        lock.try_lock()?;
        // Only a dead listener can have left this pathname behind while unlocked.
        if let Err(e) = fs::remove_file(&path)
            && e.kind() != io::ErrorKind::NotFound
        {
            return Err(e.into());
        }
        let socket = UnixListener::bind(&path)?;
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            path,
            _lock: lock,
            identity,
            stop: StopSignal::new()?,
        })
    }

    pub fn stop_signal(&self) -> StopSignal {
        self.stop.clone()
    }

    pub fn accept(&mut self) -> Result<Pipe> {
        ensure!(
            ready(&self.socket, PollFlags::IN, None, Some(&self.stop))?,
            "Listener stopped"
        );
        let (stream, _) = self.socket.accept()?;
        self.identity.verify_peer(
            socket_peercred(&stream)?,
            &["crosshair-editor", "crosshair-engine"],
        )?;
        stream.set_nonblocking(true)?;
        Ok(Pipe(Arc::new(stream)))
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pair() -> (Pipe, Pipe) {
        let (left, right) = UnixStream::pair().unwrap();
        left.set_nonblocking(true).unwrap();
        right.set_nonblocking(true).unwrap();
        (Pipe(Arc::new(left)), Pipe(Arc::new(right)))
    }

    #[test]
    fn framing_round_trip_and_invalid_length() {
        let (a, b) = pair();
        a.write_message(&"example").unwrap();
        assert_eq!(b.read_message::<String>().unwrap(), "example");
        a.write_all(
            &u32::MAX.to_le_bytes(),
            Instant::now() + Duration::from_secs(1),
        )
        .unwrap();
        assert!(b.read_message::<String>().is_err());
    }

    #[test]
    fn wake_deadline_and_disconnect_interrupt_reads() {
        let (a, b) = pair();
        let wake = StopSignal::new().unwrap();
        wake.signal();
        assert_eq!(b.read_or_wake(&mut [0], None, &wake).unwrap(), None);
        wake.reset();
        a.write_all(&[1], Instant::now() + Duration::from_secs(1))
            .unwrap();
        assert!(b.read(&mut [0], Some(Instant::now())).is_err());
        assert_eq!(b.read(&mut [0], None).unwrap(), 1);
        a.cancel();
        assert_eq!(b.read(&mut [0], None).unwrap(), 0);
    }

    #[test]
    fn socket_requires_expected_image() {
        let (a, _) = pair();
        let peer = socket_peercred(&a.0).unwrap();
        let id = Identity::current().unwrap();
        id.verify_peer(peer, &[id.image.file_name().unwrap().to_str().unwrap()])
            .unwrap();
        assert!(id.verify_peer(peer, &["wrong-name"]).is_err());
    }
}
