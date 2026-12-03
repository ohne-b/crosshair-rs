//! Static primary crosshair from a VALORANT profile code. Omitted fields use
//! the game's defaults. ADS and scope sections never override the primary.
//! Field reference: <https://github.com/valapi/node-valapi/tree/9b9788db5c4dc7c8f4d59680e7459c9c22b69561/packages/@valapi/crosshair>

use crate::DecodeError::{self, InvalidCode, UnsupportedVersion};
use crate::EncodeError;
use std::fmt::Write as _;

const PALETTE: [[u8; 3]; 8] = [
    [255, 255, 255],
    [0, 255, 0],
    [127, 255, 0],
    [223, 255, 0],
    [255, 255, 0],
    [0, 255, 255],
    [255, 0, 255],
    [255, 0, 0],
];

#[derive(Clone, Debug, PartialEq)]
pub struct Lines {
    pub enabled: bool,
    pub opacity: f32,
    pub horizontal: u8,
    pub vertical: u8,
    pub unlinked: bool,
    pub thickness: u8,
    pub offset: u8,
    pub firing_error: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Crosshair {
    pub color: [u8; 4],
    pub outline: bool,
    pub outline_width: u8,
    pub outline_opacity: f32,
    pub dot: bool,
    pub dot_size: u8,
    pub dot_opacity: f32,
    pub override_firing_offset: bool,
    pub inner: Lines,
    pub outer: Lines,
}

impl Default for Crosshair {
    fn default() -> Self {
        let inner = Lines {
            enabled: true,
            opacity: 0.8,
            horizontal: 6,
            vertical: 6,
            unlinked: false,
            thickness: 2,
            offset: 3,
            firing_error: true,
        };
        Self {
            color: [255; 4],
            outline: true,
            outline_width: 1,
            outline_opacity: 0.5,
            dot: false,
            dot_size: 2,
            dot_opacity: 1.0,
            override_firing_offset: false,
            outer: Lines {
                opacity: 0.35,
                horizontal: 2,
                vertical: 2,
                offset: 10,
                ..inner.clone()
            },
            inner,
        }
    }
}

/// Write a primary profile. Shared game profiles express opacity in up to three decimals.
pub fn encode(c: &Crosshair) -> Result<String, EncodeError> {
    for opacity in [
        c.dot_opacity,
        c.outline_opacity,
        c.inner.opacity,
        c.outer.opacity,
    ] {
        if !(0.0..=1.0).contains(&opacity) || (opacity * 1000.0).round() / 1000.0 != opacity {
            return Err(EncodeError(
                "Use an opacity from 0 to 1 with up to three decimal places.",
            ));
        }
    }
    let defaults = Crosshair::default();
    let mut code = String::from("0;P");
    let [r, g, b, a] = c.color;
    if let Some(index) = PALETTE.iter().position(|rgb| *rgb == [r, g, b] && a == 255) {
        field(&mut code, "c", index, 0);
    } else {
        write!(code, ";c;8;u;{r:02X}{g:02X}{b:02X}{a:02X};b;1").unwrap();
    }
    field(&mut code, "h", u8::from(c.outline), 1);
    field(&mut code, "t", c.outline_width, defaults.outline_width);
    field(&mut code, "o", c.outline_opacity, defaults.outline_opacity);
    field(&mut code, "d", u8::from(c.dot), 0);
    field(&mut code, "z", c.dot_size, defaults.dot_size);
    field(&mut code, "a", c.dot_opacity, defaults.dot_opacity);
    field(&mut code, "m", u8::from(c.override_firing_offset), 0);
    code.push_str(";f;0");
    for (prefix, lines, base) in [
        ('0', &c.inner, defaults.inner),
        ('1', &c.outer, defaults.outer),
    ] {
        for (key, value, default) in [
            ('b', u8::from(lines.enabled), 1),
            ('t', lines.thickness, base.thickness),
            ('l', lines.horizontal, base.horizontal),
            ('v', lines.vertical, base.vertical),
            ('g', u8::from(lines.unlinked), 0),
            ('o', lines.offset, base.offset),
            ('f', u8::from(lines.firing_error), 1),
        ] {
            field(&mut code, format_args!("{prefix}{key}"), value, default);
        }
        field(
            &mut code,
            format_args!("{prefix}a"),
            lines.opacity,
            base.opacity,
        );
        write!(code, ";{prefix}m;0").unwrap();
    }
    // Apply the same range and finite-number checks to incoming and outgoing codes.
    decode(&code)
        .map_err(|_| EncodeError("A VALORANT crosshair setting is outside the game's range."))?;
    Ok(code)
}

fn field<T: PartialEq + std::fmt::Display>(
    code: &mut String,
    key: impl std::fmt::Display,
    value: T,
    default: T,
) {
    if value != default {
        write!(code, ";{key};{value}").unwrap();
    }
}

pub fn decode(code: &str) -> Result<Crosshair, DecodeError> {
    if code.len() > 4096 {
        return Err(InvalidCode);
    }
    let mut fields = code.split_terminator(';').map(str::trim);
    let version = fields.next().ok_or(InvalidCode)?;
    if version != "0" {
        return Err(if version.parse::<u8>().is_ok() {
            UnsupportedVersion
        } else {
            InvalidCode
        });
    }
    let mut primary = Profile::default();
    let mut ads = Profile::default();
    let mut section = "0";
    while let Some(key) = fields.next() {
        if matches!(key, "P" | "A" | "S") {
            section = key;
            continue;
        }
        let value = fields.next().ok_or(InvalidCode)?;
        match section {
            "P" => primary.set(key, value)?,
            "A" => ads.set(key, value)?,
            "S" => match key {
                "b" | "d" => {
                    flag(value)?;
                }
                "c" => {
                    integer(value, 0, 8)?;
                }
                "o" => {
                    decimal(value, 1.0)?;
                }
                "s" => {
                    decimal(value, 4.0)?;
                }
                "t" => {
                    hex_color(value)?;
                }
                _ => return Err(InvalidCode),
            },
            _ => match key {
                "c" | "p" | "s" => {
                    flag(value)?;
                }
                _ => return Err(InvalidCode),
            },
        }
    }
    if let Some(&[r, g, b]) = PALETTE.get(usize::from(primary.palette)) {
        primary.crosshair.color = [r, g, b, 255];
    }
    Ok(primary.crosshair)
}

#[derive(Default)]
struct Profile {
    palette: u8,
    crosshair: Crosshair,
}

impl Profile {
    fn set(&mut self, key: &str, value: &str) -> Result<(), DecodeError> {
        let c = &mut self.crosshair;
        match key {
            "c" => self.palette = integer(value, 0, 8)?,
            "u" => c.color = hex_color(value)?,
            "h" => c.outline = flag(value)?,
            "t" => c.outline_width = integer(value, 1, 6)?,
            "o" => c.outline_opacity = decimal(value, 1.0)?,
            "d" => c.dot = flag(value)?,
            "z" => c.dot_size = integer(value, 1, 6)?,
            "a" => c.dot_opacity = decimal(value, 1.0)?,
            "m" => c.override_firing_offset = flag(value)?,
            "b" | "f" | "s" => {
                flag(value)?;
            }
            _ => {
                let (line, key, max_length, max_offset) = if let Some(key) = key.strip_prefix('0') {
                    (&mut c.inner, key, 20, 20)
                } else if let Some(key) = key.strip_prefix('1') {
                    (&mut c.outer, key, 10, 40)
                } else {
                    return Err(InvalidCode);
                };
                match key {
                    "b" => line.enabled = flag(value)?,
                    "a" => line.opacity = decimal(value, 1.0)?,
                    "t" => line.thickness = integer(value, 0, 10)?,
                    "l" => line.horizontal = integer(value, 0, max_length)?,
                    "v" => line.vertical = integer(value, 0, max_length)?,
                    "g" => line.unlinked = flag(value)?,
                    "o" => line.offset = integer(value, 0, max_offset)?,
                    "f" => line.firing_error = flag(value)?,
                    "m" => {
                        flag(value)?;
                    }
                    "s" | "e" => {
                        decimal(value, 3.0)?;
                    }
                    _ => return Err(InvalidCode),
                }
            }
        }
        Ok(())
    }
}

fn flag(value: &str) -> Result<bool, DecodeError> {
    match value {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(InvalidCode),
    }
}

fn decimal(value: &str, max: f32) -> Result<f32, DecodeError> {
    value
        .parse()
        .ok()
        .filter(|n| (0.0..=max).contains(n))
        .ok_or(InvalidCode)
}

fn integer(value: &str, min: u8, max: u8) -> Result<u8, DecodeError> {
    value
        .parse()
        .ok()
        .filter(|n| (min..=max).contains(n))
        .ok_or(InvalidCode)
}

fn hex_color(value: &str) -> Result<[u8; 4], DecodeError> {
    if !matches!(value.len(), 6 | 8) || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(InvalidCode);
    }
    let rgba = u32::from_str_radix(value, 16).map_err(|_| InvalidCode)?;
    Ok(if value.len() == 6 {
        rgba << 8 | 255
    } else {
        rgba
    }
    .to_be_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_uses_omitted_defaults_and_ignores_ads_and_scope_appearance() {
        let c = decode(
            "0;p;0;s;1;P;o;1;f;0;0t;1;0l;2;0a;1;0f;0;1l;0;A;o;1;d;1;z;1;0l;0;1l;0;S;c;0;s;0.75;o;1",
        )
        .unwrap();
        assert_eq!(
            (c.inner.horizontal, c.inner.thickness, c.outer.horizontal),
            (2, 1, 0)
        );
        assert_eq!(c.outline_opacity, 1.0);
        assert!(!c.dot);
        assert_eq!(decode("0;s;1").unwrap(), Crosshair::default());
        let custom = decode("0;P;u;FF99FFFF;c;8;0g;1;0v;3").unwrap();
        assert_eq!(custom.color, [255, 153, 255, 255]);
        assert!(custom.inner.unlinked);
        assert_eq!(custom.inner.vertical, 3);
        let code = encode(&custom).unwrap();
        assert!(code.contains(";c;8;u;FF99FFFF;b;1"));
        assert_eq!(decode(&code).unwrap(), custom);
        assert!(
            encode(&Crosshair {
                dot_opacity: f32::NAN,
                ..custom
            })
            .is_err()
        );
    }

    #[test]
    fn rejects_broken_fields_nonfinite_values_and_unknown_versions() {
        for code in [
            "0;P;d",
            "0;P;o;NaN",
            "0;P;0t;200",
            "0;P;u;NOTHEX",
            "0;P;d;A",
            "0;garbage;1",
        ] {
            assert_eq!(decode(code), Err(InvalidCode), "{code}");
        }
        assert_eq!(decode("1;P;d;1"), Err(UnsupportedVersion));
    }
}
