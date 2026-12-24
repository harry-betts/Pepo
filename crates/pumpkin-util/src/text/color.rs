use colored::{ColoredString, Colorize};
use serde::{Deserialize, Deserializer, Serialize};

/// Text color for chat components.
///
/// Colors can be specified in three ways:
/// - `Reset` - Uses the default color for the context
/// - `Rgb` - A custom RGB color (e.g. "#FF55AA")
/// - `Named` - One of the 16 standard Minecraft named colors
#[derive(Default, Debug, Clone, Copy, Serialize, PartialEq, Eq, Hash)]
#[serde(untagged)]
pub enum Color {
    /// The default color for the text will be used, which varies by context
    /// (in some cases, it's white; in others, it's black; in still others, it
    /// is a shade of gray that isn't normally used on text).
    #[default]
    Reset,
    /// An RGB color specified as a hex string like "#RRGGBB".
    Rgb(RGBColor),
    /// One of the 16 named Minecraft colors.
    Named(NamedColor),
}

/// Converts HSV (Hue, Saturation, Value) color values to RGB.
///
/// # Arguments
/// - `h` – Hue in degrees (0-360)
/// - `s` – Saturation as a float (0-1)
/// - `v` – Value (brightness) as a float (0-1)
///
/// # Returns
/// A tuple of (red, green, blue) as u8 values (0-255).
#[must_use]
#[expect(clippy::many_single_char_names)]
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h as i32 / 60) % 6 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    (
        ((r + m) * 255.0) as u8,
        ((g + m) * 255.0) as u8,
        ((b + m) * 255.0) as u8,
    )
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;

        if s == "reset" {
            Ok(Self::Reset)
        } else if let Some(hex) = s.strip_prefix('#') {
            // vanilla (`TextColor.parseColor`) reads everything after the `#`
            // as one hexadecimal number and accepts it when it fits in 24 bits.
            match i32::from_str_radix(hex, 16) {
                Ok(rgb @ 0..=0x00FF_FFFF) => Ok(Self::Rgb(RGBColor::new(
                    (rgb >> 16) as u8,
                    (rgb >> 8) as u8,
                    rgb as u8,
                ))),
                _ => Err(serde::de::Error::custom(
                    "Hex color must be in the format '#RRGGBB'",
                )),
            }
        } else {
            Ok(Self::Named(NamedColor::try_from(s.as_str()).map_err(
                |()| serde::de::Error::custom("Invalid named color"),
            )?))
        }
    }
}

impl Color {
    /// Converts this color to a colored string for terminal output.
    ///
    /// # Arguments
    /// - `text` – The text to colorize.
    ///
    /// # Returns
    /// A `ColoredString` that can be printed to the terminal.
    #[must_use]
    pub fn console_color(&self, text: &str) -> ColoredString {
        match self {
            Self::Reset => text.clear(),
            Self::Named(color) => match color {
                NamedColor::Black => text.black(),
                NamedColor::DarkBlue => text.blue(),
                NamedColor::DarkGreen => text.green(),
                NamedColor::DarkAqua => text.cyan(),
                NamedColor::DarkRed => text.red(),
                NamedColor::DarkPurple => text.purple(),
                NamedColor::Gold => text.yellow(),
                NamedColor::Gray | NamedColor::DarkGray => text.bright_black(), // ?
                NamedColor::Blue => text.bright_blue(),
                NamedColor::Green => text.bright_green(),
                NamedColor::Aqua => text.bright_cyan(),
                NamedColor::Red => text.bright_red(),
                NamedColor::LightPurple => text.bright_purple(),
                NamedColor::Yellow => text.bright_yellow(),
                NamedColor::White => text.white(),
            },
            // TODO: Check if terminal supports true color
            Self::Rgb(color) => text.truecolor(color.red, color.green, color.blue),
        }
    }

    /// Creates a color from a legacy Minecraft color code.
    ///
    /// # Arguments
    /// - `code` – The legacy color code character (0-9, a-f).
    ///
    /// # Returns
    /// The corresponding `Color`, or `None` if the code is invalid.
    #[must_use]
    pub const fn from_legacy_code(code: char) -> Option<Self> {
        let named = match code.to_ascii_lowercase() {
            '0' => NamedColor::Black,
            '1' => NamedColor::DarkBlue,
            '2' => NamedColor::DarkGreen,
            '3' => NamedColor::DarkAqua,
            '4' => NamedColor::DarkRed,
            '5' => NamedColor::DarkPurple,
            '6' => NamedColor::Gold,
            '7' => NamedColor::Gray,
            '8' => NamedColor::DarkGray,
            '9' => NamedColor::Blue,
            'a' => NamedColor::Green,
            'b' => NamedColor::Aqua,
            'c' => NamedColor::Red,
            'd' => NamedColor::LightPurple,
            'e' => NamedColor::Yellow,
            'f' => NamedColor::White,
            _ => return None,
        };
        Some(Self::Named(named))
    }

