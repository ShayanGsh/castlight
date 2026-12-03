//! Debounced settings writer.
//!
//! The frontend sends a new lighting value on every slider step, so writing the
//! settings file on each call would mean a few dozen writes per second while
//! dragging. This thread instead waits until the values have been quiet for
//! [`DEBOUNCE`] and writes only the last one.

use crate::settings::Settings;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// How long the settings have to stay unchanged before they are written.
pub const DEBOUNCE: Duration = Duration::from_millis(500);

/// How long to wait before trying a failed write again.
const RETRY_WAIT: Duration = Duration::from_secs(1);

/// How many times one value is tried before it is dropped. Bounded so a disk
/// that stays unwritable can never keep the writer alive forever.
const MAX_ATTEMPTS: u32 = 5;

enum Message {
    /// Remember `settings` and push the deadline back.
    Schedule(Settings),
    /// Write whatever is pending right away and acknowledge.
    Flush(Sender<()>),
    Stop,
}

/// Handle to the writer thread. Dropping it writes any pending settings and
/// waits for the thread to finish.
pub struct Saver {
    tx: Option<Sender<Message>>,
    handle: Option<JoinHandle<()>>,
}

impl Saver {
    pub fn start(dir: PathBuf) -> Self {
        let (tx, rx) = mpsc::channel();
        let handle = thread::Builder::new()
            .name("castlight-saver".into())
            .spawn(move || run(dir, rx))
            .expect("failed to spawn saver thread");
        Saver {
            tx: Some(tx),
            handle: Some(handle),
        }
    }

    /// Record `settings`; they reach the disk once nothing changed for a while.
    pub fn schedule(&self, settings: Settings) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Message::Schedule(settings));
        }
    }

    /// Write pending settings now and wait for the write to finish. Called on
    /// quit so a change made just before exiting is not lost.
    pub fn flush(&self) {
        let (ack, acked) = mpsc::channel();
        if let Some(tx) = &self.tx {
            if tx.send(Message::Flush(ack)).is_ok() {
                // Only fails if the writer panicked, which already killed the save.
                let _ = acked.recv();
            }
        }
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Message::Stop);
            drop(tx);
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn run(dir: PathBuf, rx: Receiver<Message>) {
    let mut pending: Option<Settings> = None;
    let mut attempts: u32 = 0;
    let mut deadline: Option<Instant> = None;

    loop {
        // With nothing left to write there is no reason to wake up: block
        // until a message arrives.
        let received = match deadline {
            Some(deadline) => rx.recv_timeout(deadline.saturating_duration_since(Instant::now())),
            None => match rx.recv() {
                Ok(message) => Ok(message),
                Err(_) => break,
            },
        };

        match received {
            Ok(Message::Schedule(settings)) => {
                // Restart the quiet period, but not for a value that is
                // already waiting to be written.
                if pending.as_ref() != Some(&settings) {
                    pending = Some(settings);
                    attempts = 0;
                    deadline = Some(Instant::now() + DEBOUNCE);
                }
            }
            Ok(Message::Flush(ack)) => {
                // A retry may be waiting; try now, but never hold up quit.
                deadline = attempt(&dir, &mut pending, &mut attempts);
                let _ = ack.send(());
            }
            Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {
                deadline = attempt(&dir, &mut pending, &mut attempts);
            }
        }
    }

    let _ = attempt(&dir, &mut pending, &mut attempts);
}

