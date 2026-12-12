use std::{os::windows::process::CommandExt, path::PathBuf, process::Command};

use anyhow::{Context, Result, bail, ensure};
use crosshair_core::protocol::{Command as RequestCommand, Reply, Request, ServerMessage};
use crosshair_platform::desktop::{Channel, current_installation, local_app_data, registry_string};
use crosshair_platform::{
    identity::{Identity, control_pipe_name, wide},
    pipe::Pipe,
};
use windows::{
    Win32::{
        Foundation::HWND,
        System::Registry::*,
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{HSTRING, PCWSTR, w},
};

#[derive(Default)]
pub struct Options {
    pub scope: String,
    pub test_data: Option<PathBuf>,
    pub no_input: bool,
    pub configure_startup: Option<bool>,
    pub startup: bool,
    pub restore_visibility: bool,
    pub command: Option<RequestCommand>,
    pub reply_file: Option<PathBuf>,
}

impl Options {
    pub fn parse(arguments: &[String]) -> Result<Self> {
        let mut options = Self {
            scope: "app".into(),
            ..Default::default()
        };
        let mut arguments = arguments.iter();
        while let Some(argument) = arguments.next() {
            match argument.as_str() {
                "--ipc-scope" => {
                    options.scope = arguments.next().context("Missing IPC scope")?.clone()
                }
                "--test-data-dir" => {
                    options.test_data =
                        Some(arguments.next().context("Missing test directory")?.into())
                }
                "--no-input" => options.no_input = true,
                "--configure-startup" => {
                    options.configure_startup = Some(
                        arguments
                            .next()
                            .context("Missing startup setting")?
                            .parse()
                            .context("Startup must be true or false")?,
                    );
                }
                "--startup" => options.startup = true,
                "--resume-update" => {} // Normal startup recovers the durable update journal.
                "--restore-visibility" => options.restore_visibility = true,
                "--command" => {
                    options.command = Some(serde_json::from_str(
                        arguments.next().context("Missing command JSON")?,
                    )?)
                }
                "--reply-file" => {
                    options.reply_file =
                        Some(arguments.next().context("Missing reply path")?.into())
                }
                _ => bail!("Unknown engine argument: {argument}"),
            }
        }
        ensure!(
            options.scope != "app" || options.test_data.is_none(),
            "Test storage requires an isolated IPC scope"
        );
        ensure!(
            !options.no_input || options.test_data.is_some(),
            "Disabled input requires isolated test storage"
        );
        ensure!(
            options.configure_startup.is_none() || options.command.is_none(),
            "Startup configuration cannot include another command"
        );
        control_pipe_name(&options.scope)?;
        Ok(options)
    }

    pub fn existing(&self, identity: &Identity) -> Result<bool> {
        let pipe = Pipe::connect(
            &control_pipe_name(&self.scope)?,
            identity,
            &["crosshair-engine.exe"],
        );
        if self.command.is_none() {
            return Ok(pipe.is_ok());
        }
        let pipe = pipe.context("The engine is not running or could not authenticate")?;
        pipe.write_message(&Request::new(1, self.command.clone().unwrap()))?;
        loop {
            if let ServerMessage::Response(response) = pipe.read_message()? {
                let json = serde_json::to_string_pretty(&response)?;
                if let Some(path) = &self.reply_file {
                    std::fs::write(path, &json)?;
                } else {
                    println!("{json}");
                }
                if let Err(error) = response.result {
                    bail!("{}", error.message);
                }
                return Ok(true);
            }
        }
    }

    pub fn open_editor(&self) -> Result<()> {
        let executable = std::env::current_exe()?.with_file_name("crosshair-editor.exe");
        ensure!(executable.is_file(), "The editor executable is missing");
        let mut process = Command::new(executable);
        process.creation_flags(0x0800_0000);
        if self.scope != "app" {
            process.args(["--ipc-scope", &self.scope]);
        }
        if let Some(path) = &self.test_data {
            process.arg("--test-data-dir").arg(path);
        }
        if self.no_input {
            process.arg("--no-input");
        }
        process.spawn().context("The editor could not start")?;
        Ok(())
    }
}

fn request_startup(enabled: Option<bool>) -> Result<bool> {
    let Some(app) = current_installation()? else {
        ensure!(
            enabled == Some(false),
            "Launch at sign-in is available in the installed desktop app"
        );
        return Ok(false);
    };
    let key = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let name = app.channel.name();
    let command = format!(
        r#""{}" --startup"#,
        app.directory.join("crosshair-engine.exe").display()
    );
    let existing = registry_string(HKEY_CURRENT_USER, key, name)?;
    let registered = existing
        .as_ref()
        .is_some_and(|s| s.eq_ignore_ascii_case(&command));
    let approved = startup_approved(name)?;
    ensure!(
        enabled != Some(true) || approved,
        "Windows disabled launch at sign-in. Enable crosshair-rs in Windows Settings > Apps > Startup."
    );
    ensure!(
        enabled != Some(true) || existing.is_none() || registered,
        "The existing startup command belongs to another location. Run setup again."
    );
    let was_enabled = registered && approved;
    if let Some(enabled) = enabled
        && enabled != was_enabled
    {
        let value = wide(&command);
        unsafe {
            if enabled {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    &HSTRING::from(key),
                    &HSTRING::from(name),
                    REG_SZ.0,
                    Some(value.as_ptr().cast()),
                    (value.len() * 2) as u32,
                )
                .ok()?;
            } else {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name))
                    .ok()?;
            }
        }
    }
    Ok(was_enabled)
}

