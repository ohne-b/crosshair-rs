use std::{
    env,
    fs::{self, File},
    io::{self, Read},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use rustix::{net::UCred, process::getuid};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug)]
pub struct Identity {
    pub image: PathBuf,
    session: Option<u32>,
}

impl Identity {
    pub fn current() -> Result<Self> {
        Ok(Self {
            image: env::current_exe()?,
            session: audit_session(Path::new("/proc/self"))?,
        })
    }

    pub(super) fn verify_session(&self, peer: UCred) -> Result<PathBuf> {
        ensure!(peer.uid == getuid(), "IPC peer belongs to another user");
        let process = PathBuf::from(format!("/proc/{}", peer.pid.as_raw_nonzero()));
        // The user service manager can start desktop applications outside
        // an audit session. Compare IDs only if the kernel assigned both.
        if let (Some(ours), Some(theirs)) = (self.session, audit_session(&process)?) {
            ensure!(ours == theirs, "IPC peer belongs to another login session");
        }
        Ok(process)
    }

    pub(super) fn verify_peer(&self, peer: UCred, allowed: &[&str]) -> Result<()> {
        let image = self.verify_session(peer)?.join("exe");
        let actual = fs::read_link(&image)?;
        let name = actual
            .file_name()
            .and_then(|s| s.to_str())
            .context("Missing peer executable")?;
        ensure!(allowed.contains(&name), "Unexpected IPC executable");
        let expected = self.image.with_file_name(name);
        let ours = File::open(expected)?;
        let theirs = File::open(image)?;
        let (a, b) = (ours.metadata()?, theirs.metadata()?);
        if (a.dev(), a.ino()) != (b.dev(), b.ino()) {
            // AppImage mounts a different read-only tree on each launch. Authenticate
            // the running binary against our own sibling, never an advertised path.
            ensure!(
                env::var_os("APPIMAGE").is_some()
                    && a.len() == b.len()
                    && identical_images(ours, theirs)?,
                "IPC peer is from a different installation"
            );
        }
        Ok(())
    }
}

// AppImage mounts can return different-sized reads. Compare the actual
// bytes in bounded chunks without hashing both executables on each launch.
fn identical_images(mut expected: impl Read, mut peer: impl Read) -> io::Result<bool> {
    let mut left = vec![0; 64 * 1024];
    let mut right = vec![0; left.len()];
    loop {
        let n = expected.read(&mut left)?;
        if n == 0 {
            return Ok(peer.read(&mut right[..1])? == 0);
        }
        peer.read_exact(&mut right[..n])?;
        if left[..n] != right[..n] {
            return Ok(false);
        }
    }
}

fn audit_session(process: &Path) -> Result<Option<u32>> {
    match fs::read_to_string(process.join("sessionid")) {
        Ok(id) => Ok(Some(id.trim().parse()?).filter(|&id| id != u32::MAX)),
        // Some kernels omit the audit subsystem. Keep separate endpoints per
        // graphical session even when the kernel cannot supply a login ID.
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    }
}

pub fn runtime_dir() -> Result<PathBuf> {
    let root = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .context("XDG_RUNTIME_DIR must be an absolute path")?;
    check_private(&root)?;
    let dir = root.join("crosshair-rs");
    if let Err(e) = fs::DirBuilder::new().mode(0o700).create(&dir)
        && e.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(e.into());
    }
    check_private(&dir)?;
    Ok(dir)
}

fn check_private(path: &Path) -> Result<()> {
    let info = fs::symlink_metadata(path)?;
    ensure!(
        info.is_dir() && info.uid() == getuid().as_raw() && info.mode() & 0o077 == 0,
        "Expected a private runtime directory owned by this user"
    );
    Ok(())
}

pub fn instance_scope(scope: &str) -> Result<String> {
    ensure!(
        !scope.is_empty()
            && scope.len() <= 64
            && scope
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-'),
        "Invalid IPC scope"
    );
    let session = ["WAYLAND_DISPLAY", "DISPLAY", "XDG_SESSION_ID"]
        .into_iter()
        .filter_map(env::var_os)
        .find(|value| !value.is_empty())
        .unwrap_or_default();
    let mut hash = Sha256::new();
    hash.update(scope);
    hash.update([0]);
    hash.update(session.as_encoded_bytes());
    Ok(format!(
        "{}-{:x}",
        super::desktop::channel(),
        u128::from_le_bytes(hash.finalize()[..16].try_into().unwrap())
    ))
}

/// Shared by the editor and the update coordinator during process handoff.
pub fn editor_lock(instance: &str) -> Result<File> {
    ensure!(
        instance
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-'),
        "Invalid editor instance"
    );
    Ok(File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(runtime_dir()?.join(format!("{instance}.editor.lock")))?)
}

pub fn control_pipe_name(scope: &str) -> Result<String> {
    let path = runtime_dir()?.join(instance_scope(scope)?);
    Ok(path
        .to_str()
        .context("Runtime directory must be UTF-8")?
        .into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_mounts_must_match_through_the_last_byte() {
        let expected = vec![42u8; 130_000];
        let (prefix, tail) = expected.split_at(101);
        assert!(identical_images(prefix.chain(tail), &expected[..]).unwrap());
        assert!(identical_images(&expected[..], prefix.chain(tail)).unwrap());
        let mut changed = expected.clone();
        *changed.last_mut().unwrap() ^= 1;
        assert!(!identical_images(&expected[..], &changed[..]).unwrap());
        assert!(!identical_images(prefix, &expected[..]).unwrap());
        assert!(identical_images(&expected[..], prefix).is_err());
    }

    #[test]
    fn scope_is_bounded_and_cannot_escape_runtime_directory() {
        for name in ["", "a.b", "../path", &"x".repeat(65)] {
            assert!(instance_scope(name).is_err());
        }
        assert_ne!(
            instance_scope("app").unwrap(),
            instance_scope("test").unwrap()
        );
    }
}