    /// Creates an RGB color from a hex string.
    ///
    /// # Arguments
    /// - `hex` – The hex color string without '#' prefix, exactly 6 characters (RRGGBB).
    ///
    /// # Returns
    /// An RGB color, or `None` if the hex string is invalid.
    #[must_use]
    pub fn from_hex_str(hex: &str) -> Option<Self> {
        if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some(Self::Rgb(RGBColor::new(r, g, b)))
    }

    /// Downsamples custom RGB colors to the nearest named Minecraft color.
    #[must_use]
    pub fn downsample(&self) -> Self {
        match self {
            Self::Rgb(rgb) => Self::Named(rgb.to_nearest_named()),
            other => *other,
        }
    }
}

/// An RGB color with red, green, and blue components.
#[derive(Debug, Deserialize, Clone, Copy, Eq, Hash, PartialEq)]
pub struct RGBColor {
    /// The red component (0-255).
    pub red: u8,
    /// The green component (0-255).
    pub green: u8,
    /// The blue component (0-255).
    pub blue: u8,
}

impl RGBColor {
    /// Creates a new RGB color from component values.
    ///
    /// # Arguments
    /// - `red` – The red component (0-255).
    /// - `green` – The green component (0-255).
    /// - `blue` – The blue component (0-255).
    ///
    /// # Returns
    /// A new `RGBColor` instance.
    #[must_use]
    pub const fn new(red: u8, green: u8, blue: u8) -> Self {
        Self { red, green, blue }
    }

    /// Finds the closest standard 16 Minecraft named color using Euclidean RGB distance.
    #[must_use]
    pub fn to_nearest_named(&self) -> NamedColor {
        const ALL_NAMED: [NamedColor; 16] = [
            NamedColor::Black,
            NamedColor::DarkBlue,
            NamedColor::DarkGreen,
            NamedColor::DarkAqua,
            NamedColor::DarkRed,
            NamedColor::DarkPurple,
            NamedColor::Gold,
            NamedColor::Gray,
            NamedColor::DarkGray,
            NamedColor::Blue,
            NamedColor::Green,
            NamedColor::Aqua,
            NamedColor::Red,
            NamedColor::LightPurple,
            NamedColor::Yellow,
            NamedColor::White,
        ];
        let mut closest = NamedColor::White;
        let mut min_dist = u32::MAX;
        for named in ALL_NAMED {
            let rgb = named.to_rgb();
            let dr = i32::from(self.red) - i32::from(rgb.red);
            let dg = i32::from(self.green) - i32::from(rgb.green);
            let db = i32::from(self.blue) - i32::from(rgb.blue);
            let dist = (dr * dr + dg * dg + db * db) as u32;
            if dist < min_dist {
                min_dist = dist;
                closest = named;
            }
        }
        closest
    }
}

impl Serialize for RGBColor {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format!(
            "#{:02X}{:02X}{:02X}",
            self.red, self.green, self.blue
        ))
    }
}

/// An ARGB color with alpha, red, green, and blue components.
///
/// Used for advanced color effects like custom text shadows.
#[derive(Debug, Clone, Copy, Eq, Hash, PartialEq)]
pub struct ARGBColor {
    /// The alpha (transparency) component (0-255).
    pub alpha: u8,
    /// The red component (0-255).
    pub red: u8,
    /// The green component (0-255).
    pub green: u8,
    /// The blue component (0-255).
    pub blue: u8,
}

impl ARGBColor {
    /// Creates a new ARGB color from component values.
    ///
    /// # Arguments
    /// - `alpha` – The alpha (transparency) component (0-255, 0 = transparent, 255 = opaque).
    /// - `red` – The red component (0-255).
    /// - `green` – The green component (0-255).
    /// - `blue` – The blue component (0-255).
    ///
    /// # Returns
    /// A new `ARGBColor` instance.
    #[must_use]
    pub const fn new(alpha: u8, red: u8, green: u8, blue: u8) -> Self {
        Self {
            alpha,
            red,
            green,
            blue,
        }
    }

    /// Converts this ARGB color to a 32-bit signed integer (as used by Minecraft text `shadow_color`).
    #[must_use]
    pub const fn to_argb_int(&self) -> i32 {
        ((self.alpha as u32) << 24
            | (self.red as u32) << 16
            | (self.green as u32) << 8
            | (self.blue as u32)) as i32
    }

    /// Converts this ARGB color to a 32-bit unsigned integer.
    #[must_use]
    pub const fn to_argb_u32(&self) -> u32 {
        (self.alpha as u32) << 24
            | (self.red as u32) << 16
            | (self.green as u32) << 8
            | (self.blue as u32)
    }

