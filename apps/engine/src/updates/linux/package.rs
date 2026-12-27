use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{Read, Seek, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::{Context, Result, bail, ensure};
use crosshair_core::protocol::PRODUCT_VERSION;
use rustix::{fs::OFlags, process::geteuid};
use tempfile::NamedTempFile;

use super::{
    Ready,
    manifest::{self, Manifest},
};

pub const DOWNLOAD: &str = "package";
pub const ENGINE: &str = "/usr/lib/crosshair-rs/crosshair-engine";

pub struct Installation {
    pub version: String,
    pub image: Option<PathBuf>,
}

pub fn release_build() -> bool {
    option_env!("CROSSHAIR_LINUX_CHANNEL") == Some("release")
}

pub fn is_deb() -> bool {
    env::current_exe().is_ok_and(|path| path == Path::new(ENGINE))
}

pub fn current() -> Result<Installation> {
    ensure!(
        release_build(),
        "Updates are available in release builds only"
    );
    let image = if is_deb() {
        check_deb(PRODUCT_VERSION)?;
        None
    } else {
        Some(appimage()?)
    };
    Ok(Installation {
        version: PRODUCT_VERSION.into(),
        image,
    })
}

pub fn locked_file(path: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(path)?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.uid() == geteuid().as_raw(),
        "Invalid update file"
    );
    file.try_lock_shared()?;
    Ok(file)
}

// A running image can be renamed, moved or replaced. Only touch the original
// inode recorded by our AppRun, never a later occupant of the same path.
pub fn appimage() -> Result<PathBuf> {
    let path = PathBuf::from(
        env::var_os("APPIMAGE")
            .context("Open the installed .deb or original AppImage to update")?,
    );
    let mount = PathBuf::from(env::var_os("APPDIR").context("Missing AppImage mount")?);
    ensure!(
        path.is_absolute()
            && mount.is_absolute()
            && env::current_exe()? == mount.join(ENGINE.trim_start_matches('/')),
        "The running application does not match the mounted AppImage"
    );
    // Replacement and restart both use this pathname. A different user must
    // not be able to exchange a directory component between those operations.
    for parent in path.ancestors().skip(1) {
        let meta = fs::symlink_metadata(parent)?;
        ensure!(
            meta.is_dir()
                && (meta.uid() == 0 || meta.uid() == geteuid().as_raw())
                && (meta.mode() & 0o022 == 0 || meta.mode() & 0o1000 != 0),
            "Move the AppImage to a private directory before updating"
        );
    }
    let mut image =
        locked_file(&path).context("Reopen a writable copy of the AppImage to update")?;
    let meta = image.metadata()?;
    let expected = format!("{}:{}", meta.dev(), meta.ino());
    let mut header = [0; 11];
    image.read_exact(&mut header)?;
    ensure!(
        meta.mode() & 0o022 == 0
            && &header[..4] == b"\x7fELF"
            && &header[8..] == b"AI\x02"
            && env::var("CROSSHAIR_IMAGE_ID").as_deref() == Ok(expected.as_str()),
        "The AppImage changed. Reopen it before updating"
    );
    Ok(path)
}

pub fn stage_image(image: &Path, ready: &Ready) -> Result<NamedTempFile> {
    let mut file = NamedTempFile::new_in(image.parent().context("Missing AppImage directory")?)
        .context("The AppImage location is read-only. Move it to a writable directory and retry")?;
    let mut source = ready.file.try_clone()?;
    source.rewind()?;
    std::io::copy(&mut source.take(manifest::MAX_PACKAGE + 1), &mut file)?;
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(0o755))?;
    file.as_file().sync_all()?;
    file.rewind()?;
    let (size, hash) = manifest::verify_setup(
        file.as_file_mut(),
        &ready.manifest,
        &manifest::public_key()?,
        || Ok(()),
    )?;
    ensure!(
        size == ready.bytes && hash == ready.sha256,
        "The staged AppImage changed"
    );
    Ok(file)
}

fn deb_version(version: &str) -> String {
    version.replace('-', "~")
}

