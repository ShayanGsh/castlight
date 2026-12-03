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
use crate::effects::{round_levels, Scene};
use crate::instance::LightingLock;
use crate::model::MicModel;
use crate::protocol::FRAME_INTERVAL_MS;
use hidapi::HidApi;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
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
    /// One streamer per mic; held until this handle is stopped or dropped.
    _lock: LightingLock,
}

/// How often frames are sent while there is something to show.
const FRAME_INTERVAL: Duration = Duration::from_millis(FRAME_INTERVAL_MS);
/// How much of a frame wait is left to `thread::sleep` rather than the command
/// channel. `recv_timeout` is the only wait that reacts to commands, but on
/// Windows its timeout has a ~15.6 ms granularity, which made frames alternate
/// roughly 46/62 ms against the 55 ms grid. Sleeping the last stretch uses the
/// high-resolution timer (measured 54.3-55.6 ms spacing). A command that turns
/// up in that final stretch is simply handled after the frame.
const FRAME_WAIT_SLACK: Duration = Duration::from_millis(20);
/// How long to wait before looking for a missing mic again.
const RETRY_INTERVAL: Duration = Duration::from_secs(2);
/// How often a quiet mic (MicWave) is checked for being unplugged. While
/// frames are sent a failed write reveals it; with none, a poll is the only
/// signal, and every 5 s is plenty.
const PRESENCE_INTERVAL: Duration = Duration::from_secs(5);

