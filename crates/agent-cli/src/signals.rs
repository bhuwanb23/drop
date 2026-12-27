use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

static TRIPPED: AtomicBool = AtomicBool::new(false);
static FIRST_AT: Mutex<Option<Instant>> = Mutex::new(None);

/// Register SIGINT/SIGTERM handling.
///
/// First signal prints a clean message and exits with code 4.
/// The skeleton has no checkpoint yet; Phase 4 adds graceful shutdown.
/// A second signal within 5 seconds prints a short message and exits with code 4.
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
        eprintln!("\nagent: interrupted by user; exiting with code 4.");
        crate::tui::restore_terminal_for_signal();
        std::process::exit(4);
    });

    if let Err(err) = result {
        eprintln!("warning: could not install signal handler: {err}");
    }
}
