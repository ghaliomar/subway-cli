//! Styled text: runs of text in a style, measured in terminal columns.
//!
//! A [`Text`] is a sequence of [`Span`]s, each with an [`anstyle::Style`] (bold, dim,
//! italic, underline, colors). Everything is measured by **display width**, the number
//! of terminal columns the text takes up, not by bytes or characters: the board's
//! glyphs `↑ ↓ ⚠ • … ◆ · →` are several bytes each but one column wide, and a CJK
//! character is one character but two columns.
//!
//! A span can be **atomic**: wrapping and truncation keep it whole or drop it whole,
//! and trimming never eats into it. Route badges (` 6 `) are atomic, so their padding
//! survives at the end of a line and a badge is never split across two lines.
//!
//! A span's text never holds control characters other than `\n`, nor bidi controls or
//! invisible characters ([`alerts::is_invisible`](crate::alerts::is_invisible)) other
//! than the zero-width non-joiner and joiner: they're dropped when the span is made,
//! and tabs become spaces. The feeds' text is cleaned when it's parsed
//! ([`alerts::strip_controls`](crate::alerts::strip_controls)), joiners included, so
//! this is a second line of defense, for text that reaches the screen some other way,
//! such as a favorite's name. That text was typed by someone, so the joiners stay: they
//! shape Persian and Indic words and join emoji such as a family, and dropping them
//! would change what shows. Styles are written as escape codes only when a text is
//! [rendered](Text::render), never stored in the text, so nothing legitimate is lost.

use std::fmt::Write as _;

use anstyle::Style;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::ColorMode;
use crate::alerts::{is_bidi_control, is_invisible};

/// Whether `c` could control the terminal rather than show as text: a control
/// character other than `\n`, which [`wrap`](super::wrap()) reads as a line break, a
/// bidi embedding, override or isolate control, or an invisible character such as a
/// zero-width space, which shows nothing. The zero-width non-joiner and joiner
/// (U+200C, U+200D) are the exception: they change how the characters around them
/// show, in names someone typed, and the feeds' text has had them removed already.
pub(crate) fn is_unsafe(c: char) -> bool {
    (c.is_control() && c != '\n')
        || is_bidi_control(c)
        || (is_invisible(c) && !matches!(c, '\u{200c}' | '\u{200d}'))
}

/// `text` without the characters [`is_unsafe`] finds, except tabs, which become
/// spaces. Text that has none, which is nearly all of it, is returned as it is.
fn sanitize(text: String) -> String {
    if !text.contains(is_unsafe) {
        return text;
    }
    text.chars()
        .filter_map(|c| match c {
            '\t' => Some(' '),
            c if is_unsafe(c) => None,
            c => Some(c),
        })
        .collect()
}

/// `text`, already styled with escape codes, as `clap` renders a usage error, with
/// nothing that could control the terminal but its styles (OUT-7): Select Graphic
/// Rendition codes, `ESC [ … m`, stay, and so do line breaks; tabs become spaces, as
/// in a [`Span`]; every other character [`is_unsafe`] finds goes, escape sequences'
/// ESC included. `clap` repeats a bad value as it was typed, and arguments can come
/// from a script, so `-l $'\e]0;title\a'` mustn't retitle the terminal.
///
/// A typed value's own SGR codes stay too: they can only restyle text, and `clap`
/// resets the style right after the value.
pub(crate) fn terminal_safe(text: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c == '\u{1b}'
            && let Some(parameters) = rest[1..].strip_prefix('[')
            && let Some(end) = parameters.find(|c: char| !(c.is_ascii_digit() || c == ';'))
            && parameters[end..].starts_with('m')
        {
            // ESC, [, the parameters and m.
            let length = 2 + end + 1;
            safe.push_str(&rest[..length]);
            rest = &rest[length..];
            continue;
        }
        match c {
            '\t' => safe.push(' '),
            c if is_unsafe(c) => {}
            c => safe.push(c),
        }
        rest = &rest[c.len_utf8()..];
    }
    safe
}

