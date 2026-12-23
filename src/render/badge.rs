//! Route badges: ` 6 ` in white on the Lexington Avenue line's green.
//!
//! Each route is drawn the way it appears on signs: its name, bold, in the line's
//! official color (BRD-9). Routes that share a trunk line share its color, so the 4, 5
//! and 6 are all green. An express adds a diamond, ` 6◆ `, as on the MTA's maps.
//!
//! On a terminal without 24-bit color ([`ColorMode::Ansi256`](super::ColorMode::Ansi256)),
//! badges use palette colors picked so that lines with different colors still look
//! different.
//!
//! Alert text names routes in brackets, `[4][5][6]`; [`route_text`] draws those as
//! badges too.

use anstyle::{Ansi256Color, Color, RgbColor};

use super::{Span, Style, Text};
use crate::arrivals::route_name;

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

/// Each badge background's color in the 256-color palette, for terminals without
/// 24-bit color (BRD-9). Every distinct official color has its own palette color;
/// lines that share an official color (A C E and SIR, S and unknown routes) share one.
///
/// Other colors are mapped as Rich did (OUT-2a), but that maps the 1 2 3's red and the
/// B D F M's orange both to 202, so the badges couldn't be told apart. These were
/// chosen instead by perceptual distance, CIEDE2000 ΔE in CIELAB: the set of distinct
/// palette colors with the smallest total ΔE to the official colors, taken from the
/// 6×6×6 cube and the grey ramp (16–255). The first 16 colors are left out because
/// terminals theme them. As it turns out, each is also the palette color nearest its
/// official one, and they all differ. The most alike stay about as far apart as the
/// official colors are: the 1 2 3 and the B D F M are ΔE 11.9 apart (13.7 officially),
/// the L and the S 13.2 (13.1), the 4 5 6 and the G 15.4 (15.8).
///
/// Badge text keeps its official white or black (231 or 16). Where the official colors
/// reach WCAG's 4.5:1 contrast, the palette colors do too; elsewhere their contrast is
/// at least as high, except the 1 2 3's, 4.00:1 against 4.05:1.
const ANSI256_BACKGROUNDS: [(RgbColor, u8); 10] = [
    // 1 2 3: #FF0000, ΔE 5.37. (Rich's 202 is ΔE 14.40, and the B D F M's color.)
    (RgbColor(0xEE, 0x35, 0x2E), 196),
    // 4 5 6: #008700, ΔE 6.96. (Rich: 29, ΔE 10.31.)
    (RgbColor(0x00, 0x93, 0x3C), 28),
    // 7: #D700AF, ΔE 4.95. (Rich: 133, ΔE 8.36.)
    (RgbColor(0xB9, 0x33, 0xAD), 163),
    // A C E, SIR: #0000D7, ΔE 11.16. (Rich: 25, ΔE 13.31.) 19, #0000AF, is ΔE 11.26.
    (RgbColor(0x00, 0x39, 0xA6), 20),
    // B D F M: #FF5F00, ΔE 1.52, as Rich chose.
    (RgbColor(0xFF, 0x63, 0x19), 202),
    // G: #5FAF00, ΔE 5.94. (Rich: 71, ΔE 7.24.)
    (RgbColor(0x6C, 0xBE, 0x45), 70),
    // J Z: #AF5F00, ΔE 7.39. (Rich: 95, ΔE 18.84.)
    (RgbColor(0x99, 0x66, 0x33), 130),
    // L: #A8A8A8, ΔE 1.75, as Rich chose.
    (RgbColor(0xA7, 0xA9, 0xAC), 248),
    // N Q R W: #FFD700, ΔE 3.22, as Rich chose.
    (RgbColor(0xFC, 0xCC, 0x0A), 220),
    // S and unknown routes: #808080, ΔE 1.23, as Rich chose.
    (GREY, 244),
];

/// The 256-palette color for a badge whose background is `background`, or for text in
/// that color ([`line_style`]), if it's one of the badges' official colors (BRD-9).
pub(super) fn badge_ansi256(background: RgbColor) -> Option<Ansi256Color> {
    ANSI256_BACKGROUNDS
        .iter()
        .find(|&&(color, _)| color == background)
        .map(|&(_, index)| Ansi256Color(index))
}

/// A route's badge colors as (background, text), if it has official ones.
fn route_colors(route: &str) -> Option<(RgbColor, RgbColor)> {
    ROUTE_COLORS
        .iter()
        .find(|(name, _, _)| *name == route)
        .map(|&(_, background, text)| (background, text))
}

