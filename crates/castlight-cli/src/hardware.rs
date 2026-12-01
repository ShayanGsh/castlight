//! `hidapi` implementation of [`probe::Hardware`], plus the platform string
//! that goes into the report.

use castlight_core::probe::{self, DetectedMic, DeviceDetails, Hardware, InterfaceInfo, LightTest};
use castlight_core::{device, protocol, HidApi};
use std::ffi::CString;
use std::thread;
use std::time::{Duration, Instant};

/// The real microphone, as seen through `hidapi`.
pub struct HidHardware {
    api: HidApi,
}

impl HidHardware {
    pub fn new() -> Result<Self, castlight_core::Error> {
        Ok(HidHardware {
            api: HidApi::new()?,
        })
    }

    /// Path of one interface of `mic`, e.g. the lighting interface 0.
    fn interface_path(&mut self, mic: &DetectedMic, interface: i32) -> Result<String, String> {
        let devices = device::interfaces(&mut self.api, mic.vendor_id, mic.product_id)
            .map_err(|e| e.to_string())?;
        devices
            .into_iter()
            .find(|d| d.interface == interface)
            .map(|d| d.path)
            .ok_or_else(|| format!("interface {interface} was not found"))
    }
}

impl Hardware for HidHardware {
    fn detected(&mut self) -> Result<Vec<DetectedMic>, String> {
        let devices = device::list(&mut self.api).map_err(|e| e.to_string())?;
        Ok(probe::detected_from(&devices))
    }

    fn describe(&mut self, mic: &DetectedMic) -> Result<DeviceDetails, String> {
        let devices = device::interfaces(&mut self.api, mic.vendor_id, mic.product_id)
            .map_err(|e| e.to_string())?;

        let mut interfaces = Vec::with_capacity(devices.len());
        for d in &devices {
            let (descriptor, error) = match read_descriptor(&self.api, &d.path) {
                Ok(bytes) => (Some(probe::hex_dump(&bytes)), None),
                Err(e) => (None, Some(e)),
            };
            interfaces.push(InterfaceInfo {
                interface: d.interface,
                usage_page: d.usage_page,
                usage: d.usage,
                product: d.product.clone(),
                descriptor,
                error,
            });
        }

        Ok(DeviceDetails {
            vendor_id: mic.vendor_id,
            product_id: mic.product_id,
            model: mic.model,
            product: devices.iter().find_map(|d| d.product.clone()),
            serial: devices.iter().find_map(|d| d.serial.clone()),
            interfaces,
        })
    }

    fn run_light_test(&mut self, mic: &DetectedMic, test: &LightTest) -> Result<(), String> {
        let path = self.interface_path(mic, protocol::INTERFACE)?;
        let light = device::open(&self.api, &path, mic.model).map_err(|e| e.to_string())?;
        let data = protocol::data_packet_slots(test.slots);

        let start = Instant::now();
        while start.elapsed() < probe::TEST_DURATION {
            light.send_data_packet(&data).map_err(|e| e.to_string())?;
            thread::sleep(Duration::from_millis(protocol::FRAME_INTERVAL_MS));
        }
        Ok(())
    }
}

fn read_descriptor(api: &HidApi, path: &str) -> Result<Vec<u8>, String> {
    let c_path = CString::new(path).map_err(|_| "device path is not valid".to_string())?;
    let dev = api.open_path(&c_path).map_err(|e| e.to_string())?;
    // HID report descriptors are small; 4 KiB is far more than any real one.
    let mut buf = vec![0u8; 4096];
    let len = dev
        .get_report_descriptor(&mut buf)
        .map_err(|e| e.to_string())?;
    buf.truncate(len);
    Ok(buf)
}

/// Windows version, from `cmd /c ver`, with a fallback on other systems.
pub fn platform_description() -> String {
    #[cfg(windows)]
    {
        if let Ok(output) = std::process::Command::new("cmd")
            .args(["/c", "ver"])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !text.is_empty() {
                return text;
            }
        }
        "Windows (version unknown)".to_string()
    }
    #[cfg(not(windows))]
    {
        format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
    }
}
