//! Route badges: ` 6 ` in white on the Lexington Avenue line's green.
//!
//! Each route is drawn the way it appears on signs: its name, bold, in the line's
//! official color (BRD-9). Routes that share a trunk line share its color, so the 4, 5
//! and 6 are all green. An express adds a diamond, ` 6◆ `, as on the MTA's maps.

use anstyle::{Color, RgbColor};

use super::{Span, Style};

/// White text, for badges on dark colors.
const WHITE: RgbColor = RgbColor(0xFF, 0xFF, 0xFF);

/// Black text, for badges on light colors (the L's grey, the N Q R W's yellow).
const BLACK: RgbColor = RgbColor(0x00, 0x00, 0x00);

/// The background of a badge for a route with no official color, and of the shuttles.
const GREY: RgbColor = RgbColor(0x80, 0x81, 0x83);

/// Each route's badge colors, as (background, text): the MTA's official line colors.
const ROUTE_COLORS: [(&str, RgbColor, RgbColor); 24] = [
    ("1", RgbColor(0xEE, 0x35, 0x2E), WHITE),
    ("2", RgbColor(0xEE, 0x35, 0x2E), WHITE),
    ("3", RgbColor(0xEE, 0x35, 0x2E), WHITE),
    ("4", RgbColor(0x00, 0x93, 0x3C), WHITE),
    ("5", RgbColor(0x00, 0x93, 0x3C), WHITE),
    ("6", RgbColor(0x00, 0x93, 0x3C), WHITE),
    ("7", RgbColor(0xB9, 0x33, 0xAD), WHITE),
    ("A", RgbColor(0x00, 0x39, 0xA6), WHITE),
    ("C", RgbColor(0x00, 0x39, 0xA6), WHITE),
    ("E", RgbColor(0x00, 0x39, 0xA6), WHITE),
    ("B", RgbColor(0xFF, 0x63, 0x19), WHITE),
    ("D", RgbColor(0xFF, 0x63, 0x19), WHITE),
    ("F", RgbColor(0xFF, 0x63, 0x19), WHITE),
    ("M", RgbColor(0xFF, 0x63, 0x19), WHITE),
    ("G", RgbColor(0x6C, 0xBE, 0x45), WHITE),
    ("J", RgbColor(0x99, 0x66, 0x33), WHITE),
    ("Z", RgbColor(0x99, 0x66, 0x33), WHITE),
    ("L", RgbColor(0xA7, 0xA9, 0xAC), BLACK),
    ("N", RgbColor(0xFC, 0xCC, 0x0A), BLACK),
    ("Q", RgbColor(0xFC, 0xCC, 0x0A), BLACK),
    ("R", RgbColor(0xFC, 0xCC, 0x0A), BLACK),
    ("W", RgbColor(0xFC, 0xCC, 0x0A), BLACK),
    ("S", GREY, WHITE),
    ("SIR", RgbColor(0x00, 0x39, 0xA6), WHITE),
];

/// A route's badge colors as (background, text), if it has official ones.
fn route_colors(route: &str) -> Option<(RgbColor, RgbColor)> {
    ROUTE_COLORS
        .iter()
        .find(|(name, _, _)| *name == route)
        .map(|&(_, background, text)| (background, text))
}

/// Whether `route` is a route with its own badge colors: one of the routes riders know,
/// as named by [`route_name`](crate::arrivals::route_name).
///
/// ```
/// use subway::render::is_known_route;
///
/// assert!(is_known_route("6"));
/// assert!(is_known_route("SIR"));
/// assert!(!is_known_route("6X"));
/// assert!(!is_known_route("foo"));
/// ```
#[must_use]
pub fn is_known_route(route: &str) -> bool {
    route_colors(route).is_some()
}

/// The style of `route`'s badge: bold, in its official colors, or white on grey for a
/// route without any (BRD-9).
fn badge_style(route: &str) -> Style {
    let (background, text) = route_colors(route).unwrap_or((GREY, WHITE));
    Style::new()
        .bold()
        .fg_color(Some(Color::Rgb(text)))
        .bg_color(Some(Color::Rgb(background)))
}

/// A route's badge, ` 6 `, or ` 6◆ ` for an express (BRD-9).
///
/// The padding is part of the badge, inside its background color. The span is
/// [atomic](Span::atomic), so wrapping never splits it and trimming keeps its padding.
/// Routes without official colors are drawn white on grey.
///
/// ```
/// use subway::render::badge;
///
/// assert_eq!(badge("6", false).text(), " 6 ");
/// assert_eq!(badge("6", true).text(), " 6◆ ");
/// assert_eq!(badge("6", true).width(), 4);
/// assert!(badge("L", false).is_atomic());
/// ```
#[must_use]
pub fn badge(route: &str, express: bool) -> Span {
    let diamond = if express { "◆" } else { "" };
    Span::atomic(format!(" {route}{diamond} "), badge_style(route))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The badge's background color, as a hex string.
    fn background(span: &Span) -> Option<String> {
        match span.style().get_bg_color() {
            Some(Color::Rgb(RgbColor(r, g, b))) => Some(format!("#{r:02X}{g:02X}{b:02X}")),
            _ => None,
        }
    }

    /// The badge's text color, as a hex string.
    fn foreground(span: &Span) -> Option<String> {
        match span.style().get_fg_color() {
            Some(Color::Rgb(RgbColor(r, g, b))) => Some(format!("#{r:02X}{g:02X}{b:02X}")),
            _ => None,
        }
    }

    /// BRD-9: badges are bold, padded, and in the official colors, which are the
    /// Python version's table.
    #[test]
    fn badges_use_official_colors() {
        for (routes, bg, fg) in [
            ("1 2 3", "#EE352E", "#FFFFFF"),
            ("4 5 6", "#00933C", "#FFFFFF"),
            ("7", "#B933AD", "#FFFFFF"),
            ("A C E", "#0039A6", "#FFFFFF"),
            ("B D F M", "#FF6319", "#FFFFFF"),
            ("G", "#6CBE45", "#FFFFFF"),
            ("J Z", "#996633", "#FFFFFF"),
            ("L", "#A7A9AC", "#000000"),
            ("N Q R W", "#FCCC0A", "#000000"),
            ("S", "#808183", "#FFFFFF"),
            ("SIR", "#0039A6", "#FFFFFF"),
        ] {
            for route in routes.split(' ') {
                let span = badge(route, false);
                assert_eq!(span.text(), format!(" {route} "));
                assert_eq!(background(&span).as_deref(), Some(bg), "{route}");
                assert_eq!(foreground(&span).as_deref(), Some(fg), "{route}");
                assert!(span.style().get_effects().contains(anstyle::Effects::BOLD));
                assert!(is_known_route(route));
            }
        }
        assert_eq!(ROUTE_COLORS.len(), 24);
    }

    /// BRD-9: an express badge adds a diamond and keeps the route's colors.
    #[test]
    fn express_badges() {
        let express = badge("7", true);
        assert_eq!(express.text(), " 7◆ ");
        assert_eq!(express.width(), 4);
        assert_eq!(express.style(), badge("7", false).style());
    }

    /// BRD-9: unknown routes are white on grey.
    #[test]
    fn unknown_routes_are_grey() {
        let span = badge("T", false);
        assert_eq!(span.text(), " T ");
        assert_eq!(background(&span).as_deref(), Some("#808183"));
        assert_eq!(foreground(&span).as_deref(), Some("#FFFFFF"));
        assert!(!is_known_route("T"));
    }
}
