//! Counter-Strike crosshair share codes. Byte layouts and reference vectors:
//! <https://github.com/akiver/csgo-sharecode/blob/139b9e284756110b44a894331f285b0ddabdf6ef/doc/code_layout.md>

use crate::DecodeError::{self, InvalidCode, UnsupportedVersion};
use crate::EncodeError;

const ALPHABET: &[u8] = b"ABCDEFGHJKLMNOPQRSTUVWXYZabcdefhijkmnopqrstuvwxyz23456789";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outline {
    None,
    Full(f32),
    TopLeft,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crosshair {
    /// Old CS:GO codes use console units. Pixel formats use the author's screen height.
    pub screen_height: Option<u16>,
    pub style: u8,
    pub color: [u8; 4],
    pub outline_color: [u8; 4],
    pub outline: Outline,
    pub gap: f32,
    pub length: f32,
    pub thickness: f32,
    pub dot: bool,
    pub t_style: bool,
    pub split_ratio: f32,
}

pub fn decode(code: &str) -> Result<Crosshair, DecodeError> {
    if let Some(groups) = code.strip_prefix("CSGO-") {
        if groups.len() != 29 || !groups.split('-').all(|group| group.len() == 5) {
            return Err(InvalidCode);
        }
        let b = unpack::<18>(groups.bytes().rev().filter(|&c| c != b'-'))?;
        return match b[1] {
            1 => Ok(classic(&b)),
            3 | 4 => pixels(&b),
            _ => Err(UnsupportedVersion),
        };
    }
    let digits = code
        .strip_prefix("CS")
        .filter(|s| s.len() == 44)
        .ok_or(InvalidCode)?;
    let b = unpack::<32>(digits.bytes().rev())?;
    if b[1] != 1 {
        return Err(UnsupportedVersion);
    }
    let height = u16::from_le_bytes([b[2], b[3]]);
    if height == 0 {
        return Err(InvalidCode);
    }
    let bits = u32::from_le_bytes([b[18], b[19], b[20], b[21]]);
    Ok(Crosshair {
        screen_height: Some(height.max(240)),
        style: (b[4] & 31).min(9),
        dot: b[4] & 64 != 0,
        t_style: b[4] & 128 != 0,
        color: [b[5], b[6], b[7], b[8]],
        outline_color: [b[9], b[10], b[11], b[12]],
        outline: pixel_outline(b[13] >> 6),
        thickness: f32::from((b[13] & 63).min(32)),
        gap: f32::from(i16::from_le_bytes([b[14], b[15]]).clamp(-3840, 3840)),
        length: f32::from(b[16]),
        split_ratio: ((bits >> 21) & 127).min(100) as f32 / 100.0,
    })
}

/// Write a current CS2 code. Dimensions are pixels at the supplied screen height.
pub fn encode(c: &Crosshair) -> Result<String, EncodeError> {
    let height = c.screen_height.filter(|h| *h >= 240).ok_or(EncodeError(
        "CS2 needs a reference screen height of at least 240 pixels.",
    ))?;
    if c.style > 9 || !(0.0..=1.0).contains(&c.split_ratio) {
        return Err(EncodeError("Invalid CS2 style or split ratio."));
    }
    let mode = match c.outline {
        Outline::None => 0,
        Outline::Full(1.0) => 1,
        Outline::TopLeft => 2,
        Outline::Full(_) => return Err(EncodeError("CS2 supports a one-pixel full outline.")),
    };
    let integer = |n: f32, min: f32, max: f32, message| {
        if n.fract() == 0.0 && (min..=max).contains(&n) {
            Ok(n as i16)
        } else {
            Err(EncodeError(message))
        }
    };
    let thickness = integer(
        c.thickness,
        0.0,
        32.0,
        "CS2 thickness must be 0–32 whole pixels.",
    )?;
    let gap = integer(
        c.gap,
        -3840.0,
        3840.0,
        "CS2 gap must be -3840–3840 whole pixels.",
    )?;
    let length = integer(
        c.length,
        0.0,
        255.0,
        "CS2 arm length must be 0–255 whole pixels.",
    )?;
    let mut bytes = [0u8; 32];
    bytes[1] = 1;
    bytes[2..4].copy_from_slice(&height.to_le_bytes());
    bytes[4] = c.style | (u8::from(c.dot) << 6) | (u8::from(c.t_style) << 7);
    bytes[5..9].copy_from_slice(&c.color);
    bytes[9..13].copy_from_slice(&c.outline_color);
    bytes[13] = mode << 6 | thickness as u8;
    bytes[14..16].copy_from_slice(&gap.to_le_bytes());
    bytes[16] = length as u8;
    // Keep the reference profile's spread and scope defaults for new static codes.
    bytes[17] = 181;
    let split = 3 | (100 << 7) | (5 << 14) | (((c.split_ratio * 100.0).round() as u32) << 21);
    bytes[18..22].copy_from_slice(&split.to_le_bytes());
    bytes[22] = 90;
    bytes[0] = checksum(&bytes);
    let mut code = String::with_capacity(46);
    code.push_str("CS");
    for _ in 0..44 {
        let mut remainder = 0u16;
        for byte in &mut bytes {
            let value = (remainder << 8) | u16::from(*byte);
            *byte = (value / 57) as u8;
            remainder = value % 57;
        }
        code.push(char::from(ALPHABET[usize::from(remainder)]));
    }
    Ok(code)
}

fn checksum(bytes: &[u8]) -> u8 {
    bytes[1..].iter().copied().fold(0u8, u8::wrapping_add)
}

fn unpack<const N: usize>(digits: impl Iterator<Item = u8>) -> Result<[u8; N], DecodeError> {
    let mut bytes = [0u8; N];
    for digit in digits {
        let mut carry = ALPHABET
            .iter()
            .position(|&c| c == digit)
            .ok_or(InvalidCode)? as u16;
        for byte in bytes.iter_mut().rev() {
            carry += u16::from(*byte) * 57;
            *byte = carry as u8;
            carry >>= 8;
        }
        if carry != 0 {
            return Err(InvalidCode);
        }
    }
    if checksum(&bytes) != bytes[0] {
        return Err(InvalidCode);
    }
    Ok(bytes)
}

fn classic(b: &[u8; 18]) -> Crosshair {
    let [r, g, blue] = match b[10] & 7 {
        0 => [255, 0, 0],
        1 => [0, 255, 0],
        2 => [255, 255, 0],
        3 => [0, 0, 255],
        4 => [0, 255, 255],
        _ => [b[4], b[5], b[6]],
    };
    Crosshair {
        screen_height: None,
        style: (b[13] >> 1) & 7,
        color: [r, g, blue, if b[13] & 64 != 0 { b[7] } else { 255 }],
        outline_color: [0, 0, 0, 255],
        outline: if b[10] & 8 != 0 {
            Outline::Full(f32::from(b[3]) / 2.0)
        } else {
            Outline::None
        },
        gap: f32::from(b[2] as i8) / 10.0,
        length: f32::from(b[14]) / 10.0,
        thickness: f32::from(b[12]) / 10.0,
        dot: b[13] & 16 != 0,
        t_style: b[13] & 128 != 0,
        split_ratio: f32::from(b[11] >> 4) / 10.0,
    }
}

fn pixel_outline(mode: u8) -> Outline {
    match mode {
        0 => Outline::None,
        1 => Outline::Full(1.0),
        _ => Outline::TopLeft,
    }
}

fn pixels(b: &[u8; 18]) -> Result<Crosshair, DecodeError> {
    let height = u16::from_le_bytes([b[14], b[15]]);
    if height == 0 {
        return Err(InvalidCode);
    }
    let bits = u32::from_le_bytes([b[10], b[11], b[12], b[13]]);
    Ok(Crosshair {
        screen_height: Some(height),
        style: b[2] & 15,
        color: [b[3], b[4], b[5], b[6]],
        outline_color: [0, 0, 0, 255],
        outline: pixel_outline(if b[1] == 3 {
            (b[2] >> 5) & 1
        } else {
            (b[13] >> 4) & 3
        }),
        gap: f32::from(b[7]),
        length: f32::from(b[8]),
        thickness: ((bits >> 23) & 31) as f32,
        dot: b[2] & 64 != 0,
        t_style: b[2] & 128 != 0,
        split_ratio: ((bits >> 16) & 127) as f32 / 100.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_codes_cover_each_byte_layout() {
        let classic = decode("CSGO-Cn37R-YE7vo-pLCAL-aURmZ-z6zkG").unwrap();
        assert_eq!(
            (classic.gap, classic.length, classic.thickness),
            (-1.3, 4.6, 1.2)
        );
        assert_eq!(classic.color, [175, 81, 213, 137]);
        assert!(classic.dot && classic.t_style);
        let dot = decode("CSGO-MnUCC-89iG7-2cVar-wy7Yn-amCpF").unwrap();
        assert_eq!(
            (dot.style, dot.thickness, dot.outline),
            (6, 3.0, Outline::Full(1.0))
        );
        assert_eq!(dot.color, [252, 15, 192, 255]);
        let legacy = decode("CSGO-sP6xU-TSyN9-sZcO5-2D48M-UppkP").unwrap();
        let current = decode("CSvbPubOq37zTGqtsPTP5QTrp5CB4xFXiKRLfzJsm49ZRe").unwrap();
        assert_eq!(
            encode(&current).unwrap(),
            "CSvbPubOq37zTGqtsPTP5QTrp5CB4xFXiKRLfzJsm49ZRe"
        );
        assert_eq!(legacy, current);
        assert_eq!(
            (current.color, current.length, current.screen_height),
            ([255, 0, 0, 255], 5.0, Some(768))
        );
    }

    #[test]
    fn rejects_match_codes_unknown_versions_and_damaged_codes() {
        assert_eq!(
            decode("CSGO-L9spZ-ihuov-cyhtE-kxbqa-FkBAA"),
            Err(InvalidCode)
        );
        assert_eq!(
            decode("CSGO-eRqP8-AkrwM-3Wsqh-pKDTh-eAPtQ"),
            Err(UnsupportedVersion)
        );
        assert_eq!(
            decode("CSwbPubOq37zTGqtsPTP5QTrp5CB4xFXiKRLfzJsm49ZRe"),
            Err(InvalidCode)
        );
    }
}