/// How many terminal columns `text` takes up.
///
/// Characters that Unicode calls "ambiguous" (`↑ ↓ • … ◆ ·`, among others) count as one
/// column, as they are in Western terminals; wide characters such as CJK count as two.
///
/// ```
/// use subway::render::display_width;
///
/// assert_eq!(display_width("↑ Manhattan"), 11);
/// assert_eq!("↑ Manhattan".len(), 13);
/// ```
#[must_use]
pub fn display_width(text: &str) -> usize {
    text.width()
}

/// The longest start of `text`, ending at a character boundary, that fits in `width`
/// columns.
///
/// It takes time in proportion to the length of the prefix: the characters' widths are
/// added up as they come, rather than each longer prefix being measured again, which
/// took quadratic time on a long run of zero-width characters.
pub(crate) fn prefix_within(text: &str, width: usize) -> &str {
    let mut used = 0;
    let mut end = text.len();
    for (index, c) in text.char_indices() {
        used += c.width().unwrap_or(0);
        if used > width {
            end = index;
            break;
        }
    }
    let prefix = &text[..end];
    if display_width(prefix) <= width {
        return prefix;
    }
    // A few sequences, such as an emoji followed by U+FE0F, are wider than their
    // characters added up. In that rare case, look for the longest start that fits by
    // bisection, which keeps the time within a logarithmic factor.
    let ends: Vec<usize> = prefix
        .char_indices()
        .map(|(index, _)| index)
        .chain([prefix.len()])
        .collect();
    // The first `fits` characters fit, and the first `too_wide` don't.
    let (mut fits, mut too_wide) = (0, ends.len() - 1);
    while too_wide - fits > 1 {
        let middle = fits.midpoint(too_wide);
        if display_width(&prefix[..ends[middle]]) <= width {
            fits = middle;
        } else {
            too_wide = middle;
        }
    }
    &prefix[..ends[fits]]
}

/// A run of text in one style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    /// The text. It's one line: it shouldn't contain line breaks. It has no other
    /// control characters, nor bidi controls or invisible characters ([`sanitize`]).
    text: String,
    /// How the text looks on a terminal that shows color.
    style: Style,
    /// Whether wrapping and truncation must keep the span whole.
    atomic: bool,
}

impl Span {
    /// A span of `text` in `style`, which wrapping can break at its whitespace and
    /// truncation can cut anywhere.
    ///
    /// Control characters other than `\n`, bidi controls and invisible characters but
    /// the zero-width non-joiner and joiner are dropped, and tabs become spaces, so the
    /// text can't control the terminal:
    ///
    /// ```
    /// use subway::render::{Span, Style};
    ///
    /// let span = Span::new("Delays\u{1b}]0;title\u{7}\tahead\u{202e}\u{200b}", Style::new());
    /// assert_eq!(span.text(), "Delays]0;title ahead");
    /// let family = "👨\u{200d}👩\u{200d}👧 می\u{200c}خوام";
    /// assert_eq!(Span::new(family, Style::new()).text(), family);
    /// ```
    #[must_use]
    pub fn new(text: impl Into<String>, style: Style) -> Self {
        Span {
            text: sanitize(text.into()),
            style,
            atomic: false,
        }
    }

    /// A span that is kept whole: wrapping never breaks it, even at a space,
    /// truncation drops it rather than cutting it, and trimming leaves its trailing
    /// spaces alone. Route badges are atomic. Control characters are dropped as by
    /// [`Span::new`].
    #[must_use]
    pub fn atomic(text: impl Into<String>, style: Style) -> Self {
        Span {
            text: sanitize(text.into()),
            style,
            atomic: true,
        }
    }

    /// The span's text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The span's style.
    #[must_use]
    pub fn style(&self) -> Style {
        self.style
    }

    /// Whether the span is [atomic](Span::atomic).
    #[must_use]
    pub fn is_atomic(&self) -> bool {
        self.atomic
    }

    /// How many terminal columns the span takes up ([`display_width`]).
    #[must_use]
    pub fn width(&self) -> usize {
        display_width(&self.text)
    }
}

