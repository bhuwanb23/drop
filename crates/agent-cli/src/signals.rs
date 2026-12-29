use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

static TRIPPED: AtomicBool = AtomicBool::new(false);
static FIRST_AT: Mutex<Option<Instant>> = Mutex::new(None);
static CANCEL: OnceLock<Arc<AtomicBool>> = OnceLock::new();

/// Shared cancellation flag consumed by the session loop (3.8):
/// the first signal sets it so the loop can checkpoint + halt
/// cleanly; a second signal exits immediately.
pub fn cancel_flag() -> Arc<AtomicBool> {
    CANCEL
        .get_or_init(|| Arc::new(AtomicBool::new(false)))
        .clone()
}

/// Register SIGINT/SIGTERM handling.
///
/// First signal sets the shared cancel flag (the session loop
/// checkpoints + halts, then the process exits with code 4 via
/// `AgentError::Interrupted`). A second signal within 5 seconds
/// prints a short message and exits with code 4 immediately.
pub fn install() {
    let result = ctrlc::set_handler(|| {
        let second = TRIPPED.swap(true, Ordering::SeqCst);
        if second {
            let recent = FIRST_AT
                .lock()
                .ok()
                .and_then(|guard| *guard)
                .map(|t| t.elapsed() < Duration::from_secs(5))
                .unwrap_or(false);
            if recent {
                eprintln!("\nagent: interrupted again; exiting now.");
            } else {
                eprintln!("\nagent: interrupted by user.");
            }
            crate::tui::restore_terminal_for_signal();
            std::process::exit(4);
        }

        if let Ok(mut guard) = FIRST_AT.lock() {
            *guard = Some(Instant::now());
        }
        cancel_flag().store(true, Ordering::SeqCst);
        eprintln!("\nagent: interrupted; saving progress (interrupt again to exit now).");
    });

    if let Err(err) = result {
        eprintln!("warning: could not install signal handler: {err}");
    }
}
