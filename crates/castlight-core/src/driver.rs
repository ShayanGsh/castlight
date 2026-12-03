//! Background thread that keeps streaming frames to the mic.
//!
//! The QuadCast 2 forgets its lighting as soon as frames stop, so something has
//! to send them continuously. [`Driver`] does that on one thread, reconnects
//! after unplug or sleep, and lets the caller change the scene at any time.
//!
//! Effects are computed here, once per frame, from a monotonic clock that runs
//! for the life of the thread. Changing a scene never restarts the animation,
//! so dragging a speed slider does not make the lights jump.

use crate::device::{self, Error, Found, Light};
use crate::effects::Scene;
use crate::model::MicModel;
use crate::protocol::FRAME_INTERVAL_MS;
use hidapi::HidApi;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Brightness per zone, 0-100. Convenience for a plain, non-animated scene.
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

impl From<Lighting> for Scene {
    fn from(lighting: Lighting) -> Self {
        Scene::solid(lighting.top, lighting.bottom)
    }
}

/// Called on the driver thread with the `[bottom, top]` levels of every frame
/// that is actually sent. Not called while [`Scene::MicWave`] is active.
pub type FrameListener = Box<dyn Fn([u8; 2]) + Send>;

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
    SetScene(Scene),
    SetListener(Option<FrameListener>),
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
    pub fn start<S, F>(initial: S, on_status: F) -> Result<Self, Error>
    where
        S: Into<Scene>,
        F: Fn(Status) + Send + 'static,
    {
        let api = HidApi::new()?;
        let scene = initial.into();
        let (tx, rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("castlight-driver".into())
            .spawn(move || run(api, rx, scene, on_status))
            .expect("failed to spawn driver thread");
        Ok(Driver {
            tx,
            thread: Some(thread),
        })
    }

    /// Replace the scene; takes effect on the next frame.
    pub fn set_scene(&self, scene: Scene) {
        let _ = self.tx.send(Command::SetScene(scene));
    }

    /// Set a plain, non-animated scene from brightness levels.
    pub fn set(&self, lighting: Lighting) {
        self.set_scene(lighting.into());
    }

    /// Install (or remove with `None`) the per-frame listener.
    pub fn set_frame_listener(&self, listener: Option<FrameListener>) {
        let _ = self.tx.send(Command::SetListener(listener));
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

fn run<F: Fn(Status)>(mut api: HidApi, rx: Receiver<Command>, mut scene: Scene, on_status: F) {
    // One clock for the thread's whole life: the animation must keep running
    // while scenes and levels change.
    let clock = Instant::now();
    let mut light: Option<Light> = None;
    let mut listener: Option<FrameListener> = None;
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

        let levels = scene.levels(clock.elapsed());

        match (light.as_ref(), levels) {
            // MicWave: send nothing at all and let the mic's wave take over.
            // The handle is kept so status stays accurate, but presence is
            // checked now and then because no write will reveal an unplug.
            (Some(l), None) => match device::is_present(&mut api, &l.path) {
                Ok(true) => {}
                Ok(false) => {
                    report(Status::Disconnected {
                        reason: Error::NotFound.to_string(),
                    });
                    light = None;
                }
                Err(e) => {
                    report(Status::Disconnected {
                        reason: e.to_string(),
                    });
                    light = None;
                }
            },
            (Some(l), Some([bottom, top])) => {
                if let Err(e) = l.send_frame(top, bottom) {
                    report(Status::Disconnected {
                        reason: e.to_string(),
                    });
                    light = None;
                } else if let Some(listener) = listener.as_ref() {
                    listener([bottom, top]);
                }
            }
            (None, _) => {}
        }

        // Wait for the next frame, handling commands in the meantime. With no
        // frames to send there is nothing to do until a command or a retry.
        let wait = if light.is_some() && levels.is_some() {
            Duration::from_millis(FRAME_INTERVAL_MS)
        } else {
            RETRY_INTERVAL
        };
        match rx.recv_timeout(wait) {
            Ok(Command::SetScene(s)) => scene = s,
            Ok(Command::SetListener(l)) => listener = l,
            Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}
