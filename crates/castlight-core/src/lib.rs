//! Castlight core: control the lighting of a HyperX QuadCast 2 without NGENUITY.
//!
//! * [`protocol`]: packet layout.
//! * [`device`]: opening the lighting interface and sending frames.
//! * [`driver`]: background thread that streams frames continuously.

pub mod device;
pub mod driver;
pub mod protocol;

pub use device::{DeviceInfo, Error, Light};
pub use driver::{Driver, Lighting, Status};
pub use hidapi::HidApi;
