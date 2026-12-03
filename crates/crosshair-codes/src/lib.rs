//! Offline decoders for the static appearance stored in game crosshair codes.

pub mod cs2;
pub mod valorant;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DecodeError {
    InvalidCode,
    UnsupportedVersion,
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidCode => "Invalid crosshair code. Copy the full code from the game.",
            Self::UnsupportedVersion => "This crosshair code version is not supported.",
        })
    }
}

impl std::error::Error for DecodeError {}