fn startup_approved(name: &str) -> Result<bool> {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
    // Windows owns this preference. Read the known formats and leave unknown ones untouched.
    let mut value = [0u8; 12];
    let mut bytes = value.len() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"),
            &HSTRING::from(name),
            RRF_RT_REG_BINARY | RRF_SUBKEY_WOW6464KEY,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
        return Ok(true);
    }
    status.ok()?;
    startup_approval(&value[..bytes as usize])
}

fn startup_approval(value: &[u8]) -> Result<bool> {
    match value {
        [2 | 6, 0, 0, 0, ..] => Ok(true),
        [3 | 7, 0, 0, 0, ..] => Ok(false),
        _ => {
            bail!("Windows startup status is unavailable. Check Windows Settings > Apps > Startup.")
        }
    }
}

pub fn read_startup() -> Result<bool> {
    request_startup(None)
}

pub fn open_uninstaller() -> Result<()> {
    let installation =
        current_installation()?.context("The desktop installation could not be found")?;
    ensure!(
        installation.version == env!("CARGO_PKG_VERSION"),
        "Reopen the installed version of crosshair-rs to uninstall it"
    );
    Command::new(installation.directory.join("Uninstall.exe"))
        .spawn()
        .context("Could not open the crosshair-rs uninstaller")?;
    Ok(())
}

pub fn migrate_user() -> Result<()> {
    let Some(app) = current_installation()? else {
        return Ok(());
    };
    let family = match app.channel {
        Channel::Stable => "OhneB.crosshair-rs_0c0cqzve6jhp6",
        Channel::Preview => "OhneB.crosshair-rs.Preview_0c0cqzve6jhp6",
    };
    if local_app_data()?
        .join("Packages")
        .join(family)
        .join("LocalState")
        .try_exists()?
    {
        let status = Command::new(app.directory.join("Uninstall.exe"))
            .arg("/MIGRATE")
            // NSIS requires an unquoted final _?= path to run synchronously in place.
            .raw_arg(format!("_?={}", app.directory.display()))
            .creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0)
            .status()?;
        ensure!(
            status.success(),
            "Your old crosshair data could not be migrated. Run setup again before opening the editor."
        );
    }
    Ok(())
}