/// A line of styled text: a sequence of [`Span`]s.
///
/// Build one by pushing spans, [pad](Text::pad_to), [truncate](Text::truncate) or
/// [wrap](super::wrap()) it, and finally [render](Text::render) it with or without
/// color. Adjacent non-atomic spans in the same style are merged as they are pushed.
///
/// ```
/// use subway::render::{ColorMode, Style, Text};
///
/// let mut line = Text::from("  ");
/// line.push("Woodlawn", Style::new().bold());
/// line.pad_to(14);
/// line.push("now", Style::new().dimmed());
/// assert_eq!(line.plain(), "  Woodlawn    now");
/// assert_eq!(line.width(), 17);
/// assert_eq!(
///     line.render(ColorMode::TrueColor),
///     "  \u{1b}[1mWoodlawn\u{1b}[0m    \u{1b}[2mnow\u{1b}[0m"
/// );
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Text {
    /// The spans, in order. None is empty.
    spans: Vec<Span>,
}

impl Text {
    /// An empty text.
    #[must_use]
    pub fn new() -> Self {
        Text::default()
    }

    /// A text of one span: `text` in `style`.
    #[must_use]
    pub fn styled(text: impl Into<String>, style: Style) -> Self {
        let mut out = Text::new();
        out.push(text, style);
        out
    }

    /// The spans, in order.
    #[must_use]
    pub fn spans(&self) -> &[Span] {
        &self.spans
    }

    /// Whether there's no text at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }

    /// How many terminal columns the text takes up ([`display_width`]).
    #[must_use]
    pub fn width(&self) -> usize {
        self.spans.iter().map(Span::width).sum()
    }

    /// Appends `text` in `style`.
    pub fn push(&mut self, text: impl Into<String>, style: Style) -> &mut Self {
        self.push_span(Span::new(text, style))
    }

    /// Appends a span. An empty span is dropped, and a non-atomic span joins the last
    /// one if that has the same style and isn't atomic either.
    pub fn push_span(&mut self, span: Span) -> &mut Self {
        if span.text.is_empty() {
            return self;
        }
        match self.spans.last_mut() {
            Some(last) if !last.atomic && !span.atomic && last.style == span.style => {
                last.text.push_str(&span.text);
            }
            _ => self.spans.push(span),
        }
        self
    }

    /// Appends all of `other`'s spans.
    pub fn append(&mut self, other: Text) -> &mut Self {
        for span in other.spans {
            self.push_span(span);
        }
        self
    }

    /// Pads the end with unstyled spaces up to `width` columns. Text that is already
    /// that wide or wider is left alone.
    ///
    /// ```
    /// use subway::render::Text;
    ///
    /// let mut cell = Text::from("↑ 8 Av");
    /// cell.pad_to(8);
    /// assert_eq!(cell.plain(), "↑ 8 Av  ");
    /// ```
    pub fn pad_to(&mut self, width: usize) -> &mut Self {
        let missing = width.saturating_sub(self.width());
        if missing > 0 {
            self.push(" ".repeat(missing), Style::new());
        }
        self
    }

    /// Cuts the text to fit in `width` columns, ending it with `…` if anything was
    /// cut. The `…` takes the style of the text it replaces (or none, if that was an
    /// atomic span, which is dropped whole). Text that fits is left alone.
    ///
    /// ```
    /// use subway::render::Text;
    ///
    /// let mut headsign = Text::from("Pelham Bay Park");
    /// headsign.truncate(10);
    /// assert_eq!(headsign.plain(), "Pelham Ba…");
    /// ```
    pub fn truncate(&mut self, width: usize) -> &mut Self {
        if self.width() <= width {
            return self;
        }
        if width == 0 {
            self.spans.clear();
            return self;
        }
        let style = self.crop(width - 1).unwrap_or_default();
        self.push("…", style)
    }

    /// [Truncates](Text::truncate) or [pads](Text::pad_to) the text to exactly
    /// `width` columns: a fixed-width cell.
    ///
    /// Only an atomic span wider than the space left can make the text narrower than
    /// `width` before padding, and padding fixes that, so the result is always `width`
    /// wide.
    ///
    /// ```
    /// use subway::render::Text;
    ///
    /// assert_eq!(Text::from("Brooklyn Bridge-City Hall").fit(16).plain(), "Brooklyn Bridge…");
    /// assert_eq!(Text::from("8 Av").fit(6).plain(), "8 Av  ");
    /// ```
    pub fn fit(&mut self, width: usize) -> &mut Self {
        self.truncate(width).pad_to(width)
    }

