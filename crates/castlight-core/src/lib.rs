//! Castlight core: control the lighting of a HyperX QuadCast 2 without NGENUITY.
//!
//! * [`protocol`]: packet layout.
//! * [`device`]: opening the lighting interface and sending frames.
//! * [`driver`]: background thread that streams frames continuously.
//! * [`effects`]: pure, time-based lighting effects.
//! * [`model`]: which microphone the device is.
//! * [`probe`]: guided device test that writes a support report.

pub mod device;
pub mod driver;
pub mod effects;
mod instance;
pub mod model;
pub mod probe;
pub mod protocol;

pub use device::{DeviceInfo, Error, Found, Light};
pub use driver::{Driver, FrameListener, Lighting, Status};
pub use effects::{Effect, Phase, Scene, ZoneEffect};
pub use hidapi::HidApi;
pub use model::{MicModel, Support};