pub fn with_startup<T>(enabled: bool, operation: impl FnOnce() -> Result<T>) -> Result<T> {
    let was_enabled = request_startup(Some(enabled))?;
    operation().map_err(|error| {
        if enabled != was_enabled
            && let Err(rollback) = request_startup(Some(was_enabled))
        {
            return error.context(format!(
                "Windows startup could not be restored after this failure: {rollback:#}"
            ));
        }
        error
    })
}

pub fn configure_startup(options: &Options) -> Result<()> {
    let enabled = options
        .configure_startup
        .context("Missing startup setting")?;
    let result = (|| {
        let identity = Identity::current()?;
        ensure!(
            current_installation()?.is_some(),
            "Launch at sign-in is available in the installed app. Open crosshair-rs from Start."
        );
        if let Ok(pipe) = Pipe::connect(
            &control_pipe_name(&options.scope)?,
            &identity,
            &["crosshair-engine.exe"],
        ) {
            pipe.write_message(&Request::new(1, RequestCommand::SetStartup { enabled }))?;
            loop {
                if let ServerMessage::Response(response) = pipe.read_message()? {
                    if let Err(error) = response.result {
                        bail!("{}", error.message);
                    }
                    return Ok(());
                }
            }
        }
        if options.test_data.is_none() {
            migrate_user()?;
        }
        let root = options
            .test_data
            .clone()
            .map_or_else(crate::storage::default_data_directory, Ok)?;
        let store = crate::storage::Store::open(root)?;
        let mut state = store.load()?;
        if state.settings.launch_at_login != enabled {
            state.settings.launch_at_login = enabled;
            state.revision = state
                .revision
                .checked_add(1)
                .context("Settings revision exhausted")?;
        }
        with_startup(enabled, || store.save(&state))
    })();
    if let Some(path) = &options.reply_file {
        let reply = match &result {
            Ok(()) => "ok".into(),
            Err(error) => format!("error\n{error:#}"),
        };
        let pending = path.with_extension("pending");
        std::fs::write(&pending, reply)?;
        std::fs::rename(pending, path)?;
    }
    result
}

pub fn open(target: &str, hwnd: HWND) -> Result<Reply> {
    ensure!(!target.contains('\0'), "Invalid shell target");
    let target = wide(target);
    let result = unsafe {
        ShellExecuteW(
            Some(hwnd),
            w!("open"),
            PCWSTR(target.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    ensure!(
        result.0 as isize > 32,
        "Windows could not open this location"
    );
    Ok(Reply::Ack {
        document_revision: None,
    })
}

#[cfg(test)]
mod startup_tests {
    #[test]
    fn honors_windows_startup_overrides_and_rejects_unknown_records() {
        for flag in [2, 6] {
            assert!(super::startup_approval(&[flag, 0, 0, 0]).unwrap());
        }
        for flag in [3, 7] {
            assert!(!super::startup_approval(&[flag, 0, 0, 0]).unwrap());
        }
        assert!(super::startup_approval(&[99, 0, 0, 0]).is_err());
        assert!(super::startup_approval(&[]).is_err());
    }

    #[test]
    fn installer_startup_options_are_explicit_and_do_not_accept_another_command() {
        let parse = |values: &[&str]| {
            super::Options::parse(&values.iter().map(|v| v.to_string()).collect::<Vec<_>>())
        };
        assert_eq!(
            parse(&["--configure-startup", "true"])
                .unwrap()
                .configure_startup,
            Some(true)
        );
        assert_eq!(
            parse(&["--configure-startup", "false"])
                .unwrap()
                .configure_startup,
            Some(false)
        );
        assert!(parse(&["--configure-startup"]).is_err());
        assert!(parse(&["--configure-startup", "yes"]).is_err());
        assert!(
            parse(&[
                "--configure-startup",
                "true",
                "--command",
                "{\"type\":\"subscribe\"}"
            ])
            .is_err()
        );
        assert_eq!(parse(&[]).unwrap().configure_startup, None);
    }
}