    /// Removes whitespace at the end, except inside an atomic span: a badge at the end
    /// of a line keeps its padding.
    ///
    /// ```
    /// use subway::render::{Span, Style, Text};
    ///
    /// let mut line = Text::from("now   4   ");
    /// line.trim_end();
    /// assert_eq!(line.plain(), "now   4");
    ///
    /// let mut line = Text::from("Take the ");
    /// line.push_span(Span::atomic(" L ", Style::new().bold())).push("  ", Style::new());
    /// line.trim_end();
    /// assert_eq!(line.plain(), "Take the  L ");
    /// ```
    pub fn trim_end(&mut self) -> &mut Self {
        while let Some(last) = self.spans.last_mut() {
            if last.atomic {
                break;
            }
            let kept = last.text.trim_end().len();
            if kept > 0 {
                last.text.truncate(kept);
                break;
            }
            self.spans.pop();
        }
        self
    }

    /// Keeps as much of the start of the text as fits in `width` columns, keeping
    /// atomic spans whole or dropping them whole. If anything was removed, returns the
    /// style for an ellipsis in its place: that of the first span cut or dropped, or no
    /// style for an atomic span, whose look (a badge's colors) suits nothing else.
    pub(crate) fn crop(&mut self, width: usize) -> Option<Style> {
        let mut used = 0;
        for index in 0..self.spans.len() {
            let span = &mut self.spans[index];
            let span_width = span.width();
            if used + span_width <= width {
                used += span_width;
                continue;
            }
            let style = if span.atomic {
                Style::new()
            } else {
                span.style
            };
            let keep_part = !span.atomic && {
                let kept = prefix_within(&span.text, width - used).len();
                span.text.truncate(kept);
                kept > 0
            };
            self.spans.truncate(index + usize::from(keep_part));
            return Some(style);
        }
        None
    }

    /// The text without styling.
    #[must_use]
    pub fn plain(&self) -> String {
        self.spans.iter().map(Span::text).collect()
    }

    /// The text as it should be written to a stream in color mode `mode`: with ANSI
    /// escape codes for the styles, or [plain](Text::plain) if `mode` is
    /// [`Off`](ColorMode::Off). In [`Ansi256`](ColorMode::Ansi256), 24-bit colors are
    /// written as the nearest colors of the 256-color palette (OUT-2a), and badges in
    /// palette colors of their own (BRD-9). Which mode a stream gets is up to
    /// [`term`](crate::term).
    ///
    /// Each styled span sets its whole style and resets afterwards, so a line can be
    /// written anywhere without leaking its style into what follows.
    ///
    /// ```
    /// use subway::render::{ColorMode, Style, Text};
    ///
    /// let text = Text::styled("⚠", Style::new().bold());
    /// assert_eq!(text.render(ColorMode::TrueColor), "\u{1b}[1m⚠\u{1b}[0m");
    /// assert_eq!(text.render(ColorMode::Off), "⚠");
    /// ```
    #[must_use]
    pub fn render(&self, mode: ColorMode) -> String {
        if mode == ColorMode::Off {
            return self.plain();
        }
        let mut out = String::new();
        for span in &self.spans {
            if span.style.is_plain() {
                out.push_str(&span.text);
            } else {
                let style = mode.adapt(span.style);
                // Writing to a String can't fail.
                let _ = write!(
                    out,
                    "{}{}{}",
                    style.render(),
                    span.text,
                    style.render_reset()
                );
            }
        }
        out
    }
}

impl From<&str> for Text {
    /// Unstyled text.
    fn from(text: &str) -> Self {
        Text::styled(text, Style::new())
    }
}

impl From<String> for Text {
    /// Unstyled text.
    fn from(text: String) -> Self {
        Text::styled(text, Style::new())
    }
}

impl From<Span> for Text {
    /// A text of one span.
    fn from(span: Span) -> Self {
        let mut text = Text::new();
        text.push_span(span);
        text
    }
}

impl Extend<Span> for Text {
    fn extend<I: IntoIterator<Item = Span>>(&mut self, spans: I) {
        for span in spans {
            self.push_span(span);
        }
    }
}

