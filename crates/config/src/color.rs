use std::fmt;
use std::str::FromStr;

use serde::Deserialize;

/// A non-premultiplied sRGB color with every channel in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(try_from = "String")]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// Failure to parse a color string.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid color `{input}`: {reason}")]
pub struct ColorParseError {
    input: String,
    reason: &'static str,
}

const CHANNEL_MAX: f32 = 255.0;

impl Rgba {
    /// Builds a color from 8-bit channels and a `0.0..=1.0` alpha.
    pub fn from_u8(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self {
            r: f32::from(r) / CHANNEL_MAX,
            g: f32::from(g) / CHANNEL_MAX,
            b: f32::from(b) / CHANNEL_MAX,
            a,
        }
    }

    /// Returns the same color with a different alpha.
    pub fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    /// Returns the channels quantized to 8 bits, alpha included.
    pub fn to_u8(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a].map(|c| (c.clamp(0.0, 1.0) * CHANNEL_MAX).round() as u8)
    }

    /// Composites this color over `background` using the "over" operator.
    pub fn over(self, background: Self) -> Self {
        let alpha = self.a + background.a * (1.0 - self.a);
        if alpha <= 0.0 {
            return Self::from_u8(0, 0, 0, 0.0);
        }
        let mix = |fg: f32, bg: f32| (fg * self.a + bg * background.a * (1.0 - self.a)) / alpha;
        Self {
            r: mix(self.r, background.r),
            g: mix(self.g, background.g),
            b: mix(self.b, background.b),
            a: alpha,
        }
    }

    /// WCAG 2.x relative luminance. Alpha is ignored; composite first.
    pub fn relative_luminance(self) -> f32 {
        fn linear(c: f32) -> f32 {
            if c <= 0.039_28 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }

    /// WCAG 2.x contrast ratio between two opaque colors, in `1.0..=21.0`.
    pub fn contrast_ratio(self, other: Self) -> f32 {
        let (a, b) = (self.relative_luminance(), other.relative_luminance());
        let (lighter, darker) = if a >= b { (a, b) } else { (b, a) };
        (lighter + 0.05) / (darker + 0.05)
    }
}

impl fmt::Display for Rgba {
    /// Formats as `#rrggbb`, or `#rrggbbaa` when not fully opaque.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [r, g, b, a] = self.to_u8();
        write!(f, "#{r:02x}{g:02x}{b:02x}")?;
        if a != u8::MAX {
            write!(f, "{a:02x}")?;
        }
        Ok(())
    }
}

impl FromStr for Rgba {
    type Err = ColorParseError;

    /// Parses `#rrggbb`, `#rrggbbaa`, `rgb(r,g,b)` or `rgba(r,g,b,a)`.
    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let text = input.trim();
        let fail = |reason| ColorParseError {
            input: input.to_owned(),
            reason,
        };
        if let Some(hex) = text.strip_prefix('#') {
            parse_hex(hex).ok_or_else(|| fail("expected #rrggbb or #rrggbbaa"))
        } else if let Some(args) = function_args(text, "rgba") {
            parse_function(args, true).ok_or_else(|| fail("expected rgba(r, g, b, a)"))
        } else if let Some(args) = function_args(text, "rgb") {
            parse_function(args, false).ok_or_else(|| fail("expected rgb(r, g, b)"))
        } else {
            Err(fail("unrecognized format"))
        }
    }
}

impl TryFrom<String> for Rgba {
    type Error = ColorParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

fn parse_hex(hex: &str) -> Option<Rgba> {
    if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    let alpha = if hex.len() == 8 {
        f32::from(byte(6)?) / CHANNEL_MAX
    } else {
        1.0
    };
    Some(Rgba::from_u8(byte(0)?, byte(2)?, byte(4)?, alpha))
}

fn function_args<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.strip_prefix(name)?
        .trim_start()
        .strip_prefix('(')?
        .strip_suffix(')')
}

fn parse_function(args: &str, with_alpha: bool) -> Option<Rgba> {
    let parts: Vec<&str> = args.split(',').map(str::trim).collect();
    if parts.len() != if with_alpha { 4 } else { 3 } {
        return None;
    }
    let channel = |i: usize| parts[i].parse::<u8>().ok();
    let alpha = match parts.get(3) {
        Some(text) => text
            .parse::<f32>()
            .ok()
            .filter(|a| (0.0..=1.0).contains(a))?,
        None => 1.0,
    };
    Some(Rgba::from_u8(channel(0)?, channel(1)?, channel(2)?, alpha))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_forms() {
        let c: Rgba = "#111316".parse().unwrap();
        assert_eq!(c.to_u8(), [0x11, 0x13, 0x16, 255]);
        let c: Rgba = "#11131680".parse().unwrap();
        assert_eq!(c.to_u8()[3], 0x80);
    }

    #[test]
    fn parses_rgba_function() {
        let c: Rgba = "rgba(17, 19, 22, .93)".parse().unwrap();
        assert_eq!(c.to_u8()[..3], [17, 19, 22]);
        assert!((c.a - 0.93).abs() < 1e-6);
        let c: Rgba = "rgb(0,0,0)".parse().unwrap();
        assert_eq!(c.a, 1.0);
    }

    #[test]
    fn rejects_malformed_colors() {
        for bad in [
            "",
            "#12345",
            "#gggggg",
            "111316",
            "rgba(1,2,3)",
            "rgba(1,2,3,2)",
            "rgba(256,0,0,1)",
            "#é11316",
        ] {
            assert!(bad.parse::<Rgba>().is_err(), "{bad:?} should not parse");
        }
    }

    #[test]
    fn display_round_trips() {
        for text in ["#111316", "#11131680"] {
            let c: Rgba = text.parse().unwrap();
            assert_eq!(c.to_string(), text);
        }
    }

    #[test]
    fn contrast_matches_wcag_extremes() {
        let black: Rgba = "#000000".parse().unwrap();
        let white: Rgba = "#ffffff".parse().unwrap();
        assert!((black.contrast_ratio(white) - 21.0).abs() < 1e-3);
        assert!((white.contrast_ratio(white) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn composites_over_opaque_background() {
        let white: Rgba = "#ffffff".parse().unwrap();
        let black: Rgba = "#000000".parse().unwrap();
        let out = black.with_alpha(0.5).over(white);
        assert_eq!(out.a, 1.0);
        assert!((out.r - 0.5).abs() < 1e-6);
    }
}
