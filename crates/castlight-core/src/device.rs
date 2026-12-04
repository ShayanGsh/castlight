//! Finding the lighting device and sending frames.

use crate::model::{MicModel, Support};
use crate::protocol::{self, PACKET_SIZE};
use hidapi::{HidApi, HidDevice};
use std::ffi::CString;
use std::fmt;

#[derive(Debug)]
pub enum Error {
    Hid(hidapi::HidError),
    NotFound,
    /// A device path that cannot be represented as a C string.
    BadPath,
    /// Another Castlight process is already streaming frames.
    AlreadyControlled,
    /// The driver thread could not be started.
    Spawn(String),
    /// The single-streamer lock could not be created.
    Lock,
}

/// Where the Linux udev rule is installed from.
#[cfg(target_os = "linux")]
const UDEV_RULE_URL: &str =
    "https://raw.githubusercontent.com/ShayanGsh/castlight/main/packaging/linux/60-castlight.rules";

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Hid(e) => {
                write!(f, "HID error: {e}")?;
                #[cfg(target_os = "linux")]
                if is_permission_denied(e) {
                    write!(
                        f,
                        "\n\nCastlight cannot open the microphone: the udev rule is missing.\n\
                         Install it, then reload the rules:\n  \
                         sudo curl -fsSL -o /etc/udev/rules.d/60-castlight.rules {UDEV_RULE_URL}\n  \
                         sudo udevadm control --reload-rules && sudo udevadm trigger"
                    )?;
                }
                Ok(())
            }
            Error::NotFound => write!(f, "no supported microphone found"),
            Error::BadPath => write!(f, "device path is not valid"),
            Error::AlreadyControlled => write!(
                f,
                "Castlight is already controlling the lights; quit the tray app first"
            ),
            Error::Spawn(e) => write!(f, "could not start the streaming thread: {e}"),
            Error::Lock => write!(f, "could not create the Castlight lighting lock"),
        }
    }
}

/// Whether a HID error is the kernel refusing access to the device node.
#[cfg(target_os = "linux")]
fn is_permission_denied(e: &hidapi::HidError) -> bool {
    match e {
        hidapi::HidError::HidApiError { message } => {
            message.to_ascii_lowercase().contains("permission denied")
        }
        hidapi::HidError::IoError { error } => error.kind() == std::io::ErrorKind::PermissionDenied,
        _ => false,
    }
}

impl std::error::Error for Error {}

impl From<hidapi::HidError> for Error {
    fn from(e: hidapi::HidError) -> Self {
        Error::Hid(e)
    }
}

/// Short description of a matching HID interface, for `castlight list` and
/// `castlight probe`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub path: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub interface: i32,
    pub usage_page: u16,
    pub usage: u16,
    pub model: MicModel,
    pub product: Option<String>,
    pub serial: Option<String>,
}

/// What [`find`] came across while looking for a device to drive.
pub enum Found {
    /// A model Castlight can drive, opened and ready for frames.
    Supported(Light),
    /// Only models Castlight does not drive yet are connected.
    Unsupported(MicModel),
    /// Nothing Castlight recognises.
    None,
}

/// An open lighting interface of a supported model.
pub struct Light {
    dev: HidDevice,
    pub path: String,
    pub model: MicModel,
}

impl Light {
    /// Send one frame (header + data).
    pub fn send_frame(&self, top: u8, bottom: u8) -> Result<(), Error> {
        self.send_frame_fine(f64::from(top), f64::from(bottom))
    }

    /// Send one frame (header + data) with fractional brightness levels.
    pub fn send_frame_fine(&self, top: f64, bottom: f64) -> Result<(), Error> {
        self.send(&protocol::header_packet())?;
        self.send(&protocol::data_packet_fine(top, bottom))?;
        Ok(())
    }