impl Driver {
    /// Start streaming `initial`. `on_status` is called from the driver thread
    /// whenever the connection state changes.
    pub fn start<S, F>(initial: S, on_status: F) -> Result<Self, Error>
    where
        S: Into<Scene>,
        F: Fn(Status) + Send + 'static,
    {
        // Taken before the mic is opened: only one process may stream, so the
        // second one gets a clear error instead of fighting over the lights.
        let lock = LightingLock::acquire()?;
        let api = HidApi::new()?;
        let scene = initial.into();
        let (tx, rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("castlight-driver".into())
            .spawn(move || run(api, rx, scene, on_status))
            .map_err(|e| Error::Spawn(e.to_string()))?;
        Ok(Driver {
            tx,
            thread: Some(thread),
            _lock: lock,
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
    let mut reported = ListenerLevels::default();
    let mut last_frame: Option<[u8; 2]> = None;
    let mut last_status: Option<Status> = None;
    let mut report = |s: Status| {
        if last_status.as_ref() != Some(&s) {
            call_safely("status callback", || on_status(s.clone()));
            last_status = Some(s);
        }
    };

    // Deadlines rather than "sleep for 55 ms": commands and slow writes must
    // not stretch the frame rate.
    let mut next_frame = Instant::now();
    let mut next_connect = Instant::now();
    let mut next_presence = Instant::now();

    loop {
        let now = Instant::now();

        // Connect if needed, or retry after a while.
        if light.is_none() && now >= next_connect {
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
            next_connect = Instant::now() + RETRY_INTERVAL;
        }

        // The mic gets the fractional level; the whole percent values only feed
        // the listener, so the UI sees exactly what it did before.
        let mut fine = scene.levels_fine(clock.elapsed());

        match (light.as_ref(), fine) {
            // MicWave: send nothing at all and let the mic's wave take over.
            // The handle is kept so status stays accurate, but presence is
            // polled now and then because no write will reveal an unplug.
            (Some(l), None) => {
                if now >= next_presence {
                    match device::is_present(&mut api, &l.path) {
                        Ok(true) => {}
                        Ok(false) => {
                            report(Status::Disconnected {
                                reason: Error::NotFound.to_string(),
                            });
                            light = None;
                            last_frame = None;
                            next_connect = Instant::now() + RETRY_INTERVAL;
                        }
                        Err(e) => {
                            report(Status::Disconnected {
                                reason: e.to_string(),
                            });
                            light = None;
                            last_frame = None;
                            next_connect = Instant::now() + RETRY_INTERVAL;
                        }
                    }
                    next_presence = Instant::now() + PRESENCE_INTERVAL;
                }
            }
            (Some(l), Some([bottom, top])) => {
                if now >= next_frame {
                    match l.send_frame_fine(top, bottom) {
                        Ok(()) => {
                            let sent = round_levels([bottom, top]);
                            last_frame = Some(sent);
                            if let Some(listener) = listener.as_ref() {
                                notify(listener, &mut reported, sent);
                            }
                        }
                        Err(e) => {
                            report(Status::Disconnected {
                                reason: e.to_string(),
                            });
                            light = None;
                            last_frame = None;
                            next_connect = Instant::now() + RETRY_INTERVAL;
                        }
                    }
                    // Keep the fixed grid, unless a whole interval was missed.
                    next_frame = advance_deadline(next_frame, Instant::now(), FRAME_INTERVAL);
                }
            }
            (None, _) => {}
        }

        // Block until whichever deadline comes first. Commands only wake the
        // loop; the guards above decide whether a frame is actually due.
        let deadline = if light.is_none() {
            next_connect
        } else if fine.is_some() {
            next_frame
        } else {
            next_presence
        };
        let wait = deadline.saturating_duration_since(Instant::now());
        // Frame spacing is what the eye sees, so it is the only wait that needs
        // the precise tail; connect and presence can be lazy.
        let waiting_for_frame = light.is_some() && fine.is_some();

        match plan_wait(wait, waiting_for_frame) {
            Wait::Precise(wait) => {
                // No command can shorten this stretch: wake-ups are in the
                // past, so anything sent now is handled after the frame.
                thread::sleep(wait);
            }
            Wait::Coarse(wait) => match rx.recv_timeout(wait) {
                Ok(first) => {
                    // Apply this command and every other one already queued,
                    // keeping only the latest scene, before the next frame: a
                    // slider storm must not turn into a frame storm.
                    let mut pending = Some(first);
                    while let Some(command) = pending {
                        match command {
                            Command::Stop => return,
                            Command::SetScene(s) => scene = s,
                            Command::SetListener(l) => {
                                listener = l;
                                reported.reset();
                            }
                        }
                        pending = match rx.try_recv() {
                            Ok(command) => Some(command),
                            Err(TryRecvError::Empty) => None,
                            Err(TryRecvError::Disconnected) => return,
                        };
                    }
                    // The new scene decides what the next deadline is, so a
                    // switch away from MicWave must not wait for the presence
                    // poll.
                    fine = scene.levels_fine(clock.elapsed());
                    // A listener installed between frames gets what is already
                    // on the mic right away; dedup keeps it quiet until that
                    // changes.
                    if fine.is_some() {
                        if let (Some(listener), Some(sent)) = (listener.as_ref(), last_frame) {
                            notify(listener, &mut reported, sent);
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            },
        }
    }
}

/// The two ways the driver can wait for its next deadline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wait {
    /// Wait on the command channel: a command can shorten the wait, but the
    /// timeout is only as accurate as the OS timer (about 15.6 ms on Windows).
    Coarse(Duration),
    /// `thread::sleep`: accurate on Windows, but commands that arrive during it
    /// are handled after the next frame.
    Precise(Duration),
}

/// How to wait `wait` until the next deadline.
///
/// Only frame deadlines get the precise tail. A non-frame wait stays wholly on
/// the command channel, and a frame wait longer than the slack is served
/// coarse first: the loop comes back for the precise remainder.
fn plan_wait(wait: Duration, frame: bool) -> Wait {
    if !frame {
        Wait::Coarse(wait)
    } else if wait > FRAME_WAIT_SLACK {
        Wait::Coarse(wait - FRAME_WAIT_SLACK)
    } else {
        Wait::Precise(wait)
    }
}

/// When the frame after the one due at `deadline` should be sent.
///
/// Frames sit on a fixed grid (`deadline + interval`), so the rate stays steady
/// however long the work between frames takes. Only when a whole interval has
/// been missed -- the machine slept, or a send stalled -- does the grid restart
/// from `now`, which avoids a burst of catch-up frames.
fn advance_deadline(deadline: Instant, now: Instant, interval: Duration) -> Instant {
    let next = deadline + interval;
    if next <= now {
        now + interval
    } else {
        next
    }
}

/// The levels last handed to the frame listener, so a still scene does not
/// cause a UI event every 55 ms.
#[derive(Debug, Default)]
struct ListenerLevels {
    last: Option<[u8; 2]>,
}

impl ListenerLevels {
    /// Whether `levels` differ from the ones last reported. Marks them as
    /// reported, so the same levels next frame are suppressed.
    fn changed(&mut self, levels: [u8; 2]) -> bool {
        if self.last == Some(levels) {
            false
        } else {
            self.last = Some(levels);
            true
        }
    }

    /// Forget the last levels, so the next report goes out even if unchanged.
    fn reset(&mut self) {
        self.last = None;
    }
}

/// Tell the listener about `levels`, unless it already saw exactly these.
fn notify(listener: &FrameListener, reported: &mut ListenerLevels, levels: [u8; 2]) {
    if reported.changed(levels) {
        call_safely("frame listener", || listener(levels));
    }
}

/// Run a caller-supplied callback, logging a panic instead of letting it stop
/// the streaming thread.
fn call_safely<F: FnOnce()>(what: &str, callback: F) {
    if catch_unwind(AssertUnwindSafe(callback)).is_err() {
        eprintln!("castlight: {what} panicked; still streaming");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INTERVAL: Duration = Duration::from_millis(55);

    #[test]
    fn a_long_frame_wait_leaves_only_the_slack_to_a_precise_sleep() {
        assert_eq!(
            plan_wait(INTERVAL, true),
            Wait::Coarse(INTERVAL - FRAME_WAIT_SLACK)
        );
    }

    #[test]
    fn the_last_part_of_a_frame_wait_is_slept_precisely() {
        assert_eq!(
            plan_wait(FRAME_WAIT_SLACK, true),
            Wait::Precise(FRAME_WAIT_SLACK)
        );
        assert_eq!(
            plan_wait(Duration::from_millis(3), true),
            Wait::Precise(Duration::from_millis(3))
        );
        assert_eq!(
            plan_wait(Duration::ZERO, true),
            Wait::Precise(Duration::ZERO)
        );
    }

    #[test]
    fn connect_and_presence_waits_stay_on_the_command_channel() {
        assert_eq!(
            plan_wait(Duration::from_secs(2), false),
            Wait::Coarse(Duration::from_secs(2))
        );
        assert_eq!(
            plan_wait(Duration::ZERO, false),
            Wait::Coarse(Duration::ZERO)
        );
    }

    #[test]
    fn a_frame_wait_is_covered_exactly_by_coarse_then_precise() {
        for ms in [0, 1, 19, 20, 21, 55, 1_234] {
            let wait = Duration::from_millis(ms);
            match plan_wait(wait, true) {
                Wait::Coarse(coarse) => {
                    assert_eq!(coarse + FRAME_WAIT_SLACK, wait);
                    // The remainder is what the precise sleep gets next time.
                    assert_eq!(
                        plan_wait(FRAME_WAIT_SLACK, true),
                        Wait::Precise(FRAME_WAIT_SLACK)
                    );
                }
                Wait::Precise(precise) => assert_eq!(precise, wait),
            }
        }
    }

    #[test]
    fn a_frame_sent_on_time_keeps_the_grid() {
        let start = Instant::now();
        assert_eq!(advance_deadline(start, start, INTERVAL), start + INTERVAL);
    }

    #[test]
    fn a_slightly_late_frame_keeps_the_grid() {
        let start = Instant::now();
        let now = start + Duration::from_millis(54);
        assert_eq!(advance_deadline(start, now, INTERVAL), start + INTERVAL);
    }

    #[test]
    fn falling_a_whole_interval_behind_restarts_the_grid() {
        let start = Instant::now();
        // The machine slept: catch-up frames in a burst would be wrong.
        let now = start + Duration::from_secs(10);
        let next = advance_deadline(start, now, INTERVAL);
        assert_eq!(next, now + INTERVAL);
        assert!(next > now);
    }

    #[test]
    fn the_old_slot_is_never_reused_after_a_frame_takes_the_whole_interval() {
        let start = Instant::now();
        let now = start + INTERVAL;
        assert_eq!(advance_deadline(start, now, INTERVAL), now + INTERVAL);
    }

    #[test]
    fn a_long_run_stays_on_the_grid() {
        let start = Instant::now();
        let mut deadline = start;
        for _ in 0..100 {
            let now = deadline + Duration::from_millis(3);
            deadline = advance_deadline(deadline, now, INTERVAL);
        }
        assert_eq!(deadline, start + INTERVAL * 100);
    }

    #[test]
    fn the_listener_is_only_told_about_changes() {
        let mut reported = ListenerLevels::default();
        assert!(reported.changed([10, 20]));
        assert!(!reported.changed([10, 20]));
        assert!(reported.changed([10, 21]));
        assert!(!reported.changed([10, 21]));
    }

    #[test]
    fn a_new_listener_gets_the_same_levels_once() {
        let mut reported = ListenerLevels::default();
        assert!(reported.changed([5, 5]));
        reported.reset();
        assert!(
            reported.changed([5, 5]),
            "a new listener must see the levels"
        );
        assert!(!reported.changed([5, 5]));
    }
}
