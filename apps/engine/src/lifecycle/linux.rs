pub(crate) mod session;

use super::*;
use crosshair_platform::desktop::{channel, config_home};
use std::fs;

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

pub fn read_startup() -> Result<bool> {
    match fs::read_to_string(startup_path()?) {
        Ok(data) => Ok(!data.lines().any(|line| line.trim() == "Hidden=true")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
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

pub(super) fn request_startup(enabled: Option<bool>) -> Result<bool> {
    let previous = read_startup()?;
    let Some(enabled) = enabled else {
        return Ok(previous);
    };
    let path = startup_path()?;
    if enabled {
        use std::io::Write;
        let (executable, flag) = match std::env::var_os("APPIMAGE") {
            Some(path) => (PathBuf::from(path), " --engine"),
            None => (std::env::current_exe()?, ""),
        };
        let exe = quote_exec(
            executable
                .to_str()
                .context("Autostart requires a UTF-8 path")?,
        )?;
        let dir = path.parent().context("No autostart directory")?;
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        writeln!(
            file,
            "[Desktop Entry]\nType=Application\nName=Crosshair-RS\nExec={exe}{flag} --startup\nTerminal=false"
        )?;
        file.as_file().sync_all()?;
        file.persist(path)?;
    } else if previous {
        fs::remove_file(path)?;
    }
    Ok(previous)
}

pub fn open_uninstaller() -> Result<()> {
    bail!("Use the system package manager or remove the AppImage to uninstall crosshair-rs")
}

#[cfg(test)]
mod tests {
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