/// Try to save the pending value once. On success it is dropped. On failure it
/// is kept for another try, unless the retry budget is used up; the returned
/// instant is when the next try is due.
fn attempt(
    dir: &std::path::Path,
    pending: &mut Option<Settings>,
    attempts: &mut u32,
) -> Option<Instant> {
    let settings = pending.take()?;
    match settings.save(dir) {
        Ok(()) => {
            *attempts = 0;
            None
        }
        Err(e) => {
            *attempts += 1;
            if *attempts >= MAX_ATTEMPTS {
                eprintln!(
                    "settings: could not save after {MAX_ATTEMPTS} tries: {e}; keeping the value in memory"
                );
                None
            } else {
                eprintln!(
                    "settings: could not save: {e}; retrying in {}s",
                    RETRY_WAIT.as_secs()
                );
                *pending = Some(settings);
                Some(Instant::now() + RETRY_WAIT)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use castlight_core::effects::Scene;
    use std::fs;
    use std::path::Path;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Self-cleaning temp directory, same pattern as the settings tests.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!(
                "castlight-saver-{name}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn wait_for_file(dir: &Path) -> Settings {
        let give_up = Instant::now() + Duration::from_secs(5);
        while !Settings::path(dir).exists() {
            assert!(
                Instant::now() < give_up,
                "saver did not write settings in time"
            );
            thread::sleep(Duration::from_millis(10));
        }
        Settings::load(dir).settings
    }

    #[test]
    fn writes_after_the_debounce_window() {
        let dir = TempDir::new("debounce");
        let saver = Saver::start(dir.path().to_path_buf());

        saver.schedule(Settings {
            scene: Scene::solid(42, 7),
            ..Settings::default()
        });

        assert_eq!(
            wait_for_file(dir.path()),
            Settings {
                scene: Scene::solid(42, 7),
                ..Settings::default()
            }
        );
    }

    #[test]
    fn only_the_last_change_is_written() {
        let dir = TempDir::new("coalesce");
        let saver = Saver::start(dir.path().to_path_buf());

        for top in 1..=5 {
            saver.schedule(Settings {
                scene: Scene::solid(top, top),
                ..Settings::default()
            });
            thread::sleep(Duration::from_millis(40));
        }

        // Less than DEBOUNCE since the last change, so nothing is on disk yet.
        assert!(!Settings::path(dir.path()).exists());

        assert_eq!(
            wait_for_file(dir.path()),
            Settings {
                scene: Scene::solid(5, 5),
                ..Settings::default()
            }
        );
    }

    #[test]
    fn flush_writes_pending_settings_immediately() {
        let dir = TempDir::new("flush");
        let saver = Saver::start(dir.path().to_path_buf());

        saver.schedule(Settings {
            scene: Scene::solid(9, 3),
            ..Settings::default()
        });
        saver.flush();

        assert_eq!(
            Settings::load(dir.path()).settings,
            Settings {
                scene: Scene::solid(9, 3),
                ..Settings::default()
            }
        );
    }

    #[test]
    fn a_transient_write_failure_is_retried() {
        let dir = TempDir::new("retry");
        // A directory where the temporary file must go makes the first save
        // fail the way a briefly locked file would.
        let blocker = dir.path().join(crate::settings::TEMP_FILE_NAME);
        fs::create_dir(&blocker).unwrap();

        let wanted = Settings {
            scene: Scene::solid(3, 4),
            ..Settings::default()
        };
        let mut pending = Some(wanted.clone());
        let mut attempts = 0;

        assert!(attempt(dir.path(), &mut pending, &mut attempts).is_some());
        assert_eq!(attempts, 1);
        assert_eq!(pending, Some(wanted.clone()));

        fs::remove_dir(&blocker).unwrap();
        assert!(attempt(dir.path(), &mut pending, &mut attempts).is_none());
        assert_eq!(attempts, 0);
        assert!(pending.is_none());
        assert_eq!(Settings::load(dir.path()).settings, wanted);
    }

    #[test]
    fn a_persistent_failure_gives_up_after_the_retry_budget() {
        let dir = TempDir::new("give-up");
        // A plain file where the config directory should be fails every save.
        let blocked = dir.path().join("not-a-directory");
        fs::write(&blocked, b"x").unwrap();

        let mut pending = Some(Settings::default());
        let mut attempts = 0;

        for expected in 1..MAX_ATTEMPTS {
            assert!(attempt(&blocked, &mut pending, &mut attempts).is_some());
            assert_eq!(attempts, expected);
            assert!(pending.is_some());
        }
        assert!(attempt(&blocked, &mut pending, &mut attempts).is_none());
        assert_eq!(attempts, MAX_ATTEMPTS);
        assert!(pending.is_none());
    }

    #[test]
    fn flush_returns_even_when_the_write_keeps_failing() {
        let dir = TempDir::new("flush-blocked");
        let blocked = dir.path().join("blocked");
        fs::write(&blocked, b"x").unwrap();
        let saver = Saver::start(blocked);

        saver.schedule(Settings::default());
        let started = Instant::now();
        saver.flush();

        assert!(started.elapsed() < RETRY_WAIT);
    }

    #[test]
    fn dropping_the_saver_writes_pending_settings() {
        let dir = TempDir::new("drop");
        {
            let saver = Saver::start(dir.path().to_path_buf());
            saver.schedule(Settings {
                scene: Scene::solid(11, 22),
                ..Settings::default()
            });
        }

        assert_eq!(
            Settings::load(dir.path()).settings,
            Settings {
                scene: Scene::solid(11, 22),
                ..Settings::default()
            }
        );
    }
}
