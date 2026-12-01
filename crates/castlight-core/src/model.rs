//! Microphone models Castlight can recognise.
//!
//! The stable id is shared with the app, which uses it to pick the component
//! that draws the mic. Adding a model means adding a variant here, giving it an
//! id and teaching [`MicModel::from_ids`] its USB ids; nothing else changes.

use crate::protocol;

/// How well Castlight can drive a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    /// Castlight knows the protocol and sends frames to it.
    Supported,
    /// Recognised, but not driven yet. Nothing is ever sent to it.
    Untested,
}

/// A microphone model whose light Castlight can drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicModel {
    QuadCast2,
    QuadCastS,
    DuoCast,
    QuadCast2S,
}

impl MicModel {
    /// Stable, lowercase id used by the app (`model` in the status payload).
    pub const fn id(self) -> &'static str {
        match self {
            MicModel::QuadCast2 => "quadcast2",
            MicModel::QuadCastS => "quadcast-s",
            MicModel::DuoCast => "duocast",
            MicModel::QuadCast2S => "quadcast-2s",
        }
    }

    /// Human-readable name, for the CLI and the app.
    pub const fn name(self) -> &'static str {
        match self {
            MicModel::QuadCast2 => "QuadCast 2",
            MicModel::QuadCastS => "QuadCast S",
            MicModel::DuoCast => "DuoCast",
            MicModel::QuadCast2S => "QuadCast 2 S",
        }
    }

    /// Whether this model is expected to speak the classic lighting protocol
    /// in [`crate::protocol`] (`81 R G B` slots on interface 0). The QuadCast 2 S
    /// uses a different, newer protocol instead.
    pub const fn classic_protocol(self) -> bool {
        match self {
            MicModel::QuadCast2 | MicModel::QuadCastS | MicModel::DuoCast => true,
            MicModel::QuadCast2S => false,
        }
    }

    /// Whether Castlight may open this model and send frames to it.
    pub const fn support(self) -> Support {
        match self {
            MicModel::QuadCast2 => Support::Supported,
            MicModel::QuadCastS | MicModel::DuoCast | MicModel::QuadCast2S => Support::Untested,
        }
    }

    /// The model behind a USB (vendor id, product id) pair.
    pub const fn from_ids(vendor_id: u16, product_id: u16) -> Option<Self> {
        match (vendor_id, product_id) {
            (protocol::VENDOR_ID, protocol::PRODUCT_ID) => Some(MicModel::QuadCast2),

            // QuadCast S
            (0x0951, 0x171F) => Some(MicModel::QuadCastS),
            (0x03F0, 0x0F8B) => Some(MicModel::QuadCastS),
            (0x03F0, 0x028C) => Some(MicModel::QuadCastS),
            (0x03F0, 0x048C) => Some(MicModel::QuadCastS),
            (0x03F0, 0x068C) => Some(MicModel::QuadCastS),

            (0x03F0, 0x098C) => Some(MicModel::DuoCast),
            (0x03F0, 0x02B5) => Some(MicModel::QuadCast2S),

            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_table() {
        let rows = [
            (
                0x03F0u16,
                0x09AFu16,
                MicModel::QuadCast2,
                "quadcast2",
                "QuadCast 2",
                Support::Supported,
            ),
            (
                0x0951,
                0x171F,
                MicModel::QuadCastS,
                "quadcast-s",
                "QuadCast S",
                Support::Untested,
            ),
            (
                0x03F0,
                0x0F8B,
                MicModel::QuadCastS,
                "quadcast-s",
                "QuadCast S",
                Support::Untested,
            ),
            (
                0x03F0,
                0x028C,
                MicModel::QuadCastS,
                "quadcast-s",
                "QuadCast S",
                Support::Untested,
            ),
            (
                0x03F0,
                0x048C,
                MicModel::QuadCastS,
                "quadcast-s",
                "QuadCast S",
                Support::Untested,
            ),
            (
                0x03F0,
                0x068C,
                MicModel::QuadCastS,
                "quadcast-s",
                "QuadCast S",
                Support::Untested,
            ),
            (
                0x03F0,
                0x098C,
                MicModel::DuoCast,
                "duocast",
                "DuoCast",
                Support::Untested,
            ),
            (
                0x03F0,
                0x02B5,
                MicModel::QuadCast2S,
                "quadcast-2s",
                "QuadCast 2 S",
                Support::Untested,
            ),
        ];

        for (vid, pid, model, id, name, support) in rows {
            assert_eq!(
                MicModel::from_ids(vid, pid),
                Some(model),
                "{vid:04X}:{pid:04X}"
            );
            assert_eq!(model.id(), id);
            assert_eq!(model.name(), name);
            assert_eq!(model.support(), support);
        }
    }

    #[test]
    fn only_the_quadcast_2s_skips_the_classic_protocol() {
        for model in [MicModel::QuadCast2, MicModel::QuadCastS, MicModel::DuoCast] {
            assert!(model.classic_protocol(), "{}", model.name());
        }
        assert!(!MicModel::QuadCast2S.classic_protocol());
    }

    #[test]
    fn unknown_ids_do_not() {
        assert_eq!(MicModel::from_ids(0x1234, 0x5678), None);
        // The audio device of the same vendor is not a lighting model.
        assert_eq!(MicModel::from_ids(0x03F0, 0x07B4), None);
    }
}