    /// Constructs an `ARGBColor` from a 32-bit unsigned integer.
    #[must_use]
    pub const fn from_argb_u32(val: u32) -> Self {
        Self {
            alpha: (val >> 24) as u8,
            red: (val >> 16) as u8,
            green: (val >> 8) as u8,
            blue: val as u8,
        }
    }

    /// Constructs an `ARGBColor` from a 32-bit signed integer.
    #[must_use]
    pub const fn from_argb_int(val: i32) -> Self {
        Self::from_argb_u32(val as u32)
    }
}

impl<'de> Deserialize<'de> for ARGBColor {
    /// Vanilla `ExtraCodecs.ARGB_COLOR_DECODER`: an ARGB integer (signed or unsigned), a list of four floats
    /// (`[r, g, b, a]`, each 0..1) or the component map.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ArgbVisitor;
        impl<'de> serde::de::Visitor<'de> for ArgbVisitor {
            type Value = ARGBColor;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an ARGB integer, a list of four floats or a color map")
            }

            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<ARGBColor, E> {
                Ok(ARGBColor::from_argb_u32(v as u32))
            }

            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<ARGBColor, E> {
                Ok(ARGBColor::from_argb_u32(v as u32))
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<ARGBColor, A::Error> {
                let channel = |seq: &mut A| -> Result<u8, A::Error> {
                    let value: f32 = seq
                        .next_element()?
                        .ok_or_else(|| serde::de::Error::custom("expected four color channels"))?;
                    Ok((value.clamp(0.0, 1.0) * 255.0).round() as u8)
                };
                let red = channel(&mut seq)?;
                let green = channel(&mut seq)?;
                let blue = channel(&mut seq)?;
                let alpha = channel(&mut seq)?;
                Ok(ARGBColor::new(alpha, red, green, blue))
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<ARGBColor, A::Error> {
                let (mut alpha, mut red, mut green, mut blue) = (0u8, 0u8, 0u8, 0u8);
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "alpha" => alpha = map.next_value()?,
                        "red" => red = map.next_value()?,
                        "green" => green = map.next_value()?,
                        "blue" => blue = map.next_value()?,
                        _ => {
                            map.next_value::<serde::de::IgnoredAny>()?;
                        }
                    }
                }
                Ok(ARGBColor::new(alpha, red, green, blue))
            }
        }
        deserializer.deserialize_any(ArgbVisitor)
    }
}

impl Serialize for ARGBColor {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes([self.alpha, self.red, self.green, self.blue].as_ref())
    }
}

/// One of the 16 standard Minecraft named colors.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NamedColor {
    /// Black (#000000)
    Black = 0,
    /// Dark Blue (#0000AA)
    DarkBlue,
    /// Dark Green (#00AA00)
    DarkGreen,
    /// Dark Aqua (#00AAAA)
    DarkAqua,
    /// Dark Red (#AA0000)
    DarkRed,
    /// Dark Purple (#AA00AA)
    DarkPurple,
    /// Gold (#FFAA00)
    Gold,
    /// Gray (#AAAAAA)
    Gray,
    /// Dark Gray (#555555)
    DarkGray,
    /// Blue (#5555FF)
    Blue,
    /// Green (#55FF55)
    Green,
    /// Aqua (#55FFFF)
    Aqua,
    /// Red (#FF5555)
    Red,
    /// Light Purple (#FF55FF)
    LightPurple,
    /// Yellow (#FFFF55)
    Yellow,
    /// White (#FFFFFF)
    White,
}

impl NamedColor {
    /// Converts this named color to its corresponding RGB values.
    ///
    /// # Returns
    /// The RGB color equivalent of this named color.
    #[must_use]
    pub const fn to_rgb(&self) -> RGBColor {
        match self {
            Self::Black => RGBColor::new(0, 0, 0),
            Self::DarkBlue => RGBColor::new(0, 0, 170),
            Self::DarkGreen => RGBColor::new(0, 170, 0),
            Self::DarkAqua => RGBColor::new(0, 170, 170),
            Self::DarkRed => RGBColor::new(170, 0, 0),
            Self::DarkPurple => RGBColor::new(170, 0, 170),
            Self::Gold => RGBColor::new(255, 170, 0),
            Self::Gray => RGBColor::new(170, 170, 170),
            Self::DarkGray => RGBColor::new(85, 85, 85),
            Self::Blue => RGBColor::new(85, 85, 255),
            Self::Green => RGBColor::new(85, 255, 85),
            Self::Aqua => RGBColor::new(85, 255, 255),
            Self::Red => RGBColor::new(255, 85, 85),
            Self::LightPurple => RGBColor::new(255, 85, 255),
            Self::Yellow => RGBColor::new(255, 255, 85),
            Self::White => RGBColor::new(255, 255, 255),
        }
    }