impl FromIterator<Span> for Text {
    fn from_iter<I: IntoIterator<Item = Span>>(spans: I) -> Self {
        let mut text = Text::new();
        text.extend(spans);
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OUT-7: a usage error keeps `clap`'s styles and line breaks, turns tabs into
    /// spaces, and loses every other control character, escape sequence, bidi control
    /// and invisible character a typed value brought, but the zero-width non-joiner and
    /// joiner, which change how what was typed shows.
    #[test]
    fn usage_errors_are_terminal_safe() {
        let styled =
            "\u{1b}[1m\u{1b}[31merror:\u{1b}[0m bad '\u{1b}[1;33mx\u{1b}[0m'\n\nmore\u{1b}[m";
        assert_eq!(terminal_safe(styled), styled);
        let hostile = "a\u{1b}]0;title\u{7}b\u{1b}[2Jc\u{9b}2Jd\u{202e}e\u{1}\u{7f}\rf\tg\u{1b}\
                       \u{200b}h\u{200f}\u{feff}\u{2062}\u{180e}i\u{200c}j\u{200d}k";
        assert_eq!(
            terminal_safe(hostile),
            "a]0;titleb[2Jc2Jdef ghi\u{200c}j\u{200d}k"
        );
    }

    /// OUT-4: every glyph the board uses is one column wide, so padding with them lines
    /// up (BRD-4).
    #[test]
    fn glyphs_are_one_column() {
        for glyph in ["↑", "↓", "⚠", "•", "…", "◆", "·", "→"] {
            assert_eq!(display_width(glyph), 1, "{glyph}");
            assert!(glyph.len() > 1, "{glyph} is more than one byte");
        }
        assert_eq!(display_width("↓ Downtown · Brooklyn ⚠"), 23);
        assert_eq!(display_width(" 6◆ "), 4);
    }

    /// Wide characters take two columns and combining marks none.
    #[test]
    fn wide_and_combining_characters() {
        assert_eq!(display_width("東京"), 4);
        assert_eq!(display_width("e\u{301}"), 1);
        assert_eq!(prefix_within("東京", 3), "東");
        assert_eq!(prefix_within("東京", 1), "");
        assert_eq!(prefix_within("e\u{301}x", 1), "e\u{301}");
    }

    /// A sequence wider than its characters added up, such as an emoji with U+FE0F,
    /// is never let past the width.
    #[test]
    fn prefixes_of_emoji_sequences_fit() {
        let text = "a❤\u{fe0f}b❤\u{fe0f}";
        assert_eq!(display_width("❤\u{fe0f}"), 2);
        assert_eq!(prefix_within(text, 2), "a❤");
        assert_eq!(prefix_within(text, 3), "a❤\u{fe0f}");
        assert_eq!(prefix_within(text, 4), "a❤\u{fe0f}b");
        assert_eq!(prefix_within(text, 5), "a❤\u{fe0f}b❤");
        assert_eq!(prefix_within(text, 6), text);
        for width in 0..8 {
            assert!(display_width(prefix_within(text, width)) <= width);
            let mut cell = Text::from(text);
            cell.fit(width);
            assert_eq!(cell.width(), width);
        }
    }

    /// BRD-4: finding the part of a long run of zero-width characters that fits takes
    /// linear time. Measuring each longer prefix again, as an earlier version did,
    /// took minutes for these 200,000 characters.
    #[test]
    fn zero_width_runs_take_linear_time() {
        let text = "\u{200b}".repeat(200_000) + "abcdef";
        let start = std::time::Instant::now();
        assert_eq!(prefix_within(&text, 3), &text[..text.len() - 3]);
        let mut cut = Text::from(text.as_str());
        cut.truncate(4);
        assert_eq!(cut.width(), 4);
        let lines = super::super::wrap(&Text::from(text.as_str()), 2, None);
        assert_eq!(lines.len(), 3);
        let elapsed = start.elapsed();
        assert!(elapsed.as_secs() < 5, "took {elapsed:?}");
    }

    /// BRD-4: padding counts columns, not bytes or characters.
    #[test]
    fn pads_by_display_width() {
        let mut cell = Text::styled("↑ Manhattan", Style::new().bold());
        cell.pad_to(14);
        assert_eq!(cell.plain(), "↑ Manhattan   ");
        assert_eq!(cell.width(), 14);
        // The padding is unstyled, so it doesn't extend an underline or background.
        assert_eq!(cell.spans()[1], Span::new("   ", Style::new()));

        let mut wide = Text::from("東京");
        wide.pad_to(6);
        assert_eq!(wide.plain(), "東京  ");

        let mut too_wide = Text::from("Manhattan");
        too_wide.pad_to(4);
        assert_eq!(too_wide.plain(), "Manhattan");
    }

    /// BRD-4: truncation keeps the result within the width, with `…` as the last column.
    #[test]
    fn truncates_with_an_ellipsis() {
        let cut = |text: &str, width| Text::from(text).truncate(width).plain();
        assert_eq!(cut("Canarsie-Rockaway Pkwy", 8), "Canarsi…");
        assert_eq!(cut("8 Av", 4), "8 Av");
        assert_eq!(cut("8 Av", 10), "8 Av");
        assert_eq!(cut("8 Av", 3), "8 …");
        assert_eq!(cut("8 Av", 1), "…");
        assert_eq!(cut("8 Av", 0), "");
        assert_eq!(cut("↑ ↓ ⚠ • … ◆", 6), "↑ ↓ ⚠…");
        // A wide character that would straddle the edge is dropped.
        assert_eq!(cut("ab東京", 4), "ab…");
        assert_eq!(display_width(&cut("ab東京", 4)), 3);
        assert_eq!(cut("ab東京", 5), "ab東…");
    }

    /// The `…` takes the style of what it replaces, and later spans are dropped.
    #[test]
    fn truncation_keeps_styles() {
        let bold = Style::new().bold();
        let dim = Style::new().dimmed();
        let mut text = Text::styled("Woodlawn", bold);
        text.push(" express", dim);
        text.push(" later", Style::new());
        text.truncate(12);
        assert_eq!(
            text.spans(),
            [Span::new("Woodlawn", bold), Span::new(" ex…", dim)]
        );

        // Cutting exactly at a span boundary leaves no empty span behind.
        let mut text = Text::styled("Woodlawn", bold);
        text.push(" express", dim);
        text.truncate(9);
        assert_eq!(
            text.spans(),
            [Span::new("Woodlawn", bold), Span::new("…", dim)]
        );
    }

    /// An atomic span is dropped whole rather than cut, and the `…` is unstyled.
    #[test]
    fn truncation_never_cuts_an_atomic_span() {
        let badge_style = Style::new().bold().invert();
        let mut text = Text::from("Take ");
        text.push_span(Span::atomic(" SIR ", badge_style));
        text.push(" now", Style::new());
        let mut cut = text.clone();
        cut.truncate(9);
        assert_eq!(cut.plain(), "Take …");
        assert_eq!(cut.spans().last(), Some(&Span::new("Take …", Style::new())));
        let mut cut = text.clone();
        cut.truncate(11);
        assert_eq!(cut.plain(), "Take  SIR …");
    }

    /// BRD-4: `fit` gives exactly the width asked for.
    #[test]
    fn fit_is_exact() {
        for width in 0..30 {
            for text in [
                "",
                "8 Av",
                "Canarsie-Rockaway Pkwy",
                "↑ ↓ ⚠ • … ◆ · →",
                "東京 Tokyo",
            ] {
                let mut cell = Text::from(text);
                cell.fit(width);
                assert_eq!(cell.width(), width, "{text:?} at {width}");
            }
        }
    }

    /// BRD-4: trailing whitespace is trimmed, across spans, but not out of an atomic span.
    #[test]
    fn trims_trailing_whitespace() {
        let dim = Style::new().dimmed();
        let mut text = Text::from("now ");
        text.push("  ", dim);
        text.trim_end();
        assert_eq!(text.spans(), [Span::new("now", Style::new())]);

        let mut text = Text::new();
        text.push_span(Span::atomic(" 4 ", dim))
            .push(" ", Style::new());
        text.trim_end();
        assert_eq!(text.plain(), " 4 ");

        let mut blank = Text::from("   ");
        blank.trim_end();
        assert!(blank.is_empty());
    }

    /// Adjacent spans merge only when they look the same and neither is atomic.
    #[test]
    fn push_merges_like_spans() {
        let dim = Style::new().dimmed();
        let mut text = Text::new();
        text.push("a", dim).push("b", dim).push("", Style::new());
        text.push_span(Span::atomic(" 4 ", dim)).push("c", dim);
        text.push_span(Span::atomic(" 5 ", dim));
        text.push_span(Span::atomic(" 6 ", dim));
        let texts: Vec<&str> = text.spans().iter().map(Span::text).collect();
        assert_eq!(texts, ["ab", " 4 ", "c", " 5 ", " 6 "]);

        let mut joined = Text::from("x");
        joined.append(text);
        assert_eq!(joined.plain(), "xab 4 c 5  6 ");
        assert_eq!(joined.spans().len(), 6);
    }

    /// ALR-2, BRD-9: however a span is made, its text has no control characters but
    /// `\n`, no bidi controls and no invisible characters but the zero-width
    /// non-joiner and joiner, so the only escape codes in rendered text are those of
    /// its styles.
    #[test]
    fn spans_drop_control_characters() {
        let hostile = "a\u{1b}[2J\u{7}\u{8}\u{7f}\u{9b}31m\u{85}\u{202a}\u{2069}\r\0\tb\nc\
                       \u{200b}\u{200e}\u{200f}\u{61c}\u{2060}\u{feff}\u{2061}\u{2064}\u{180e}";
        let clean = "a[2J31m b\nc";
        let bold = Style::new().bold();
        assert_eq!(Span::new(hostile, bold).text(), clean);
        assert_eq!(Span::atomic(hostile, bold).text(), clean);
        assert_eq!(Text::from(hostile).plain(), clean);
        assert_eq!(Text::from(hostile.to_owned()).plain(), clean);
        assert_eq!(Text::styled(hostile, bold).plain(), clean);
        let mut text = Text::new();
        text.push(hostile, bold).push(hostile, bold);
        assert_eq!(text.plain(), format!("{clean}{clean}"));
        assert_eq!(
            text.render(ColorMode::TrueColor),
            format!("\u{1b}[1m{clean}{clean}\u{1b}[0m")
        );
        // Everything else is kept as it is, without copying.
        let fine = "↑ Manhattan · 東京 e\u{301} Москва القطار 🚇 👍🏽 \
                    👨\u{200d}👩\u{200d}👧 می\u{200c}خوام\n"
            .to_owned();
        let pointer = fine.as_ptr();
        let span = Span::new(fine, bold);
        assert_eq!(span.text().as_ptr(), pointer);
    }

    /// OUT-2: with color, each styled span is wrapped in its codes and a reset; plain
    /// spans get none. 24-bit colors are written as such.
    #[test]
    fn renders_ansi_codes() {
        let green = anstyle::RgbColor(0x00, 0x93, 0x3C);
        let badge = Style::new()
            .bold()
            .fg_color(Some(anstyle::RgbColor(255, 255, 255).into()))
            .bg_color(Some(green.into()));
        let mut text = Text::from("Take ");
        text.push_span(Span::atomic(" 6 ", badge));
        text.push(" now", Style::new().dimmed().italic());
        assert_eq!(
            text.render(ColorMode::TrueColor),
            "Take \u{1b}[1m\u{1b}[38;2;255;255;255m\u{1b}[48;2;0;147;60m 6 \u{1b}[0m\
             \u{1b}[2m\u{1b}[3m now\u{1b}[0m"
        );
        assert_eq!(text.render(ColorMode::Off), "Take  6  now");
        assert_eq!(Text::new().render(ColorMode::TrueColor), "");
    }

    /// OUT-2a: in 256-color mode, the same codes, with each 24-bit color replaced by
    /// its nearest 256-palette color. (Badge backgrounds in official line colors have
    /// a palette table of their own, BRD-9, so this color isn't one of them.)
    #[test]
    fn renders_256_colors() {
        let style = Style::new()
            .bold()
            .fg_color(Some(anstyle::RgbColor(255, 255, 255).into()))
            .bg_color(Some(anstyle::RgbColor(0x00, 0x8F, 0x60).into()));
        let mut text = Text::from("Take ");
        text.push_span(Span::atomic(" 6 ", style));
        text.push(" now", Style::new().dimmed().italic());
        assert_eq!(
            text.render(ColorMode::Ansi256),
            "Take \u{1b}[1m\u{1b}[38;5;231m\u{1b}[48;5;29m 6 \u{1b}[0m\
             \u{1b}[2m\u{1b}[3m now\u{1b}[0m"
        );
    }
}