/// The colors a line is drawn in ([`line_style`]) where its official color is too close
/// to a terminal's background to see: as (official color, color as text).
///
/// A badge is a block of its color with a letter on it, but a line's track is only thin
/// strokes and dots. The A C E and SIR's dark blue has a contrast of 1.7:1 on a dark grey
/// terminal (`#1E1E1E`), and the N Q R W's yellow 1.5:1 on a white one. These are the
/// same hues, lighter and darker: 2.9:1 and 2.1:1. Both are also colors of the
/// 256-color palette, or next to one (26 and 178), so they look the same there. The
/// other colors have at least 2.3:1 on both.
const LINE_COLORS: [(RgbColor, RgbColor); 2] = [
    (RgbColor(0x00, 0x39, 0xA6), RgbColor(0x00, 0x62, 0xCF)),
    (RgbColor(0xFC, 0xCC, 0x0A), RgbColor(0xD7, 0xAF, 0x00)),
];

/// The style of the track and stops of `route`'s line, as [`TripView`](super::TripView)
/// draws them: its badge's color as text, but for the [two](LINE_COLORS) that wouldn't
/// show on every terminal; grey for a route without a color, as its badge is.
pub(super) fn line_style(route: &str) -> Style {
    let (official, _) = route_colors(route).unwrap_or((GREY, WHITE));
    let color = LINE_COLORS
        .iter()
        .find(|&&(color, _)| color == official)
        .map_or(official, |&(_, text)| text);
    Style::new().fg_color(Some(Color::Rgb(color)))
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

/// Alert text with its route tokens drawn as badges (ALR-LINE).
///
/// The MTA writes routes in alert text as `[4]`, and the 6 express as `[6X]`. Each
/// token naming a [known route](is_known_route) becomes its [`badge`], with feed IDs
/// mapped as on the board ([`route_name`]); any other token, such as `[foo]`, stays as
/// written. Adjacent badges are separated by one space, so `[4][5][6]` reads
/// ` 4   5   6 `.
///
/// The rest of the text is in `style`. Its effects (dim, say) apply to the badges too,
/// on top of their own, so a dimmed alert has dimmed badges; the badges keep their
/// colors.
///
/// ```
/// use subway::render::{route_text, Style};
///
/// let text = route_text("Downtown [4][5][6X] skip [foo]", Style::new());
/// assert_eq!(text.plain(), "Downtown  4   5   6◆  skip [foo]");
/// ```
#[must_use]
pub fn route_text(text: &str, style: Style) -> Text {
    let mut out = Text::new();
    let mut last_was_badge = false;
    let mut rest = text;
    while let Some((before, token, after)) = next_token(rest) {
        if !before.is_empty() {
            out.push(before, style);
            last_was_badge = false;
        }
        let (route, express) = route_name(token);
        if is_known_route(route) {
            if last_was_badge {
                out.push(" ", style);
            }
            let badge = badge(route, express);
            let effects = badge.style().get_effects() | style.get_effects();
            out.push_span(Span::atomic(badge.text(), badge.style().effects(effects)));
            last_was_badge = true;
        } else {
            out.push(format!("[{token}]"), style);
            last_was_badge = false;
        }
        rest = after;
    }
    out.push(rest, style);
    out
}

/// Splits `text` around its first `[token]`: the text before it, the token without
/// brackets, and the text after it. A token is everything up to the next `]`, and
/// can't be empty: `[]` isn't one.
fn next_token(text: &str) -> Option<(&str, &str, &str)> {
    let mut from = 0;
    loop {
        let open = from + text[from..].find('[')?;
        let len = text[open + 1..].find(']')?;
        if len > 0 {
            let close = open + 1 + len;
            return Some((&text[..open], &text[open + 1..close], &text[close + 1..]));
        }
        from = open + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::super::ColorMode;
    use super::super::color::nearest_ansi256;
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

    /// BRD-9: badges are bold, padded, and in the official colors: each line's MTA
    /// color, with the text color the MTA uses on it.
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

    /// A badge's (background, text) colors as written in 256-color mode.
    fn ansi256(span: &Span) -> (Option<Color>, Option<Color>) {
        let style = ColorMode::Ansi256.adapt(span.style());
        (style.get_bg_color(), style.get_fg_color())
    }

    /// BRD-9: in 256-color mode, badges whose official colors differ get different
    /// palette colors, and badges that share an official color share a palette color.
    /// The nearest-color mapping used for text (OUT-2a) gives the 1 2 3's red and the
    /// B D F M's orange the same color, 202.
    #[test]
    fn badge_colors_in_256_colors_are_distinct() {
        let red = RgbColor(0xEE, 0x35, 0x2E);
        let orange = RgbColor(0xFF, 0x63, 0x19);
        assert_eq!(nearest_ansi256(red), nearest_ansi256(orange));

        // Routes grouped by official color, unknown routes with the S.
        let groups = [
            "1 2 3",
            "4 5 6",
            "7",
            "A C E SIR",
            "B D F M",
            "G",
            "J Z",
            "L",
            "N Q R W",
            "S T",
        ];
        let colors: Vec<_> = groups
            .iter()
            .map(|group| {
                let mut routes = group.split(' ');
                let first = ansi256(&badge(routes.next().unwrap(), false));
                for route in routes {
                    assert_eq!(ansi256(&badge(route, false)), first, "{route}");
                    assert_eq!(ansi256(&badge(route, true)), first, "{route}◆");
                }
                first
            })
            .collect();
        for (i, a) in colors.iter().enumerate() {
            assert!(matches!(a.0, Some(Color::Ansi256(_))), "{}", groups[i]);
            for (j, b) in colors.iter().enumerate().skip(i + 1) {
                assert_ne!(a.0, b.0, "{} and {}", groups[i], groups[j]);
            }
        }
    }

    /// BRD-9: the badges' 256-palette colors are the committed table, and the text
    /// keeps its official white (231) or black (16). Rendering writes the same codes.
    #[test]
    fn badge_colors_in_256_colors_match_table() {
        for (routes, bg, fg) in [
            ("1 2 3", 196, 231),
            ("4 5 6", 28, 231),
            ("7", 163, 231),
            ("A C E SIR", 20, 231),
            ("B D F M", 202, 231),
            ("G", 70, 231),
            ("J Z", 130, 231),
            ("L", 248, 16),
            ("N Q R W", 220, 16),
            ("S T", 244, 231),
        ] {
            for route in routes.split(' ') {
                let span = badge(route, false);
                let expected = (Some(Ansi256Color(bg).into()), Some(Ansi256Color(fg).into()));
                assert_eq!(ansi256(&span), expected, "{route}");
                let codes = format!("\u{1b}[38;5;{fg}m\u{1b}[48;5;{bg}m");
                assert!(Text::from(span).render(ColorMode::Ansi256).contains(&codes));
            }
        }
        // The table has every badge background, and nothing else.
        let backgrounds: Vec<_> = ROUTE_COLORS
            .iter()
            .map(|&(_, background, _)| background)
            .chain([GREY])
            .collect();
        for background in &backgrounds {
            assert!(badge_ansi256(*background).is_some(), "{background:?}");
        }
        for (color, _) in ANSI256_BACKGROUNDS {
            assert!(backgrounds.contains(&color), "{color:?}");
        }
    }

    /// The contrast between two colors, as WCAG 2 defines it: from 1:1 to 21:1.
    fn contrast(a: RgbColor, b: RgbColor) -> f64 {
        let luminance = |RgbColor(r, g, b): RgbColor| {
            let [r, g, b] = [r, g, b].map(|component| {
                let c = f64::from(component) / 255.0;
                if c <= 0.03928 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
        a.max(b) / a.min(b)
    }

    /// The color of the 6×6×6 cube or the grey ramp at `index`, 16 or more.
    fn palette(index: u8) -> RgbColor {
        if index >= 232 {
            let grey = 8 + 10 * (index - 232);
            return RgbColor(grey, grey, grey);
        }
        let level = |n: u8| if n == 0 { 0 } else { 55 + 40 * n };
        let index = index - 16;
        RgbColor(level(index / 36), level(index / 6 % 6), level(index % 6))
    }

    /// A line's track is in its badge's color, but for the blue and the yellow, and
    /// shows on a dark terminal and a white one, in 24-bit color and in 256 colors.
    /// Lines whose badges differ differ here too, and a route without a color is grey.
    #[test]
    fn line_colors_show_on_dark_and_light_terminals() {
        let mut seen = Vec::new();
        for (route, _, _) in ROUTE_COLORS.into_iter().chain([("T", GREY, WHITE)]) {
            let style = line_style(route);
            let Some(Color::Rgb(color)) = style.get_fg_color() else {
                panic!("{route}: {style:?}");
            };
            let (background, _) = route_colors(route).unwrap_or((GREY, WHITE));
            let adjusted = ["A", "C", "E", "SIR", "N", "Q", "R", "W"].contains(&route);
            assert_eq!(color == background, !adjusted, "{route}");
            let Some(Color::Ansi256(index)) = ColorMode::Ansi256.adapt(style).get_fg_color() else {
                panic!("{route}");
            };
            if !adjusted {
                assert_eq!(Some(index), badge_ansi256(background), "{route}");
            }
            for shown in [color, palette(index.index())] {
                for terminal in [RgbColor(0x1E, 0x1E, 0x1E), RgbColor(0, 0, 0), WHITE] {
                    let contrast = contrast(shown, terminal);
                    assert!(contrast >= 2.0, "{route} on {terminal:?}: {contrast}");
                }
            }
            seen.push((background, color, index));
        }
        for (i, a) in seen.iter().enumerate() {
            for b in &seen[i + 1..] {
                assert_eq!(a.0 == b.0, a.1 == b.1, "{a:?} {b:?}");
                assert_eq!(a.0 == b.0, a.2 == b.2, "{a:?} {b:?}");
            }
        }
        assert_eq!(seen.last().unwrap().1, GREY);
    }

    /// BRD-9, OUT-2a: in 24-bit mode, badges keep their official colors.
    #[test]
    fn badge_colors_in_24_bit_color_are_official() {
        let span = badge("1", false);
        assert_eq!(ColorMode::TrueColor.adapt(span.style()), span.style());
        assert!(
            Text::from(span)
                .render(ColorMode::TrueColor)
                .contains("\u{1b}[48;2;238;53;46m")
        );
    }

    /// The texts of `text`'s atomic spans: its badges.
    fn badges(text: &Text) -> Vec<&str> {
        text.spans()
            .iter()
            .filter(|span| span.is_atomic())
            .map(Span::text)
            .collect()
    }

    /// ALR-LINE, BRD-9: route tokens become padded badges, `[6X]` an express badge,
    /// adjacent badges are one space apart, and unknown tokens stay as written.
    #[test]
    fn route_text_draws_padded_badges() {
        let text = route_text(
            "Downtown [4][5][6] skip 86 St; [6X] runs express; [foo] stays",
            Style::new(),
        );
        assert_eq!(
            text.plain(),
            "Downtown  4   5   6  skip 86 St;  6◆  runs express; [foo] stays"
        );
        // The padding is inside the colored badge.
        assert_eq!(badges(&text), [" 4 ", " 5 ", " 6 ", " 6◆ "]);
    }

    /// ALR-LINE: feed route IDs are mapped as on the board.
    #[test]
    fn route_text_maps_feed_ids() {
        let text = route_text("[GS] and [SI] and [FX]", Style::new());
        assert_eq!(badges(&text), [" S ", " SIR ", " F◆ "]);
    }

    /// ALR-LINE: the text's style covers the plain parts, and its effects reach the
    /// badges without changing their colors.
    #[test]
    fn route_text_style() {
        let dim = Style::new().dimmed();
        let text = route_text("No [7] at [x]", dim);
        let spans = text.spans();
        assert_eq!(spans[0], Span::new("No ", dim));
        assert_eq!(spans[2], Span::new(" at [x]", dim));
        let badge_style = spans[1].style();
        assert!(badge_style.get_effects().contains(anstyle::Effects::BOLD));
        assert!(badge_style.get_effects().contains(anstyle::Effects::DIMMED));
        assert_eq!(
            badge_style.get_bg_color(),
            badge("7", false).style().get_bg_color()
        );
        assert_eq!(
            route_text("No [7]", Style::new()).spans()[1],
            badge("7", false)
        );
    }

    /// ALR-LINE: brackets that aren't tokens are left alone.
    #[test]
    fn route_text_odd_brackets() {
        for (input, expected) in [
            ("", ""),
            ("no tokens", "no tokens"),
            ("[]", "[]"),
            ("[] [4]", "[]  4 "),
            ("[4", "[4"),
            ("4]", "4]"),
            ("[[4]", "[[4]"),
            ("[4]]", " 4 ]"),
            ("[4] [5]", " 4   5 "),
            ("[4],[5]", " 4 , 5 "),
            ("[ 4 ]", "[ 4 ]"),
            ("[foo][4]", "[foo] 4 "),
        ] {
            assert_eq!(
                route_text(input, Style::new()).plain(),
                expected,
                "{input:?}"
            );
        }
    }
}
