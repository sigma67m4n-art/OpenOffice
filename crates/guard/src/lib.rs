//! Runs untrusted work (parsing, rendering) so that a bug or a hostile file can
//! never take the app down: panics are caught and slow work is abandoned.

use std::panic::{self, AssertUnwindSafe};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardError {
    /// The work panicked. Holds the panic message when it was a string.
    Panicked(String),
    /// The work did not finish in time. Its thread is left to finish on its own,
    /// so callers must keep per-file resource limits in place as well.
    TimedOut,
    /// The OS refused to start a worker thread.
    Spawn(String),
}

impl std::fmt::Display for GuardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GuardError::Panicked(msg) => write!(f, "worker panicked: {msg}"),
            GuardError::TimedOut => write!(f, "worker timed out"),
            GuardError::Spawn(e) => write!(f, "could not start worker: {e}"),
        }
    }
}

impl std::error::Error for GuardError {}

/// Parsers recurse; 16 MB keeps deeply nested but legitimate files working.
const WORKER_STACK: usize = 16 * 1024 * 1024;

/// Runs `work` on a fresh thread and waits up to `timeout` for it.
pub fn run<T, F>(timeout: Duration, work: F) -> Result<T, GuardError>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("guarded-worker".into())
        .stack_size(WORKER_STACK)
        .spawn(move || {
            let result = catch(work);
            // The receiver is gone after a timeout; nothing left to report to.
            let _ = tx.send(result);
        })
        .map_err(|e| GuardError::Spawn(e.to_string()))?;

    match rx.recv_timeout(timeout) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => Err(GuardError::TimedOut),
        // The sender only disappears without sending if the thread died outside catch_unwind.
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            Err(GuardError::Panicked("worker exited".into()))
        }
    }
}

/// Catches a panic on the current thread and turns it into an error.
pub fn catch<T>(work: impl FnOnce() -> T) -> Result<T, GuardError> {
    panic::catch_unwind(AssertUnwindSafe(work)).map_err(|payload| {
        let msg = payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown panic".to_owned());
        log::error!("caught panic: {msg}");
        GuardError::Panicked(msg)
    })
}

/// Size limits applied while reading a single file.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Largest input file accepted.
    pub max_file_bytes: u64,
    /// Largest single entry inflated from a ZIP container (zip-bomb guard).
    pub max_part_bytes: u64,
    /// Largest total inflated from one container.
    pub max_total_bytes: u64,
    /// Most characters of extracted text kept for display.
    pub max_text_chars: usize,
    pub timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_file_bytes: 512 * 1024 * 1024,
            max_part_bytes: 256 * 1024 * 1024,
            max_total_bytes: 1024 * 1024 * 1024,
            max_text_chars: 4 * 1024 * 1024,
            timeout: Duration::from_secs(20),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn returns_value() {
        assert_eq!(run(Duration::from_secs(5), || 41 + 1), Ok(42));
    }

    #[test]
    fn catches_panic() {
        let r: Result<(), _> = run(Duration::from_secs(5), || panic!("boom"));
        assert_eq!(r, Err(GuardError::Panicked("boom".into())));
    }

    #[test]
    fn times_out() {
        let r = run(Duration::from_millis(50), || {
            thread::sleep(Duration::from_secs(2));
            1
        });
        assert_eq!(r, Err(GuardError::TimedOut));
    }
}
