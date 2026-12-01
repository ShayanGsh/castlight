//! Background thread that keeps streaming frames to the mic.
//!
//! The QuadCast 2 forgets its lighting as soon as frames stop, so something has
//! to send them continuously. [`Driver`] does that on one thread, reconnects
//! after unplug or sleep, and lets the caller change brightness at any time.

use crate::device::{self, Error, Found, Light};
use crate::model::MicModel;
use crate::protocol::FRAME_INTERVAL_MS;
use hidapi::HidApi;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Brightness per zone, 0-100.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lighting {
    pub top: u8,
    pub bottom: u8,
}

impl Lighting {
    pub fn new(top: u8, bottom: u8) -> Self {
        Lighting {
            top: top.min(100),
            bottom: bottom.min(100),
        }
    }
}

/// Connection state reported to the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Connected {
        path: String,
        model: MicModel,
    },
    /// A recognised mic is connected, but Castlight does not drive it yet.
    /// No frames are sent while this is the current state.
    Unsupported {
        model: MicModel,
    },
    Disconnected {
        reason: String,
    },
}

enum Command {
    Set(Lighting),
    Stop,
}

/// Handle to the streaming thread. Dropping it stops the thread.
pub struct Driver {
    tx: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

const RETRY_INTERVAL: Duration = Duration::from_secs(2);

impl Driver {
    /// Start streaming `initial`. `on_status` is called from the driver thread
    /// whenever the connection state changes.
    pub fn start<F>(initial: Lighting, on_status: F) -> Result<Self, Error>
    where
        F: Fn(Status) + Send + 'static,
    {
        let api = HidApi::new()?;
        let (tx, rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("castlight-driver".into())
            .spawn(move || run(api, rx, initial, on_status))
            .expect("failed to spawn driver thread");
        Ok(Driver {
            tx,
            thread: Some(thread),
        })
    }

    /// Change brightness; takes effect on the next frame.
    pub fn set(&self, lighting: Lighting) {
        let _ = self.tx.send(Command::Set(lighting));
    }

    /// Stop streaming and wait for the thread to finish. The mic then returns
    /// to its built-in effect.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        let _ = self.tx.send(Command::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run<F: Fn(Status)>(
    mut api: HidApi,
    rx: Receiver<Command>,
    mut lighting: Lighting,
    on_status: F,
) {
    let mut light: Option<Light> = None;
    let mut last_status: Option<Status> = None;
    let mut report = |s: Status| {
        if last_status.as_ref() != Some(&s) {
            on_status(s.clone());
            last_status = Some(s);
        }
    };

    loop {
        // Connect if needed.
        if light.is_none() {
            match device::find(&mut api) {
                Ok(Found::Supported(l)) => {
                    report(Status::Connected {
                        path: l.path.clone(),
                        model: l.model,
                    });
                    light = Some(l);
                }
                // Never open or write to an untested model; keep polling so a
                // supported mic connected later still gets picked up.
                Ok(Found::Unsupported(model)) => report(Status::Unsupported { model }),
                Ok(Found::None) => report(Status::Disconnected {
                    reason: Error::NotFound.to_string(),
                }),
                Err(e) => report(Status::Disconnected {
                    reason: e.to_string(),
                }),
            }
        }

        // Send a frame; drop the handle on failure so we reconnect.
        if let Some(l) = &light {
            if let Err(e) = l.send_frame(lighting.top, lighting.bottom) {
                report(Status::Disconnected {
                    reason: e.to_string(),
                });
                light = None;
            }
        }

        // Wait for the next frame, handling commands in the meantime.
        let wait = if light.is_some() {
            Duration::from_millis(FRAME_INTERVAL_MS)
        } else {
            RETRY_INTERVAL
        };
        match rx.recv_timeout(wait) {
            Ok(Command::Set(l)) => lighting = l,
            Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}
