//! Opening the lighting device and sending frames.

use crate::model::MicModel;
use crate::protocol::{self, PACKET_SIZE};
use hidapi::{HidApi, HidDevice};
use std::fmt;

#[derive(Debug)]
pub enum Error {
    Hid(hidapi::HidError),
    NotFound,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Hid(e) => write!(f, "HID error: {e}"),
            Error::NotFound => write!(f, "QuadCast 2 lighting device not found"),
        }
    }
}

impl std::error::Error for Error {}

impl From<hidapi::HidError> for Error {
    fn from(e: hidapi::HidError) -> Self {
        Error::Hid(e)
    }
}

/// Short description of a matching HID interface, for `castlight list`.
#[derive(Debug, Clone)]
pub struct DeviceInfo {
    pub path: String,
    pub interface: i32,
    pub model: MicModel,
    pub product: Option<String>,
    pub serial: Option<String>,
}

/// An open QuadCast 2 lighting interface.
pub struct Light {
    dev: HidDevice,
    pub path: String,
    pub model: MicModel,
}

impl Light {
    /// Open the first connected QuadCast 2 lighting interface.
    pub fn open(api: &mut HidApi) -> Result<Self, Error> {
        api.refresh_devices()?;
        let info = api
            .device_list()
            .find(|d| {
                d.vendor_id() == protocol::VENDOR_ID
                    && d.product_id() == protocol::PRODUCT_ID
                    && d.interface_number() == protocol::INTERFACE
            })
            .ok_or(Error::NotFound)?;
        let path = info.path().to_string_lossy().into_owned();
        let model =
            MicModel::from_ids(info.vendor_id(), info.product_id()).ok_or(Error::NotFound)?;
        let dev = info.open_device(api)?;
        Ok(Light { dev, path, model })
    }

    /// Send one frame (header + data).
    pub fn send_frame(&self, top: u8, bottom: u8) -> Result<(), Error> {
        self.send(&protocol::header_packet())?;
        self.send(&protocol::data_packet(top, bottom))?;
        Ok(())
    }

    fn send(&self, payload: &[u8; PACKET_SIZE]) -> Result<(), Error> {
        // Report id 0 goes first, then the 64-byte body.
        let mut buf = [0u8; PACKET_SIZE + 1];
        buf[1..].copy_from_slice(payload);
        self.dev.send_feature_report(&buf)?;
        Ok(())
    }
}

/// List every HID interface of the lighting device.
pub fn list(api: &mut HidApi) -> Result<Vec<DeviceInfo>, Error> {
    api.refresh_devices()?;
    Ok(api
        .device_list()
        .filter(|d| d.vendor_id() == protocol::VENDOR_ID && d.product_id() == protocol::PRODUCT_ID)
        .filter_map(|d| {
            let model = MicModel::from_ids(d.vendor_id(), d.product_id())?;
            Some(DeviceInfo {
                path: d.path().to_string_lossy().into_owned(),
                interface: d.interface_number(),
                model,
                product: d.product_string().map(str::to_owned),
                serial: d.serial_number().map(str::to_owned),
            })
        })
        .collect())
}
