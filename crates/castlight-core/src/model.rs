//! Microphone models Castlight can recognise.
//!
//! The stable id is shared with the app, which uses it to pick the component
//! that draws the mic. Adding a model means adding a variant here, giving it an
//! id and teaching [`MicModel::from_ids`] its USB ids; nothing else changes.

use crate::protocol;

/// A microphone model whose light Castlight can drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicModel {
    QuadCast2,
}

impl MicModel {
    /// Stable, lowercase id used by the app (`model` in the status payload).
    pub const fn id(self) -> &'static str {
        match self {
            MicModel::QuadCast2 => "quadcast2",
        }
    }

    /// Human-readable name, for the CLI.
    pub const fn name(self) -> &'static str {
        match self {
            MicModel::QuadCast2 => "QuadCast 2",
        }
    }

    /// The model behind a USB (vendor id, product id) pair.
    pub const fn from_ids(vendor_id: u16, product_id: u16) -> Option<Self> {
        match (vendor_id, product_id) {
            (protocol::VENDOR_ID, protocol::PRODUCT_ID) => Some(MicModel::QuadCast2),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quadcast2_ids_resolve() {
        assert_eq!(
            MicModel::from_ids(protocol::VENDOR_ID, protocol::PRODUCT_ID),
            Some(MicModel::QuadCast2)
        );
    }

    #[test]
    fn unknown_ids_do_not() {
        assert_eq!(MicModel::from_ids(0x1234, 0x5678), None);
        // The audio device of the same vendor is not a lighting model.
        assert_eq!(MicModel::from_ids(0x03F0, 0x07B4), None);
    }

    #[test]
    fn id_is_stable() {
        assert_eq!(MicModel::QuadCast2.id(), "quadcast2");
    }
}
