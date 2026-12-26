use super::*;
use std::sync::{Condvar, Mutex, mpsc};

// The engine owns settings. Keep its initial events in order until Slint can receive them.
const MAX_PENDING: usize = 64;
struct Pending {
    events: Mutex<Option<Vec<Event>>>,
    drained: Condvar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Renderer {
    Software,
    FemtoVG,
    SoftwareFallback,
}

impl Renderer {
    fn choose(preference: Option<bool>, force_software: bool) -> Self {
        match (preference, force_software) {
            (Some(false), _) => Self::Software,
            (Some(true), false) => Self::FemtoVG,
            _ => Self::SoftwareFallback,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::FemtoVG => "femtovg",
            _ => "software",
        }
    }

    // Slint 1.19 can panic on an empty OpenGL configuration list during Winit resume.
    // Never continue using a partially initialized backend in this process.
    pub(super) fn run(
        self,
        ready: &std::cell::Cell<bool>,
        launch: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        if self != Self::FemtoVG {
            return launch();
        }
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(launch)) {
            Ok(result) => result,
            Err(panic) if ready.get() => std::panic::resume_unwind(panic),
            Err(_) => anyhow::bail!("OpenGL initialization failed"),
        }
    }

    pub(super) fn should_retry(self, window_ready: bool) -> bool {
        self == Self::FemtoVG && !window_ready
    }
}

pub(super) struct Startup {
    pending: Arc<Pending>,
    pub(super) renderer: Renderer,
}

impl Startup {
    pub(super) fn forward(self) {
        let mut events = self.pending.events.lock().unwrap();
        for event in events.take().unwrap() {
            post(event);
        }
    }
}

impl Drop for Startup {
    fn drop(&mut self) {
        // Release blocked producers even if Slint failed before forward().
        self.pending.events.lock().unwrap().take();
        self.pending.drained.notify_all();
    }
}

impl Pending {
    fn new() -> Self {
        Self {
            events: Mutex::new(Some(Vec::new())),
            drained: Condvar::new(),
        }
    }

    fn receive(&self, epoch: u64, event: client::Event, tx: &mpsc::SyncSender<Option<bool>>) {
        let guard = self.events.lock().unwrap();
        let mut guard = self
            .drained
            .wait_while(guard, |pending| {
                pending
                    .as_ref()
                    .is_some_and(|events| events.len() == MAX_PENDING)
            })
            .unwrap();
        if let Some(events) = guard.as_mut() {
            match &event {
                client::Event::State(state) => {
                    let _ = tx.try_send(Some(state.settings.editor_hardware_acceleration));
                }
                client::Event::Disconnected(_) | client::Event::Reused => {
                    let _ = tx.try_send(None);
                }
                _ => {}
            }
            events.push(Event::Engine(epoch, event));
            if events.len() == MAX_PENDING {
                // Start software immediately instead of waiting for a blocked snapshot.
                let _ = tx.try_send(None);
            }
        } else {
            drop(guard);
            post(Event::Engine(epoch, event));
        }
    }
}

pub(super) fn connect(options: client::Options) -> (Client, Startup) {
    let force_software = options.software_rendering;
    let pending = Arc::new(Pending::new());
    let queue = pending.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    let client = Client::start(
        options,
        Arc::new(move |epoch, event| {
            queue.receive(epoch, event, &tx);
        }),
    );
    // A slow or unreachable engine must not prevent opening the recovery UI.
    let choice = rx.recv_timeout(std::time::Duration::from_secs(2));
    (
        client,
        Startup {
            pending,
            renderer: Renderer::choose(choice.ok().flatten(), force_software),
        },
    )
}

#[test]
fn only_explicit_opt_in_uses_opengl_and_only_startup_errors_retry() {
    use Renderer::*;
    assert_eq!(Renderer::choose(None, false), SoftwareFallback);
    assert_eq!(Renderer::choose(Some(false), false), Software);
    assert_eq!(Renderer::choose(Some(true), false), FemtoVG);
    assert_eq!(Renderer::choose(Some(true), true), SoftwareFallback);
    assert_eq!(Software.name(), "software");
    assert_eq!(SoftwareFallback.name(), "software");
    assert_eq!(FemtoVG.name(), "femtovg");
    assert!(FemtoVG.should_retry(false));
    assert!(!FemtoVG.should_retry(true));
    assert!(!SoftwareFallback.should_retry(false));
    assert!(!Software.should_retry(false));
}

#[test]
fn gpu_startup_panics_return_an_error_for_the_software_retry() {
    let ready = std::cell::Cell::new(false);
    assert!(
        Renderer::FemtoVG
            .run(&ready, || panic!("no GL config"))
            .is_err()
    );
}

#[test]
#[should_panic(expected = "after startup")]
fn normal_editor_panics_are_never_retried() {
    let ready = std::cell::Cell::new(false);
    let _ = Renderer::FemtoVG.run(&ready, || {
        ready.set(true);
        panic!("after startup")
    });
}

#[test]
fn startup_preserves_events_and_requests_software_when_full() {
    let (tx, rx) = mpsc::sync_channel(1);
    let pending = Pending::new();
    for epoch in 0..MAX_PENDING as u64 {
        assert!(rx.try_recv().is_err());
        pending.receive(epoch, client::Event::Connected, &tx);
    }
    assert_eq!(rx.try_recv(), Ok(None));
    let events = pending.events.lock().unwrap().take().unwrap();
    assert_eq!(events.len(), MAX_PENDING);
    for (index, event) in events.iter().enumerate() {
        assert!(
            matches!(event, Event::Engine(epoch, client::Event::Connected) if *epoch == index as u64)
        );
    }
}
