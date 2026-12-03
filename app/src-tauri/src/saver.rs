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

/// Longest the writer sleeps while there is nothing to do. Only bounds how
/// quickly a dropped [`Saver`] is noticed, not how fast saves happen.
const IDLE_WAIT: Duration = Duration::from_secs(60);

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
    let mut deadline: Option<Instant> = None;

    loop {
        let wait = match deadline {
            Some(deadline) => deadline.saturating_duration_since(Instant::now()),
            None => IDLE_WAIT,
        };

        match rx.recv_timeout(wait) {
            Ok(Message::Schedule(settings)) => {
                // Restart the quiet period, but not for a value that is
                // already waiting to be written.
                if pending.as_ref() != Some(&settings) {
                    pending = Some(settings);
                    deadline = Some(Instant::now() + DEBOUNCE);
                }
            }
            Ok(Message::Flush(ack)) => {
                write(&dir, pending.take());
                deadline = None;
                let _ = ack.send(());
            }
            Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {
                write(&dir, pending.take());
                deadline = None;
            }
        }
    }

    write(&dir, pending.take());
}

/// Save `settings` if there are any. Failures are logged, never fatal: the app
/// keeps working with the values it holds in memory.
fn write(dir: &std::path::Path, settings: Option<Settings>) {
    if let Some(settings) = settings {
        if let Err(e) = settings.save(dir) {
            eprintln!("settings: could not save: {e}");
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
