//! Wire protocol for the QuadCast 2 lighting interface.
//!
//! Learned from QuadcastRGB (GPL-2.0, <https://github.com/Ors1mer/QuadcastRGB>)
//! and verified on hardware:
//!
//! * The lighting is its own USB device, `03F0:09AF`, interface 0, separate from
//!   the audio device (`03F0:07B4`), so driving it never touches the microphone.
//! * Each frame is two 64-byte HID feature reports (report id 0): a header, then
//!   a data packet holding one `81 R G B` entry per zone.
//! * Frames must keep coming roughly every 55 ms. When they stop, the mic falls
//!   back to its built-in wave effect.
//! * The QuadCast 2 only has brightness, not color. The value is carried in the
//!   RGB bytes, so we scale a fixed base color.
//! * On the QuadCast 2 the first slot is the **bottom** zone and the second is the
//!   **top** zone (QuadcastRGB labels them the other way round).

/// HP's USB vendor id (HyperX is owned by HP).
pub const VENDOR_ID: u16 = 0x03F0;
/// QuadCast 2 lighting device.
pub const PRODUCT_ID: u16 = 0x09AF;
/// USB interface that accepts the lighting reports.
pub const INTERFACE: i32 = 0;

pub const PACKET_SIZE: usize = 64;
/// Delay between frames.
pub const FRAME_INTERVAL_MS: u64 = 55;

const HEADER_CODE: u8 = 0x04;
const DISPLAY_CODE: u8 = 0xF2;
const PACKET_COUNT: u8 = 0x01;
const COLOR_CODE: u8 = 0x81;

/// Base color whose intensity is scaled by brightness (the value the official
/// tooling uses by default).
const BASE_COLOR: [u8; 3] = [0xF2, 0x00, 0x00];

const BOTTOM_OFFSET: usize = 0;
const TOP_OFFSET: usize = 4;

/// Header report sent before every data packet.
pub fn header_packet() -> [u8; PACKET_SIZE] {
    let mut p = [0u8; PACKET_SIZE];
    p[0] = HEADER_CODE;
    p[1] = DISPLAY_CODE;
    p[8] = PACKET_COUNT;
    p
}

/// Data report for the given brightness levels (0-100, clamped).
pub fn data_packet(top: u8, bottom: u8) -> [u8; PACKET_SIZE] {
    let mut p = [0u8; PACKET_SIZE];
    write_zone(&mut p, BOTTOM_OFFSET, bottom);
    write_zone(&mut p, TOP_OFFSET, top);
    p
}

fn write_zone(p: &mut [u8; PACKET_SIZE], offset: usize, brightness: u8) {
    let b = u16::from(brightness.min(100));
    p[offset] = COLOR_CODE;
    for (i, c) in BASE_COLOR.iter().enumerate() {
        p[offset + 1 + i] = (u16::from(*c) * b / 100) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_layout() {
        let h = header_packet();
        assert_eq!(&h[..9], &[0x04, 0xF2, 0, 0, 0, 0, 0, 0, 0x01]);
        assert!(h[9..].iter().all(|&b| b == 0));
    }

    #[test]
    fn zones_are_bottom_then_top() {
        let d = data_packet(100, 0);
        assert_eq!(&d[0..4], &[0x81, 0, 0, 0], "bottom slot");
        assert_eq!(&d[4..8], &[0x81, 0xF2, 0, 0], "top slot");
    }

    #[test]
    fn brightness_scales_and_clamps() {
        assert_eq!(data_packet(15, 0)[5], (0xF2u16 * 15 / 100) as u8);
        assert_eq!(data_packet(250, 0)[5], 0xF2);
    }
}
