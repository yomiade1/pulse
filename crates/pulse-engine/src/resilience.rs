//! Retry back-off, notice de-duplication, bounded shutdown and the local error log.

use crate::settings::data_root;
use crate::time::Timestamp;
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::sync::Mutex;
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Exponential retry delay. `ready` says whether the next attempt is due; `fail` doubles the delay up to the maximum.
#[derive(Debug, Clone)]
pub struct Backoff {
    initial: Duration,
    maximum: Duration,
    due: Option<Timestamp>,
    failures: u32,
}

impl Backoff {
    pub fn new(initial: Duration, maximum: Duration) -> Self {
        Self {
            initial,
            maximum,
            due: None,
            failures: 0,
        }
    }

    pub fn failures(&self) -> u32 {
        self.failures
    }

    pub fn ready(&self, now: Timestamp) -> bool {
        self.due.is_none_or(|due| now >= due)
    }

    pub fn delay(&self, failures: u32) -> Duration {
        if failures == 0 {
            return Duration::ZERO;
        }
        let factor = 1u64 << (failures - 1).min(30);
        let millis = (self.initial.as_millis() as u64).saturating_mul(factor);
        Duration::from_millis(millis).min(self.maximum)
    }

    pub fn fail(&mut self, now: Timestamp) -> Duration {
        self.failures = self.failures.saturating_add(1);
        let delay = self.delay(self.failures);
        self.due = Some(now.add_seconds(delay.as_secs_f64()));
        delay
    }

    /// Defers the next attempt by a fixed time without counting a failure (for example, a newer schema).
    pub fn defer(&mut self, now: Timestamp, delay: Duration) {
        self.due = Some(now.add_seconds(delay.as_secs_f64()));
    }

    pub fn succeed(&mut self) {
        self.failures = 0;
        self.due = None;
    }
}

/// Decides whether a user-facing notice should be shown: the same message at most once per `repeat`, any
/// message at most once per `spacing`. Suppressed notices are counted so the next shown one can say so.
pub struct NoticeGate {
    repeat: f64,
    spacing: f64,
    inner: Mutex<GateState>,
}

#[derive(Default)]
struct GateState {
    shown: HashMap<String, Timestamp>,
    last: Option<Timestamp>,
    suppressed: u32,
}

impl Default for NoticeGate {
    fn default() -> Self {
        Self::new(Duration::from_secs(600), Duration::from_secs(30))
    }
}

impl NoticeGate {
    pub fn new(repeat: Duration, spacing: Duration) -> Self {
        Self {
            repeat: repeat.as_secs_f64(),
            spacing: spacing.as_secs_f64(),
            inner: Mutex::new(GateState::default()),
        }
    }

    /// Returns `Some(suppressed_since_last_shown)` when the notice should be shown.
    pub fn admit(&self, key: &str, now: Timestamp) -> Option<u32> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let repeated = g
            .shown
            .get(key)
            .is_some_and(|at| now.seconds_since(*at) < self.repeat);
        let crowded = g
            .last
            .is_some_and(|last| now.seconds_since(last) < self.spacing);
        if repeated || crowded {
            g.suppressed += 1;
            return None;
        }
        if g.shown.len() > 256 {
            let repeat = self.repeat;
            g.shown.retain(|_, at| now.seconds_since(*at) < repeat);
        }
        g.shown.insert(key.to_owned(), now);
        g.last = Some(now);
        Some(std::mem::take(&mut g.suppressed))
    }
}

/// A background thread that reports completion on a channel, so shutdown can wait for it with a bound.
pub struct Worker {
    pub name: &'static str,
    handle: Option<JoinHandle<()>>,
    done: mpsc::Receiver<()>,
}

impl Worker {
    pub fn spawn(
        name: &'static str,
        body: impl FnOnce() + Send + 'static,
    ) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let handle = std::thread::Builder::new()
            .name(format!("pulse-{name}"))
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(body));
                if let Err(panic) = result {
                    let text = panic
                        .downcast_ref::<&str>()
                        .map(|s| s.to_string())
                        .or_else(|| panic.downcast_ref::<String>().cloned())
                        .unwrap_or_default();
                    error_log::note(&format!("Host task {name} panicked: {text}"));
                }
                let _ = tx.send(());
            })?;
        Ok(Self {
            name,
            handle: Some(handle),
            done: rx,
        })
    }
}

