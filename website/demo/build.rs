use std::{env, fs, path::PathBuf};

fn main() {
    // The browser and desktop compile the very same Slint component tree.
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent-dark".into())
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("../../apps/editor/ui/app.slint", config)
        .expect("compile the desktop editor for the web");

    // The desktop binaries don't expose libraries. Adapt only their platform
    // boundaries in OUT_DIR so their controllers can run on the browser thread.
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut editor = source("editor/src/app.rs").replace("mod renderer;", "");
    replace_between(
        &mut editor,
        "use windows::Win32",
        "thread_local!",
        "use frame::Handle;\n",
    );
    editor = editor.replace("Result<HWND>", "Result<Handle>");
    replace_between(
        &mut editor,
        "pub(crate) fn system_appearance_changed",
        "fn drain_events",
        "",
    );
    replace_between(
        &mut editor,
        "pub fn run()",
        "let preview = preview::Preview::start",
        r#"
        pub fn connect(ui: &AppWindow) -> Result<Rc<RefCell<App>>> {
            let client = Client::start(Options, Arc::new(|epoch, event| post(Event::Engine(epoch, event))));
    "#,
    );
    replace_between(
        &mut editor,
        "let diagnostics_app =",
        "APPLICATION.with(|application| *application.borrow_mut()",
        "ui.global::<Store>().set_diagnostics_available(false);\n",
    );
    replace_between(
        &mut editor,
        "let _accessibility",
        "ui.global::<Store>()\n        .on_commit_focused_input",
        r#"
        ui.global::<Store>().set_version(option_env!("EDITOR_VERSION").unwrap_or("Web").into());
        ui.global::<Store>().set_browsing(true);
    "#,
    );
    replace_between(
        &mut editor,
        "ui.global::<Store>().on_app_picker_options",
        ".on_format_number",
        "ui.global::<Store>()\n        ",
    );
    replace_between(
        &mut editor,
        "let close_ui = ui.as_weak();",
        "impl App {",
        r#"
        app.borrow().client.refresh();
        Ok(app)
    }
    "#,
    );
    fs::write(out.join("editor.rs"), editor).unwrap();
    for name in [
        "actions",
        "animation",
        "canvas",
        "editing",
        "events",
        "keybinds",
        "prompts",
        "view",
    ] {
        fs::write(
            out.join(format!("{name}.rs")),
            source(&format!("editor/src/app/{name}.rs")),
        )
        .unwrap();
    }

    // Drain the desktop preview queue once per browser callback. Never spawn
    // a native thread, block on a condition variable or enumerate system fonts.
    let mut preview = source("editor/src/platform/preview.rs")
        .replace("    thread,\n", "")
        .replace("Arc, Condvar, Mutex", "Arc, Mutex")
        .replace("    ready: Condvar,\n", "")
        .replace("self.pending.ready.notify_one();", "self.schedule();");
    replace_between(
        &mut preview,
        "pub struct Preview {",
        "impl Preview {",
        r#"
        pub struct Preview {
            pending: Arc<Pending>,
            client: Client,
            events: Arc<dyn Fn(Event) + Send + Sync>,
            timer: slint::Timer,
        }
    "#,
    );
    replace_between(
        &mut preview,
        "    pub fn start(",
        "    pub fn request(",
        r#"
        pub fn start(client: Client, events: Arc<dyn Fn(Event) + Send + Sync>) -> Self {
            Self { pending: Arc::default(), client, events, timer: slint::Timer::default() }
        }
        fn schedule(&self) {
            if self.timer.running() { return; }
            let pending = self.pending.clone();
            let client = self.client.clone();
            let events = self.events.clone();
            self.timer.start(slint::TimerMode::SingleShot, std::time::Duration::ZERO, move || {
                if let Err(error) = worker(client.clone(), pending.clone(), events.clone()) {
                    events(Event::Error(error.to_string()));
                }
            });
        }
    "#,
    );
    replace_between(
        &mut preview,
        "    match renderer.font_families()",
        "    let cache =",
        "",
    );
    replace_between(
        &mut preview,
        "            queued = pending",
        "        if pending.stopped.load",
        "            return Ok(());\n        }\n",
    );
    fs::write(
        out.join("preview.rs"),
        preview.replace("while queued.is_none()", "if queued.is_none()"),
    )
    .unwrap();

    for name in ["app", "commands"] {
        let rust = source(&format!("engine/src/{name}.rs"))
            .replace("time::{Duration, Instant}", "time::Duration");
        fs::write(
            out.join(format!("engine_{name}.rs")),
            format!("use web_time::Instant;\n{rust}"),
        )
        .unwrap();
    }
}

fn source(path: &str) -> String {
    let path = format!("../../apps/{path}");
    println!("cargo:rerun-if-changed={path}");
    fs::read_to_string(path)
        .unwrap()
        .replace("\r\n", "\n")
        .replace("std::time::Instant", "web_time::Instant")
}

// Make changes to the native startup sequence fail at build time if a hook moves.
fn replace_between(source: &mut String, start: &str, end: &str, replacement: &str) {
    let from = source
        .find(start)
        .unwrap_or_else(|| panic!("missing {start}"));
    let to = source[from..]
        .find(end)
        .unwrap_or_else(|| panic!("missing {end}"));
    source.replace_range(from..from + to, replacement);
}