    #[must_use]
    pub const fn to_legacy_char(&self) -> char {
        match self {
            Self::Black => '0',
            Self::DarkBlue => '1',
            Self::DarkGreen => '2',
            Self::DarkAqua => '3',
            Self::DarkRed => '4',
            Self::DarkPurple => '5',
            Self::Gold => '6',
            Self::Gray => '7',
            Self::DarkGray => '8',
            Self::Blue => '9',
            Self::Green => 'a',
            Self::Aqua => 'b',
            Self::Red => 'c',
            Self::LightPurple => 'd',
            Self::Yellow => 'e',
            Self::White => 'f',
        }
    }

    /// Returns the Minecraft string identifier of this named color (e.g. `"black"`, `"dark_blue"`).
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Black => "black",
            Self::DarkBlue => "dark_blue",
            Self::DarkGreen => "dark_green",
            Self::DarkAqua => "dark_aqua",
            Self::DarkRed => "dark_red",
            Self::DarkPurple => "dark_purple",
            Self::Gold => "gold",
            Self::Gray => "gray",
            Self::DarkGray => "dark_gray",
            Self::Blue => "blue",
            Self::Green => "green",
            Self::Aqua => "aqua",
            Self::Red => "red",
            Self::LightPurple => "light_purple",
            Self::Yellow => "yellow",
            Self::White => "white",
        }
    }
}

impl std::fmt::Display for NamedColor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl TryFrom<&str> for NamedColor {
    type Error = ();

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "black" => Ok(Self::Black),
            "dark_blue" => Ok(Self::DarkBlue),
            "dark_green" => Ok(Self::DarkGreen),
            "dark_aqua" => Ok(Self::DarkAqua),
            "dark_red" => Ok(Self::DarkRed),
            "dark_purple" => Ok(Self::DarkPurple),
            "gold" => Ok(Self::Gold),
            "gray" => Ok(Self::Gray),
            "dark_gray" => Ok(Self::DarkGray),
            "blue" => Ok(Self::Blue),
            "green" => Ok(Self::Green),
            "aqua" => Ok(Self::Aqua),
            "red" => Ok(Self::Red),
            "light_purple" => Ok(Self::LightPurple),
            "yellow" => Ok(Self::Yellow),
            "white" => Ok(Self::White),
            _ => Err(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Color, NamedColor, RGBColor};
    use serde::Deserialize;
    use serde::de::IntoDeserializer;
    use serde::de::value::{Error, StrDeserializer};

    fn parse(text: &str) -> Result<Color, Error> {
        let deserializer: StrDeserializer<Error> = text.into_deserializer();
        Color::deserialize(deserializer)
    }

    #[test]
    fn hex_colors_are_read() {
        assert_eq!(
            parse("#12aBcD").ok(),
            Some(Color::Rgb(RGBColor::new(0x12, 0xab, 0xcd)))
        );
        assert_eq!(
            Color::from_hex_str("12aBcD"),
            Some(Color::Rgb(RGBColor::new(0x12, 0xab, 0xcd)))
        );
        // Like vanilla, the digits after `#` are read as one hexadecimal number.
        assert_eq!(
            parse("#fff").ok(),
            Some(Color::Rgb(RGBColor::new(0, 0x0f, 0xff)))
        );
        assert_eq!(
            parse("#+12345").ok(),
            Some(Color::Rgb(RGBColor::new(1, 0x23, 0x45)))
        );
        assert_eq!(
            parse("#0000000ff").ok(),
            Some(Color::Rgb(RGBColor::new(0, 0, 0xff)))
        );
        assert_eq!(parse("reset").ok(), Some(Color::Reset));
        assert_eq!(parse("gold").ok(), Some(Color::Named(NamedColor::Gold)));
    }

    #[test]
    fn hex_colors_with_other_characters_are_rejected() {
        // Seven bytes after the `#` rule, but not six hex digits: the second
        // character takes two bytes.
        assert!(parse("#a\u{e9}123").is_err());
        assert!(parse("#\u{20ac}\u{20ac}").is_err());
        assert!(parse("#12345\u{e9}").is_err());
        assert!(parse("#12345g").is_err());
        assert!(parse("#").is_err());
        // The value has to fit in 24 bits.
        assert!(parse("#1000000").is_err());
        assert!(parse("#-1").is_err());
        assert!(parse("#fffffffff").is_err());

        assert_eq!(Color::from_hex_str("a\u{e9}123"), None);
        assert_eq!(Color::from_hex_str("\u{20ac}\u{20ac}"), None);
        assert_eq!(Color::from_hex_str("1234\u{e9}"), None);
        assert_eq!(Color::from_hex_str("+12345"), None);
        assert_eq!(Color::from_hex_str("12345"), None);
        assert_eq!(Color::from_hex_str(""), None);
    }
}