/// Waits for every worker up to `timeout` in total. Returns the names of workers that had not finished; those
/// threads are left detached (B13).
pub fn wait_all(workers: Vec<Worker>, timeout: Duration) -> Vec<&'static str> {
    let deadline = Instant::now() + timeout;
    let mut stuck = Vec::new();
    for mut w in workers {
        let left = deadline.saturating_duration_since(Instant::now());
        match w.done.recv_timeout(left) {
            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                if let Some(h) = w.handle.take() {
                    let _ = h.join();
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => stuck.push(w.name),
        }
    }
    stuck
}

/// Bounded local error log shared by every component. Rotates once at 1 MiB; never fails the caller.
pub mod error_log {
    use super::*;

    static GATE: Mutex<()> = Mutex::new(());

    pub fn path() -> std::path::PathBuf {
        data_root().join("error.log")
    }

    pub fn write(context: &str, error: &dyn std::fmt::Display) {
        append(&format!(
            "{} {context}\n{error}\n",
            Timestamp::now().to_contract_string()
        ));
    }

    pub fn note(message: &str) {
        append(&format!(
            "{} {message}\n",
            Timestamp::now().to_contract_string()
        ));
    }

    fn append(text: &str) {
        let _guard = GATE.lock().unwrap_or_else(|e| e.into_inner());
        let _ = append_rotated(&path(), text, 1024 * 1024);
    }
}

/// Appends `text` to `path`, moving the file to `<path>.1` first when it exceeds `limit` bytes.
pub fn append_rotated(path: &std::path::Path, text: &str, limit: u64) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if std::fs::metadata(path).is_ok_and(|m| m.len() > limit) {
        let mut rotated = path.as_os_str().to_owned();
        rotated.push(".1");
        let _ = std::fs::remove_file(&rotated);
        std::fs::rename(path, &rotated)?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples;

    #[test]
    fn backoff_doubles_to_the_maximum_and_resets() {
        let mut b = Backoff::new(Duration::from_secs(5), Duration::from_secs(600));
        let now = samples::at();
        assert!(b.ready(now));
        assert_eq!(b.fail(now), Duration::from_secs(5));
        assert!(!b.ready(now.add_seconds(4.0)) && b.ready(now.add_seconds(5.0)));
        assert_eq!(b.fail(now), Duration::from_secs(10));
        assert_eq!(b.fail(now), Duration::from_secs(20));
        for _ in 0..40 {
            b.fail(now);
        }
        assert_eq!(
            b.fail(now),
            Duration::from_secs(600),
            "capped without overflow"
        );
        b.succeed();
        assert!(b.ready(now) && b.failures() == 0);
        b.defer(now, Duration::from_secs(3600));
        assert!(!b.ready(now.add_seconds(59.0 * 60.0)) && b.failures() == 0);
    }

    #[test]
    fn notice_gate_deduplicates_and_rate_limits() {
        let gate = NoticeGate::new(Duration::from_secs(600), Duration::from_secs(30));
        let now = samples::at();
        assert!(gate.admit("render failed", now).is_some());
        let shown = (1..300)
            .filter(|i| {
                gate.admit("render failed", now.add_seconds(*i as f64 * 2.0))
                    .is_some()
            })
            .count();
        assert_eq!(shown, 0);
        assert_eq!(
            gate.admit("render failed", now.add_seconds(660.0)),
            Some(299)
        );
        assert!(gate.admit("other", now.add_seconds(665.0)).is_none());
        assert!(gate.admit("other", now.add_seconds(720.0)).is_some());
    }

    #[test]
    fn shutdown_wait_is_bounded() {
        let (_hold, block) = mpsc::channel::<()>();
        let quick = Worker::spawn("quick", || {}).unwrap();
        let stuck = Worker::spawn("stuck", move || {
            let _ = block.recv_timeout(Duration::from_secs(30));
        })
        .unwrap();
        let panics = Worker::spawn("panics", || panic!("loop bug")).unwrap();
        let clock = Instant::now();
        let unfinished = wait_all(vec![quick, stuck, panics], Duration::from_millis(200));
        assert!(clock.elapsed() < Duration::from_secs(2));
        assert_eq!(unfinished, vec!["stuck"]);
    }

    #[test]
    fn rotation_keeps_one_previous_file() {
        let dir = std::env::temp_dir().join(format!("pulse-rotate-{}", uuid::Uuid::new_v4()));
        let path = dir.join("log.txt");
        append_rotated(&path, "0123456789", 5).unwrap();
        append_rotated(&path, "next", 5).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "next");
        assert_eq!(
            std::fs::read_to_string(dir.join("log.txt.1")).unwrap(),
            "0123456789"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
