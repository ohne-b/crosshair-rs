use std::{
    fs::{self, File},
    io::{Read, Seek, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use crosshair_core::{Id, protocol::PRODUCT_VERSION};
use rustix::{
    event::{PollFd, PollFlags, poll},
    fs::OFlags,
    process::{Pid, PidfdFlags, geteuid, getppid, pidfd_open},
};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use super::{Ready, RestartIntent, manifest, package};

const JOURNAL: &str = "current.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    job: Id,
    version: String,
    restart: RestartIntent,
}

pub struct Recovery {
    pub installed_version: Option<String>,
    pub restart: RestartIntent,
    pub succeeded: bool,
    pub error: Option<String>,
    job: Id,
}

pub struct VerifiedHandoff {
    root: PathBuf,
    journal: Journal,
    ready: Ready,
    _lock: File,
}

fn lock(root: &Path) -> Result<File> {
    let file = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(root.join("install.lock"))?;
    ensure!(file.metadata()?.is_file(), "Invalid installation lock");
    file.try_lock().context("Another update is in progress")?;
    Ok(file)
}

pub(super) fn prepare(
    root: &Path,
    ready: &Ready,
    restart: RestartIntent,
) -> Result<VerifiedHandoff> {
    let lock = lock(root)?;
    ensure!(
        !root.join(JOURNAL).try_exists()?,
        "An earlier update needs recovery"
    );
    let current = package::current()?;
    ensure!(
        ready.manifest.validate()? > manifest::release_version(&current.version)?,
        "Refusing a downgrade"
    );
    let mut file = ready.file.try_clone()?;
    file.rewind()?;
    let (bytes, sha256) =
        manifest::verify_setup(&mut file, &ready.manifest, &manifest::public_key()?, || {
            Ok(())
        })?;
    ensure!(
        bytes == ready.bytes && sha256 == ready.sha256,
        "The downloaded package changed"
    );
    Ok(VerifiedHandoff {
        root: root.to_owned(),
        journal: Journal {
            job: ready.job,
            version: ready.manifest.version.clone(),
            restart,
        },
        ready: Ready {
            job: ready.job,
            manifest: ready.manifest.clone(),
            file,
            bytes,
            sha256,
        },
        _lock: lock,
    })
}

fn backup(image: &Path, job: Id) -> PathBuf {
    image.with_file_name(format!(".crosshair-rs-{job}.AppImage"))
}

fn replace(image: &Path, staged: NamedTempFile, job: Id) -> Result<()> {
    let directory = File::open(image.parent().context("Missing AppImage directory")?)?;
    let previous = backup(image, job);
    fs::hard_link(image, &previous)?;
    if let Err(error) = directory
        .sync_all()
        .and_then(|_| staged.persist(image).map_err(|e| e.error))
    {
        let _ = fs::remove_file(previous);
        return Err(error.into());
    }
    if let Err(error) = directory.sync_all() {
        fs::rename(previous, image).context("Failed to restore the previous AppImage")?;
        return Err(error.into());
    }
    Ok(())
}

pub fn launch_handoff(handoff: VerifiedHandoff) -> Result<()> {
    let VerifiedHandoff {
        root,
        journal,
        ready,
        _lock,
    } = handoff;
    let image = package::current()?.image;
    let staged = image
        .as_deref()
        .map(|path| package::stage_image(path, &ready))
        .transpose()?;
    // Start the coordinator before replacing the running executable. It holds a
    // pidfd to the real parent and needs a one-byte commit from that parent.
    let mut helper = Command::new(std::env::current_exe()?)
        .args(["--update-helper", "restart", &ready.job.to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let result = (|| -> Result<()> {
        let mut signal = [0];
        let mut response = helper
            .stdout
            .take()
            .context("Missing coordinator response")?;
        ensure!(
            poll(
                &mut [PollFd::new(&response, PollFlags::IN)],
                Some(&Duration::from_secs(15).try_into()?)
            )? != 0,
            "Restart coordinator timed out"
        );
        response
            .read_exact(&mut signal)
            .context("Restart coordinator failed")?;
        ensure!(signal == [1], "Invalid restart response");
        let mut record = NamedTempFile::new_in(&root)?;
        serde_json::to_writer(&mut record, &journal)?;
        record.as_file().sync_all()?;
        let path = root.join(JOURNAL);
        record.persist_noclobber(&path)?;
        if let Err(error) = File::open(&root).and_then(|directory| directory.sync_all()) {
            fs::remove_file(path)?;
            return Err(error.into());
        }
        let installed = if let (Some(image), Some(staged)) = (image, staged) {
            package::appimage().and_then(|_| replace(&image, staged, ready.job))
        } else {
            package::install_deb(&ready)
        };
        if let Err(error) = installed {
            fs::remove_file(path)?;
            return Err(error);
        }
        helper
            .stdin
            .take()
            .context("Missing coordinator input")?
            .write_all(&[1])
            .context("Update installed. Restart crosshair-rs manually")?;
        Ok(())
    })();
    if result.is_err() {
        // The helper is exclusively our own child. Reap it on cancellation or
        // installation failure instead of leaving a zombie in the tray process.
        let _ = helper.kill();
        let _ = helper.wait();
    }
    result
}

fn exited(pid: Pid, timeout: Duration) -> Result<bool> {
    let file = pidfd_open(pid, PidfdFlags::empty())?;
    let mut descriptors = [PollFd::new(&file, PollFlags::IN)];
    Ok(poll(&mut descriptors, Some(&timeout.try_into()?))? != 0)
}

fn restart(image: Option<&Path>) -> Result<std::process::Child> {
    let mut command = if let Some(path) = image {
        let mut command = Command::new(path);
        command.arg("--engine");
        command
    } else {
        Command::new(package::ENGINE)
    };
    Ok(command
        .arg("--resume-update")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()?)
}

// The Slint window can outlive its engine while it drains the closing
// notification. A replacement editor would otherwise activate the old one.
fn wait_for_editor(lock: File, timeout: Duration) -> Result<()> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(()),
            Err(fs::TryLockError::WouldBlock) => {
                ensure!(
                    std::time::Instant::now() < deadline,
                    "Editor shutdown timed out"
                );
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(fs::TryLockError::Error(error)) => return Err(error.into()),
        }
    }
}

pub fn run_helper(arguments: &[String]) -> Result<()> {
    if arguments == ["deb"] {
        return package::unpack_deb();
    }
    ensure!(
        arguments.len() == 2 && arguments[0] == "restart" && !geteuid().is_root(),
        "Invalid restart request"
    );
    let job = Id::parse_str(&arguments[1])?;
    let parent = getppid().context("No update parent")?;
    let origin = fs::metadata(format!("/proc/{}/exe", parent.as_raw_nonzero()))?;
    let running = fs::metadata("/proc/self/exe")?;
    ensure!(
        (origin.dev(), origin.ino()) == (running.dev(), running.ino()),
        "Invalid update parent"
    );
    let image = package::current()?.image;
    let parent = pidfd_open(parent, PidfdFlags::empty())?;
    std::io::stdout().write_all(&[1])?;
    std::io::stdout().flush()?;
    let mut signal = [0];
    std::io::stdin().read_exact(&mut signal)?;
    ensure!(signal == [1], "Update aborted");
    let mut descriptors = [PollFd::new(&parent, PollFlags::IN)];
    ensure!(
        poll(&mut descriptors, Some(&Duration::from_secs(60).try_into()?))? != 0,
        "Restart timed out"
    );
    use crosshair_platform::identity::{editor_lock, instance_scope};
    wait_for_editor(
        editor_lock(&instance_scope("app")?)?,
        Duration::from_secs(30),
    )?;
    let child = restart(image.as_deref());
    // If the new image cannot start, restore the previous hard link. A healthy
    // engine removes that link after opening and saving the library.
    if let Some(image) = image {
        let old = backup(&image, job);
        let failed = match child {
            Ok(child) => exited(Pid::from_child(&child), Duration::from_secs(15))?,
            Err(_) => true,
        };
        if failed && old.try_exists()? {
            fs::rename(old, &image)?;
            restart(Some(&image))?;
        }
    } else {
        child?;
    }
    Ok(())
}

fn read_journal(root: &Path) -> Result<Option<Journal>> {
    let path = root.join(JOURNAL);
    if !path.try_exists()? {
        return Ok(None);
    }
    let file = package::locked_file(&path)?;
    ensure!(file.metadata()?.len() <= 4096, "Invalid update record");
    Ok(Some(serde_json::from_reader(file.take(4096))?))
}

pub fn recover(data: &Path) -> Result<Option<Recovery>> {
    let root = data.join("updates");
    private_directory(&root)?;
    let _lock = lock(&root)?;
    let journal = match read_journal(&root) {
        Ok(Some(journal)) => journal,
        Ok(None) => return Ok(None),
        Err(_) => {
            let preserved = root.join(format!("invalid-{}.json", Id::new_v4()));
            fs::rename(root.join(JOURNAL), preserved)?;
            eprintln!("Preserved a damaged update record. Check for updates again.");
            return Ok(None);
        }
    };
    let succeeded = journal.version == PRODUCT_VERSION;
    Ok(Some(Recovery {
        job: journal.job,
        restart: journal.restart,
        succeeded,
        installed_version: Some(PRODUCT_VERSION.into()),
        error: (!succeeded)
            .then(|| "The previous update was interrupted. Check for updates again.".into()),
    }))
}

pub fn acknowledge_recovery(data: &Path, recovery: &Recovery) -> Result<()> {
    let root = data.join("updates");
    let _lock = lock(&root)?;
    ensure!(
        read_journal(&root)?.is_some_and(|journal| journal.job == recovery.job),
        "Update record changed"
    );
    if recovery.succeeded
        && let Ok(image) = package::appimage()
    {
        let _ = fs::remove_file(backup(&image, recovery.job));
    }
    fs::remove_file(root.join(JOURNAL))?;
    clean_job(&root, recovery.job);
    Ok(())
}

pub(super) fn private_directory(path: &Path) -> Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)?;
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_dir() && meta.uid() == geteuid().as_raw(),
        "Invalid update directory"
    );
    if meta.mode() & 0o077 != 0 {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

pub(super) fn clean_job(root: &Path, job: Id) {
    let directory = root.join(job.to_string());
    if fs::symlink_metadata(&directory).is_ok_and(|meta| meta.is_dir()) {
        let _ = fs::remove_file(directory.join(package::DOWNLOAD));
        let _ = fs::remove_dir(directory);
    }
}

pub(super) fn clean_orphans(root: &Path) -> Result<()> {
    let _lock = lock(root)?;
    let keep = read_journal(root)?.map(|journal| journal.job);
    for entry in fs::read_dir(root)?.take(256) {
        if let Some(job) = entry?
            .file_name()
            .to_str()
            .and_then(|n| Id::parse_str(n).ok())
            && Some(job) != keep
        {
            clean_job(root, job);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_preserves_old_image_until_startup_is_acknowledged() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("an image.AppImage");
        fs::write(&image, b"old").unwrap();
        let other = Id::new_v4();
        let mut staged = NamedTempFile::new_in(dir.path()).unwrap();
        staged.write_all(b"new").unwrap();
        replace(&image, staged, other).unwrap();
        assert_eq!(fs::read(&image).unwrap(), b"new");
        assert_eq!(fs::read(backup(&image, other)).unwrap(), b"old");
    }

    #[test]
    fn interrupted_install_restores_intent_and_preserves_owned_download_until_ack() {
        let data = tempfile::tempdir().unwrap();
        let root = data.path().join("updates");
        private_directory(&root).unwrap();
        let record = Journal {
            job: Id::new_v4(),
            version: "65535.0.0".into(),
            restart: RestartIntent {
                visible: false,
                reopen_editor: true,
            },
        };
        fs::write(root.join(JOURNAL), serde_json::to_vec(&record).unwrap()).unwrap();
        let job = root.join(record.job.to_string());
        fs::create_dir(&job).unwrap();
        fs::write(job.join(package::DOWNLOAD), b"fixture").unwrap();
        let recovery = recover(data.path()).unwrap().unwrap();
        assert!(!recovery.succeeded);
        assert!(!recovery.restart.visible && recovery.restart.reopen_editor);
        clean_orphans(&root).unwrap();
        assert!(job.exists());
        acknowledge_recovery(data.path(), &recovery).unwrap();
        assert!(!job.exists());
        assert!(recover(data.path()).unwrap().is_none());
    }

    #[test]
    fn restart_waits_for_the_previous_editor_to_release_its_instance() {
        let path = NamedTempFile::new().unwrap();
        path.as_file().try_lock().unwrap();
        assert!(wait_for_editor(path.reopen().unwrap(), Duration::ZERO).is_err());
        let next = path.reopen().unwrap();
        let retiring = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            drop(path);
        });
        wait_for_editor(next, Duration::from_secs(5)).unwrap();
        retiring.join().unwrap();
    }

    #[test]
    fn corrupt_journal_does_not_block_startup_or_discard_evidence() {
        let data = tempfile::tempdir().unwrap();
        let root = data.path().join("updates");
        private_directory(&root).unwrap();
        fs::write(root.join(JOURNAL), b"{").unwrap();
        assert!(recover(data.path()).unwrap().is_none());
        assert!(
            fs::read_dir(root)
                .unwrap()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with("invalid-"))
        );
    }

    #[test]
    fn cleanup_preserves_unrelated_files_and_symlink_targets() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("keep");
        fs::create_dir(&real).unwrap();
        fs::write(real.join(package::DOWNLOAD), b"keep").unwrap();
        std::os::unix::fs::symlink(&real, dir.path().join(Id::new_v4().to_string())).unwrap();
        clean_orphans(dir.path()).unwrap();
        assert!(real.join(package::DOWNLOAD).exists());
    }
}
