pub(crate) mod session;

use super::*;
use crosshair_platform::desktop::{channel, config_home};
use std::{fs, io::Write, path::Path};

pub(super) fn editor_path() -> Result<PathBuf> {
    Ok(match std::env::var_os("APPIMAGE") {
        Some(path) => path.into(),
        None => std::env::current_exe()?.with_file_name("crosshair-editor"),
    })
}

fn startup_path() -> Result<PathBuf> {
    let name = match channel() {
        "release" => "crosshair-rs.desktop",
        "preview" => "crosshair-rs-preview.desktop",
        _ => "crosshair-rs-source.desktop",
    };
    Ok(config_home()?.join("autostart").join(name))
}

fn read_entry(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(data) => Ok(Some(data)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn startup_command(data: &str, honor_gnome: bool) -> Option<&str> {
    let mut application = false;
    let mut command = None;
    for line in data
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != "[Desktop Entry]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
    {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match (key.trim(), value.trim()) {
            ("Hidden", "true") => return None,
            ("X-GNOME-Autostart-enabled", "false") if honor_gnome => return None,
            ("Type", "Application") => application = true,
            ("Exec", value) if !value.is_empty() => command = Some(value),
            _ => {}
        }
    }
    command.filter(|_| application)
}

pub fn read_startup() -> Result<bool> {
    let entry = read_entry(&startup_path()?)?;
    let gnome = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| {
        desktop
            .split(':')
            .any(|name| name.eq_ignore_ascii_case("GNOME"))
    });
    Ok(entry.is_some_and(|data| startup_command(&data, gnome).is_some()))
}

fn quote_exec(path: &str) -> Result<String> {
    ensure!(
        path.starts_with('/') && !path.chars().any(char::is_control),
        "Invalid autostart executable"
    );
    let mut quoted = String::from("\"");
    for c in path.chars() {
        match c {
            '\\' => quoted.push_str(r"\\\\"),
            '"' | '$' | '\u{60}' => {
                quoted.push_str(r"\\");
                quoted.push(c);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    Ok(quoted)
}

fn write_entry(path: &Path, data: Option<&str>) -> Result<()> {
    let Some(data) = data else {
        return Ok(fs::remove_file(path)?);
    };
    let dir = path.parent().context("No autostart directory")?;
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(data.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

pub(super) fn apply_startup(enabled: bool) -> Result<impl FnOnce() -> Result<()>> {
    let command = if enabled {
        let (executable, flag) = match std::env::var_os("APPIMAGE") {
            Some(path) => (PathBuf::from(path), " --engine"),
            None => (std::env::current_exe()?, ""),
        };
        let exe = quote_exec(
            executable
                .to_str()
                .context("Autostart requires a UTF-8 path")?,
        )?;
        Some(format!("{exe}{flag} --startup"))
    } else {
        None
    };
    update_entry(startup_path()?, command)
}

fn update_entry(path: PathBuf, command: Option<String>) -> Result<impl FnOnce() -> Result<()>> {
    let previous = read_entry(&path)?;
    // Enabling must work on GNOME and disabling must also work on desktops
    // that ignore GNOME's per-entry switch.
    let current = previous
        .as_deref()
        .and_then(|data| startup_command(data, command.is_some()));
    let changed = current != command.as_deref();
    let next = command.map(|exec| {
        format!(
            "[Desktop Entry]\nType=Application\nName=Crosshair-RS\nExec={exec}\nTerminal=false\n"
        )
    });
    if changed {
        write_entry(&path, next.as_deref())?;
    }
    // A boolean cannot restore a disabled entry or a previous AppImage location.
    Ok(move || {
        if changed {
            ensure!(
                read_entry(&path)? == next,
                "Autostart entry changed during save"
            );
            write_entry(&path, previous.as_deref())?;
        }
        Ok(())
    })
}

pub fn open_uninstaller() -> Result<()> {
    bail!("Use the system package manager or remove the AppImage to uninstall crosshair-rs")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTRY: &str = "[Desktop Entry]\nType=Application\nExec=/old --startup\n";

    #[test]
    fn only_the_main_application_entry_controls_startup() {
        for data in [
            "",
            "Type=Application\nExec=/app",
            "[Desktop Entry]\nType=Application\nExec= ",
            "[Desktop Entry]\nType=Link\nExec=/app",
        ] {
            assert_eq!(startup_command(data, true), None);
        }
        for disabled in ["Hidden = true", "X-GNOME-Autostart-enabled=false"] {
            assert_eq!(startup_command(&format!("{ENTRY}{disabled}"), true), None);
        }
        let actions = format!("{ENTRY}[Desktop Action Edit]\nExec=/editor\nHidden=true");
        assert_eq!(startup_command(&actions, true), Some("/old --startup"));
    }

    #[test]
    fn disabling_startup_also_covers_non_gnome_desktops() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("test.desktop");
        let entry = format!("{ENTRY}X-GNOME-Autostart-enabled=false\n");
        assert_eq!(startup_command(&entry, false), Some("/old --startup"));
        fs::write(&path, &entry)?;
        let rollback = update_entry(path.clone(), None)?;
        assert!(!path.try_exists()?);
        rollback()?;
        assert_eq!(fs::read_to_string(path)?, entry);
        Ok(())
    }

    #[test]
    fn failed_save_restores_previous_registration() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("autostart/test.desktop");
        let new = "/new --engine --startup";
        let rollback = update_entry(path.clone(), Some(new.into()))?;
        assert_eq!(
            startup_command(&fs::read_to_string(&path)?, true),
            Some(new)
        );
        rollback()?;
        assert!(!path.try_exists()?);

        for previous in [ENTRY.to_owned(), format!("{ENTRY}Hidden=true\n")] {
            fs::write(&path, &previous)?;
            let rollback = update_entry(path.clone(), Some(new.into()))?;
            assert_eq!(
                startup_command(&fs::read_to_string(&path)?, true),
                Some(new)
            );
            rollback()?;
            assert_eq!(fs::read_to_string(&path)?, previous);
        }
        fs::write(&path, ENTRY)?;
        let rollback = update_entry(path.clone(), None)?;
        assert!(!path.try_exists()?);
        rollback()?;
        assert_eq!(fs::read_to_string(path)?, ENTRY);
        Ok(())
    }

    #[test]
    fn preserve_desktop_customizations_and_intervening_edits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("test.desktop");
        let customized = format!("{ENTRY}X-GNOME-Autostart-Delay=5\n");
        fs::write(&path, &customized)?;
        let _unchanged = update_entry(path.clone(), Some("/old --startup".into()))?;
        assert_eq!(fs::read_to_string(&path)?, customized);
        let rollback = update_entry(path.clone(), None)?;
        fs::write(&path, ENTRY)?;
        assert!(rollback().is_err());
        assert_eq!(fs::read_to_string(path)?, ENTRY);
        Ok(())
    }

    #[test]
    fn desktop_entry_quotes_reserved_characters() {
        assert_eq!(
            super::quote_exec("/my app/100%").unwrap(),
            "\"/my app/100%%\""
        );
        assert!(super::quote_exec("/app\nTerminal=true").is_err());
        assert!(super::quote_exec("relative").is_err());
    }
}
