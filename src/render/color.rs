//! How a stream shows colors: not at all, from the 256-color palette, or in full
//! 24-bit color (OUT-2a).
//!
//! [`term`](crate::term) decides the mode for each stream, and
//! [`Text::render`](super::Text::render) writes the text accordingly. Colors are
//! 24-bit; on a terminal that doesn't say it shows 24-bit color, each becomes the
//! nearest color of the standard 256-color palette, chosen exactly as Rich (which the
//! Python version used) chose it. Badges are the exception: their backgrounds come
//! from a fixed table of palette colors, so that every line's color stays distinct
//! (BRD-9).

use anstyle::{Ansi256Color, Color, RgbColor, Style};

use super::badge::badge_ansi256;

/// How to write colors to a stream: the decision [`Text::render`](super::Text::render)
/// and the [`term`](crate::term) streams need.
///
/// Ask [`Stream::color`](crate::term::Stream::color) for the mode of a real stream.
///
/// ```
/// use subway::render::{ColorMode, Style, Text, badge};
///
/// let text = Text::styled("⚠", Style::new().bold());
/// assert_eq!(text.render(ColorMode::TrueColor), "\u{1b}[1m⚠\u{1b}[0m");
/// assert_eq!(text.render(ColorMode::Off), "⚠");
///
/// // The 6's green, #00933C, is 256-palette color 28.
/// let six = Text::from(badge("6", false));
/// assert!(six.render(ColorMode::TrueColor).contains("\u{1b}[48;2;0;147;60m"));
/// assert!(six.render(ColorMode::Ansi256).contains("\u{1b}[48;5;28m"));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    /// No colors or other styling: plain text, for a file, a pipe, or `NO_COLOR`.
    Off,
    /// Styles with each 24-bit color replaced by the nearest of the standard 256
    /// terminal colors, for terminals that don't say they show 24-bit color. Badges
    /// get palette colors of their own, which keep different lines' colors distinct.
    Ansi256,
    /// Styles with colors written as they are, in 24-bit color.
    TrueColor,
}

impl ColorMode {
    /// `style` as it's written in this mode: in [`Ansi256`](ColorMode::Ansi256), its
    /// 24-bit colors are replaced by their [nearest](nearest_ansi256) 256-palette
    /// colors (OUT-2a), except that a background in one of the badges' official
    /// colors gets the badges' own palette color (BRD-9). Otherwise it's unchanged.
    /// Colors that are already from a palette are left alone.
    ///
    /// Only badges have those backgrounds; the same colors as text are mapped as
    /// any other color is.
    pub(super) fn adapt(self, style: Style) -> Style {
        if self != ColorMode::Ansi256 {
            return style;
        }
        let downgrade = |color: Option<Color>| match color {
            Some(Color::Rgb(rgb)) => Some(Color::Ansi256(nearest_ansi256(rgb))),
            other => other,
        };
        let background = match style.get_bg_color() {
            Some(Color::Rgb(rgb)) => badge_ansi256(rgb).map(Color::Ansi256),
            _ => None,
        }
        .or_else(|| downgrade(style.get_bg_color()));
        style
            .fg_color(downgrade(style.get_fg_color()))
            .bg_color(background)
            .underline_color(downgrade(style.get_underline_color()))
    }
}

/// The color of the standard 256-color palette that Rich would use for `color` on a
/// terminal without 24-bit color (OUT-2a): Rich's `Color.downgrade` to
/// `ColorSystem.EIGHT_BIT`, step for step.
///
/// - A color with an HLS saturation under 15% is taken as grey: its lightness picks one
///   of 26 greys, black (16), the 24-step grey ramp (232–255) or white (231).
/// - Any other color goes to the 6×6×6 color cube (16–231). Each component picks a
///   level there: the cube's levels are 0, 95, 135, 175, 215 and 255, so below 95 a
///   component is scaled by 95 and above it by 40.
///
/// Rounding is to the nearest whole number, ties to even, as Python's `round` does,
/// and the arithmetic is done in the same order with the same 64-bit floats, so even
/// the colors exactly between two palette colors map as they did in Python.
pub(super) fn nearest_ansi256(color: RgbColor) -> Ansi256Color {
    let RgbColor(red, green, blue) = color;
    let [r, g, b] = [red, green, blue].map(|component| f64::from(component) / 255.0);
    // Python's colorsys.rgb_to_hls, for the lightness and saturation only.
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    #[expect(clippy::manual_midpoint, reason = "the same arithmetic as colorsys")]
    let lightness = (max + min) / 2.0;
    #[expect(
        clippy::float_cmp,
        reason = "exactly equal components mean no saturation"
    )]
    let saturation = if max == min {
        0.0
    } else if lightness <= 0.5 {
        (max - min) / (max + min)
    } else {
        (max - min) / (2.0 - max - min)
    };
    if saturation < 0.15 {
        let index = match whole(lightness * 25.0) {
            0 => 16,
            25 => 231,
            grey => 231 + grey,
        };
        return Ansi256Color(index);
    }
    let level = |component: u8| {
        let component = f64::from(component);
        whole(if component < 95.0 {
            component / 95.0
        } else {
            1.0 + (component - 95.0) / 40.0
        })
    };
    Ansi256Color(16 + 36 * level(red) + 6 * level(green) + level(blue))
}