fn check_deb(version: &str) -> Result<()> {
    let owner = Command::new("/usr/bin/dpkg-query")
        .args(["-S", ENGINE])
        .output()?;
    ensure!(
        owner.status.success()
            && owner.stdout == format!("{}: {ENGINE}\n", manifest::PACKAGE_NAME).as_bytes(),
        "The running engine is not owned by the Debian package"
    );
    let output = Command::new("/usr/bin/dpkg-query")
        .args([
            "-W",
            "-f=${Status} ${Version} ${Architecture}",
            manifest::PACKAGE_NAME,
        ])
        .output()?;
    ensure!(
        output.status.success()
            && output.stdout
                == format!("install ok installed {} amd64", deb_version(version)).as_bytes(),
        "The installed Debian package changed. Reopen crosshair-rs"
    );
    Ok(())
}

pub fn install_deb(ready: &Ready) -> Result<()> {
    let mut child = Command::new("/usr/bin/pkexec")
        .args(["--disable-internal-agent", ENGINE, "--update-helper", "deb"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("A desktop authorization agent and pkexec are required for updates")?;
    let result = (|| -> Result<()> {
        let mut writer = child.stdin.take().context("Missing installer input")?;
        let data = serde_json::to_vec(&ready.manifest)?;
        writer.write_all(&(data.len() as u64).to_le_bytes())?;
        writer.write_all(&data)?;
        let mut file = ready.file.try_clone()?;
        file.rewind()?;
        std::io::copy(&mut file.take(manifest::MAX_PACKAGE + 1), &mut writer)?;
        Ok(())
    })();
    match child.wait()?.code() {
        Some(0) => {
            result?;
            check_deb(&ready.manifest.version)
        }
        Some(126) => bail!("Update cancelled"),
        Some(127) => bail!("Administrator authentication was unavailable"),
        _ => bail!(
            "The Debian package could not be installed. Check the package manager before retrying"
        ),
    }
}

// The privileged process never opens a caller-supplied path. Authenticate a
// root-owned copy before dpkg inspects it and retain it throughout installation.
pub fn unpack_deb() -> Result<()> {
    ensure!(
        geteuid().is_root() && is_deb() && release_build(),
        "Invalid Debian installer context"
    );
    check_deb(PRODUCT_VERSION)?;
    let mut input = std::io::stdin().lock();
    let mut length = [0; 8];
    input.read_exact(&mut length)?;
    let length = u64::from_le_bytes(length);
    ensure!(length <= manifest::MAX_MANIFEST, "Oversized manifest");
    let mut bytes = vec![0; length as usize];
    input.read_exact(&mut bytes)?;
    let update = Manifest::parse(&bytes)?;
    ensure!(
        update.validate()? > manifest::release_version(PRODUCT_VERSION)?,
        "Refusing a downgrade"
    );
    let dir = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/var/tmp")?;
    let path = dir.path().join("crosshair-rs.deb");
    let mut file = File::create_new(&path)?;
    std::io::copy(&mut input.take(manifest::MAX_PACKAGE + 1), &mut file)?;
    file.rewind()?;
    manifest::verify_setup(&mut file, &update, &manifest::public_key()?, || Ok(()))?;
    let details = Command::new("/usr/bin/dpkg-deb")
        .args([
            "--show",
            "--showformat=${Package} ${Version} ${Architecture}",
        ])
        .arg(&path)
        .output()?;
    let expected = format!(
        "{} {} amd64",
        manifest::PACKAGE_NAME,
        deb_version(&update.version)
    );
    ensure!(
        details.status.success() && details.stdout == expected.as_bytes(),
        "Unexpected Debian package"
    );
    let status = Command::new("/usr/bin/apt-get")
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env("DEBIAN_FRONTEND", "noninteractive")
        .args(["--assume-yes", "--no-remove", "--only-upgrade", "install"])
        .arg(path)
        .stdin(Stdio::null())
        .status()?;
    ensure!(status.success(), "Debian package upgrade failed");
    check_deb(&update.version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deb_prereleases_sort_before_the_stable_version() {
        assert_eq!(deb_version("1.2.3-rc.2"), "1.2.3~rc.2");
        assert_eq!(deb_version("1.2.3"), "1.2.3");
    }

    #[test]
    fn download_cannot_be_a_symlink() {
        let directory = tempfile::tempdir().unwrap();
        let data = directory.path().join("data");
        let alias = directory.path().join("alias");
        fs::write(&data, b"example").unwrap();
        std::os::unix::fs::symlink(&data, &alias).unwrap();
        assert!(locked_file(&alias).is_err());
        assert!(locked_file(&data).is_ok());
    }
}