    /// Send one frame built from a prepared data packet. The probe uses this to
    /// send arbitrary colours to individual slots.
    pub fn send_data_packet(&self, data: &[u8; PACKET_SIZE]) -> Result<(), Error> {
        self.send(&protocol::header_packet())?;
        self.send(data)?;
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

/// Find the first connected model Castlight supports and open it.
///
/// Untested models are only reported, never opened or written to.
pub fn find(api: &mut HidApi) -> Result<Found, Error> {
    api.refresh_devices()?;
    let mut unsupported = None;

    for d in api.device_list() {
        let Some(model) = MicModel::from_ids(d.vendor_id(), d.product_id()) else {
            continue;
        };
        if !has_lighting_interface(model, d.interface_number()) {
            continue;
        }

        if model.support() == Support::Supported {
            let path = d.path().to_string_lossy().into_owned();
            let dev = d.open_device(api)?;
            return Ok(Found::Supported(Light { dev, path, model }));
        }
        unsupported.get_or_insert(model);
    }

    Ok(match unsupported {
        Some(model) => Found::Unsupported(model),
        None => Found::None,
    })
}

/// Whether the device at `path` is still listed, without opening it.
///
/// Used while no frames are sent (the built-in wave), where a failed write
/// cannot reveal an unplug.
pub fn is_present(api: &mut HidApi, path: &str) -> Result<bool, Error> {
    api.refresh_devices()?;
    Ok(api
        .device_list()
        .any(|d| d.path().to_string_lossy() == path))
}

/// List every HID interface of every recognised lighting device.
pub fn list(api: &mut HidApi) -> Result<Vec<DeviceInfo>, Error> {
    api.refresh_devices()?;
    Ok(api
        .device_list()
        .filter_map(|d| {
            let model = MicModel::from_ids(d.vendor_id(), d.product_id())?;
            if !has_lighting_interface(model, d.interface_number()) {
                return None;
            }
            Some(info(d, model))
        })
        .collect())
}

/// Every HID interface of one recognised device, including interfaces that are
/// not known to carry lighting. `castlight probe` uses this for its report.
pub fn interfaces(
    api: &mut HidApi,
    vendor_id: u16,
    product_id: u16,
) -> Result<Vec<DeviceInfo>, Error> {
    api.refresh_devices()?;
    Ok(api
        .device_list()
        .filter(|d| d.vendor_id() == vendor_id && d.product_id() == product_id)
        .filter_map(|d| {
            let model = MicModel::from_ids(d.vendor_id(), d.product_id())?;
            Some(info(d, model))
        })
        .collect())
}

/// Open one specific HID interface, found by [`list`] or [`interfaces`].
pub fn open(api: &HidApi, path: &str, model: MicModel) -> Result<Light, Error> {
    let c_path = CString::new(path).map_err(|_| Error::BadPath)?;
    let dev = api.open_path(&c_path)?;
    Ok(Light {
        dev,
        path: path.to_owned(),
        model,
    })
}

fn info(d: &hidapi::DeviceInfo, model: MicModel) -> DeviceInfo {
    DeviceInfo {
        path: d.path().to_string_lossy().into_owned(),
        vendor_id: d.vendor_id(),
        product_id: d.product_id(),
        interface: d.interface_number(),
        usage_page: d.usage_page(),
        usage: d.usage(),
        model,
        product: d.product_string().map(str::to_owned),
        serial: d.serial_number().map(str::to_owned),
    }
}

/// Which interfaces can carry lighting reports.
///
/// The QuadCast 2 is the only model whose lighting interface is known, so every
/// interface of an untested model counts until it has been checked on hardware.
fn has_lighting_interface(model: MicModel, interface: i32) -> bool {
    match model {
        MicModel::QuadCast2 => interface == protocol::INTERFACE,
        MicModel::QuadCastS | MicModel::DuoCast | MicModel::QuadCast2S => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quadcast2_needs_interface_zero() {
        assert!(has_lighting_interface(MicModel::QuadCast2, 0));
        assert!(!has_lighting_interface(MicModel::QuadCast2, 1));
        assert!(!has_lighting_interface(MicModel::QuadCast2, -1));
    }

    #[test]
    fn untested_models_accept_any_interface() {
        for model in [MicModel::QuadCastS, MicModel::DuoCast, MicModel::QuadCast2S] {
            assert!(has_lighting_interface(model, 0));
            assert!(has_lighting_interface(model, 2));
        }
    }

    #[test]
    fn not_found_is_explained() {
        assert_eq!(Error::NotFound.to_string(), "no supported microphone found");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn permission_errors_point_at_the_udev_rule() {
        let error = Error::Hid(hidapi::HidError::HidApiError {
            message:
                "failed to open device with path /dev/hidraw3: Permission denied (os error 13)"
                    .into(),
        });
        let message = error.to_string();
        assert!(message.contains("udev rule is missing"), "{message}");
        assert!(
            message.contains("packaging/linux/60-castlight.rules"),
            "{message}"
        );
        assert!(
            message.contains("udevadm control --reload-rules"),
            "{message}"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn other_hid_errors_stay_plain() {
        let error = Error::Hid(hidapi::HidError::HidApiError {
            message: "device not found".into(),
        });
        assert_eq!(
            error.to_string(),
            "HID error: hidapi error: device not found"
        );
    }
}