/// `value` rounded to a whole number, ties to even, as Python's `round` does. Only
/// used for values between 0 and 25.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the values are between 0 and 25"
)]
fn whole(value: f64) -> u8 {
    value.round_ties_even() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 256-palette index for a color given as `#RRGGBB`.
    fn index(hex: &str) -> u8 {
        let component = |at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap();
        nearest_ansi256(RgbColor(component(1), component(3), component(5))).index()
    }

    /// OUT-2a: colors map to the palette as Rich mapped them. The expected indices
    /// were generated once with Rich 15.0.0:
    /// `Color.from_triplet(ColorTriplet(r, g, b)).downgrade(ColorSystem.EIGHT_BIT).number`.
    #[test]
    fn maps_like_rich() {
        for (hex, expected) in [
            // The cube's corners and levels.
            ("#FF0000", 196),
            ("#FFFF00", 226),
            ("#0000FF", 21),
            ("#005FFF", 27),
            // Rounding at the edge of the first level.
            ("#2F0000", 16),
            ("#300000", 52),
            // Ties between two levels round to even: 115, 155, 195, 235.
            ("#730000", 88),
            ("#9B0000", 88),
            ("#C30000", 160),
            ("#EB0000", 160),
            // Greys, including near-greys and ties between two greys.
            ("#000000", 16),
            ("#050505", 16),
            ("#191A1A", 233),
            ("#1A1919", 233),
            ("#4C4C4D", 239),
            ("#4D4C4C", 239),
            ("#5E5F60", 240),
            ("#808080", 244),
            ("#FAFAFA", 231),
            ("#FFFEFF", 231),
            ("#FFFFFF", 231),
            // A light blue-grey, just saturated enough to map to the cube, not the greys.
            ("#D0D8E0", 188),
        ] {
            assert_eq!(index(hex), expected, "{hex}");
        }
    }

    /// OUT-2a: only the 256-color mode changes colors, and only 24-bit ones.
    #[test]
    fn adapts_only_24_bit_colors_in_256_color_mode() {
        let style = Style::new()
            .bold()
            .fg_color(Some(RgbColor(0xFF, 0xFF, 0xFF).into()))
            .bg_color(Some(RgbColor(0x00, 0x00, 0xFF).into()))
            .underline_color(Some(RgbColor(0xFF, 0x00, 0x00).into()));
        assert_eq!(
            ColorMode::Ansi256.adapt(style),
            Style::new()
                .bold()
                .fg_color(Some(Ansi256Color(231).into()))
                .bg_color(Some(Ansi256Color(21).into()))
                .underline_color(Some(Ansi256Color(196).into()))
        );
        assert_eq!(ColorMode::TrueColor.adapt(style), style);
        assert_eq!(ColorMode::Off.adapt(style), style);

        let palette = Style::new()
            .fg_color(Some(anstyle::AnsiColor::Yellow.into()))
            .bg_color(Some(Ansi256Color(17).into()));
        assert_eq!(ColorMode::Ansi256.adapt(palette), palette);
        assert_eq!(ColorMode::Ansi256.adapt(Style::new()), Style::new());
    }

    /// BRD-9, OUT-2a: a badge's official color is mapped by the badges' table as a
    /// background, and as Rich mapped it anywhere else. The 4 5 6's green is 28 on a
    /// badge, 29 as text.
    #[test]
    fn badge_backgrounds_use_their_own_table() {
        let green = RgbColor(0x00, 0x93, 0x3C);
        let style = Style::new()
            .fg_color(Some(green.into()))
            .bg_color(Some(green.into()))
            .underline_color(Some(green.into()));
        assert_eq!(
            ColorMode::Ansi256.adapt(style),
            Style::new()
                .fg_color(Some(Ansi256Color(29).into()))
                .bg_color(Some(Ansi256Color(28).into()))
                .underline_color(Some(Ansi256Color(29).into()))
        );
        assert_eq!(ColorMode::TrueColor.adapt(style), style);
    }
}
