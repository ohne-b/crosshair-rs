use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND},
        System::{Com::CoTaskMemFree, Registry::*},
        UI::Shell::{FOLDERID_LocalAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
    },
    core::HSTRING,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Stable,
    Preview,
}

#[derive(Debug)]
pub struct Installation {
    pub channel: Channel,
    pub directory: PathBuf,
    pub version: String,
}

pub fn local_app_data() -> Result<PathBuf> {
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_LocalAppData, KF_FLAG_DEFAULT, None)
            .context("Windows local app data is unavailable")?;
        let folder = OsString::from_wide(path.as_wide());
        CoTaskMemFree(Some(path.0.cast()));
        Ok(PathBuf::from(folder))
    }
}

impl Channel {
    pub fn name(self) -> &'static str {
        match self {
            Self::Stable => "crosshair-rs",
            Self::Preview => "crosshair-rs.Preview",
        }
    }

    pub fn widget_family(self) -> &'static str {
        match self {
            Self::Stable => "OhneB.crosshair-rs.GameBar_0c0cqzve6jhp6",
            Self::Preview => "OhneB.crosshair-rs.GameBar.Preview_0c0cqzve6jhp6",
        }
    }

    pub fn data_folder(self) -> &'static str {
        match self {
            Self::Stable => "Desktop",
            Self::Preview => "Desktop.Preview",
        }
    }

    pub fn installation(self) -> Result<Option<Installation>> {
        let key = format!(
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{}",
            self.name()
        );
        let Some(directory) = registry_string(HKEY_LOCAL_MACHINE, &key, "InstallLocation")? else {
            return Ok(None);
        };
        let directory = PathBuf::from(directory);
        ensure!(
            directory.is_absolute(),
            "The installed application directory is invalid"
        );
        let version = registry_string(HKEY_LOCAL_MACHINE, &key, "DisplayVersion")?
            .context("The installed application version is missing")?;
        Ok(Some(Installation {
            channel: self,
            directory,
            version,
        }))
    }
}

impl Installation {
    fn contains(&self, image: &Path) -> bool {
        let Some(parent) = image.parent() else {
            return false;
        };
        matches!(
            image.file_name().and_then(|name| name.to_str()),
            Some("crosshair-engine.exe" | "crosshair-editor.exe")
        ) && self
            .directory
            .canonicalize()
            .is_ok_and(|directory| parent == directory)
    }
}

pub fn current_installation() -> Result<Option<Installation>> {
    let image = std::env::current_exe()?.canonicalize()?;
    for channel in [Channel::Stable, Channel::Preview] {
        if let Some(installation) = channel.installation()?
            && installation.contains(&image)
        {
            return Ok(Some(installation));
        }
    }
    Ok(None)
}

pub fn registry_string(hive: HKEY, key: &str, name: &str) -> Result<Option<String>> {
    let mut data = vec![0u16; 32_768];
    let mut bytes = (data.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            hive,
            &HSTRING::from(key),
            &HSTRING::from(name),
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
        return Ok(None);
    }
    status.ok()?;
    ensure!(
        bytes >= 2 && bytes.is_multiple_of(2),
        "Invalid Windows registry string"
    );
    let value = String::from_utf16(&data[..bytes as usize / 2 - 1])?;
    ensure!(!value.contains('\0'), "Invalid Windows registry string");
    Ok(Some(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_desktop_executables_in_the_registered_directory_match() -> Result<()> {
        let root = std::env::current_dir()?.canonicalize()?;
        let app = Installation {
            channel: Channel::Stable,
            directory: root.clone(),
            version: "1.0.0".into(),
        };
        assert!(app.contains(&root.join("crosshair-editor.exe")));
        assert!(app.contains(&root.join("crosshair-engine.exe")));
        assert!(!app.contains(&root.join("source").join("crosshair-engine.exe")));
        assert!(!app.contains(&root.join("desktop-user.exe")));
        assert_ne!(
            Channel::Preview.widget_family(),
            Channel::Stable.widget_family()
        );
        assert_ne!(
            Channel::Preview.data_folder(),
            Channel::Stable.data_folder()
        );
        Ok(())
    }
}
