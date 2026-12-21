#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;
#[cfg(target_os = "linux")]
pub use linux::*;

use anyhow::{Context, Result, bail, ensure};
#[cfg(windows)]
use crosshair_core::protocol::Reply;
use crosshair_core::protocol::{Command as RequestCommand, Request, ServerMessage};
use crosshair_platform::{
    identity::{Identity, control_pipe_name},
    pipe::Pipe,
};
use std::{path::PathBuf, process::Command};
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
                #[cfg(windows)]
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
            &[if cfg!(windows) {
                "crosshair-engine.exe"
            } else {
                "crosshair-engine"
            }],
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
        let executable = editor_path()?;
        ensure!(executable.is_file(), "The editor executable is missing");
        let mut process = Command::new(executable);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut process, 0x0800_0000);
        if self.scope != "app" {
            process.args(["--ipc-scope", &self.scope]);
        }
        if let Some(path) = &self.test_data {
            process.arg("--test-data-dir").arg(path);
        }
        if self.no_input {
            process.arg("--no-input");
        }
        let child = process.spawn().context("The editor could not start")?;
        #[cfg(target_os = "linux")]
        std::thread::spawn(move || {
            let _ = { child }.wait();
        });
        #[cfg(windows)]
        drop(child);
        Ok(())
    }
}

pub fn with_startup<T>(enabled: bool, operation: impl FnOnce() -> Result<T>) -> Result<T> {
    let was_enabled = request_startup(Some(enabled))?;
    operation().map_err(|error| {
        if enabled != was_enabled
            && let Err(rollback) = request_startup(Some(was_enabled))
        {
            return error.context(format!(
                "Startup could not be restored after this failure: {rollback:#}"
            ));
        }
        error
    })
}

#[cfg(windows)]
fn editor_path() -> Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("crosshair-editor.exe"))
}
