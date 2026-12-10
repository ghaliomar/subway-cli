//! Wrapping styled text to a width without splitting route badges (ALR-LINE).
//!
//! Lines break at whitespace in plain text, never inside an
//! [atomic](super::Span::atomic) span such as a badge: a badge's padding is spaces,
//! but they belong to the badge. A word too long for a line on its own is split
//! between characters, but still never inside a badge; a badge wider than the whole
//! line gets a line to itself and sticks out.
//!
//! On the board, an alert's text hangs from its label: [`hang`] puts the label before
//! the first line and indents the others under it, and [`wrap_hanging`] does both.

use super::styled::prefix_within;
use super::{Span, Style, Text, display_width};

/// Wraps `text` into lines at most `width` columns wide, breaking only at whitespace
/// and never inside a badge (ALR-LINE).
///
/// - Each `\n` in the text starts a new line.
/// - Whitespace where a line breaks is dropped, and so is trailing whitespace, except
///   inside a badge. Spaces at the start of the text are kept.
/// - A word wider than `width` is split between characters, never inside a badge. A
///   badge wider than `width` goes on a line of its own, which is the only way a line
///   can be wider than `width`. A `width` of 0 is treated as 1.
/// - With `max_lines`, the text is cut to that many lines. If anything was cut, the
///   last line is cut to leave room for a dim `…` at the end, which says there's more.
///
/// Every input gives at least one line, possibly empty, unless `max_lines` is 0.
///
/// ```
/// use subway::render::{route_text, wrap, Style};
///
/// let text = route_text("Take the [4][5][6] or [N][Q][R][W] instead", Style::new());
/// let lines: Vec<String> = wrap(&text, 18, None).iter().map(|line| line.plain()).collect();
/// assert_eq!(lines, ["Take the  4   5 ", " 6  or  N   Q   R ", " W  instead"]);
///
/// let lines: Vec<String> = wrap(&text, 18, Some(2)).iter().map(|line| line.plain()).collect();
/// assert_eq!(lines, ["Take the  4   5 ", " 6  or  N   Q …"]);
/// ```
#[must_use]
pub fn wrap(text: &Text, width: usize, max_lines: Option<usize>) -> Vec<Text> {
    let width = width.max(1);
    let mut lines = Lines::new(width);
    for paragraph in paragraphs(text) {
        lines.paragraph(&words(&paragraph));
    }
    let mut lines = lines.done;
    if let Some(max) = max_lines
        && lines.len() > max
    {
        lines.truncate(max);
        if let Some(last) = lines.last_mut() {
            last.crop(width - 1);
            last.trim_end();
            last.push("…", Style::new().dimmed());
        }
    }
    lines
}

/// The narrowest `text` can be [wrapped](wrap()) to without splitting a word: the
/// width of its widest word, a badge counting as part of any word it touches. 0 if
/// there's no word.
///
/// Tables wrap a column this far before they resort to splitting words.
pub(crate) fn widest_word(text: &Text) -> usize {
    paragraphs(text)
        .iter()
        .flat_map(|paragraph| words(paragraph))
        .map(|word| word.width())
        .max()
        .unwrap_or(0)
}

/// The narrowest `text` can be [wrapped](wrap()) to with no line wider: the width of
/// its widest badge or character. 0 for empty text.
pub(crate) fn widest_part(text: &Text) -> usize {
    text.spans()
        .iter()
        .map(|span| {
            if span.is_atomic() {
                return span.width();
            }
            span.text()
                .chars()
                .map(|c| display_width(c.encode_utf8(&mut [0; 4])))
                .max()
                .unwrap_or(0)
        })
        .max()
        .unwrap_or(0)
}

/// The text's spans split into paragraphs at each `\n`, which isn't kept.
fn paragraphs(text: &Text) -> Vec<Vec<Span>> {
    let mut paragraphs = Vec::new();
    let mut current = Vec::new();
    for span in text.spans() {
        if span.is_atomic() {
            current.push(span.clone());
            continue;
        }
        for (index, part) in span.text().split('\n').enumerate() {
            if index > 0 {
                paragraphs.push(std::mem::take(&mut current));
            }
            if !part.is_empty() {
                current.push(Span::new(part, span.style()));
            }
        }
    }
    paragraphs.push(current);
    paragraphs
}

/// A word, the unit wrapping keeps together when it can, with the whitespace before
/// it.
struct Word {
    /// The whitespace before the word, in its styles.
    gap: Vec<Span>,
    /// The word: non-whitespace runs and atomic spans, with no whitespace between
    /// them (atomic spans can contain spaces).
    word: Vec<Span>,
}

impl Word {
    /// Width of the whitespace before the word.
    fn gap_width(&self) -> usize {
        self.gap.iter().map(Span::width).sum()
    }

    /// Width of the word.
    fn width(&self) -> usize {
        self.word.iter().map(Span::width).sum()
    }
}

/// The words of a paragraph. Whitespace after the last word is dropped.
fn words(paragraph: &[Span]) -> Vec<Word> {
    let mut words = Vec::new();
    let mut gap = Vec::new();
    let mut word = Vec::new();
    for span in paragraph {
        if span.is_atomic() {
            word.push(span.clone());
            continue;
        }
        for (is_space, run) in runs(span.text()) {
            if is_space {
                if !word.is_empty() {
                    words.push(Word {
                        gap: std::mem::take(&mut gap),
                        word: std::mem::take(&mut word),
                    });
                }
                gap.push(Span::new(run, span.style()));
            } else {
                word.push(Span::new(run, span.style()));
            }
        }
    }
    if !word.is_empty() {
        words.push(Word { gap, word });
    }
    words
}

/// Splits `text` into alternating runs of whitespace and other characters, each with
/// whether it's whitespace. Whitespace control characters such as tabs become spaces,
/// so they take up the column they appear to.
fn runs(text: &str) -> Vec<(bool, String)> {
    let mut runs: Vec<(bool, String)> = Vec::new();
    for c in text.chars() {
        let is_space = c.is_whitespace();
        let c = if is_space && c.is_control() { ' ' } else { c };
        match runs.last_mut() {
            Some((space, run)) if *space == is_space => run.push(c),
            _ => runs.push((is_space, c.to_string())),
        }
    }
    runs
}

/// Wrapped lines, being built.
struct Lines {
    /// The finished lines.
    done: Vec<Text>,
    /// The line being filled.
    line: Text,
    /// The width of [`line`](Lines::line).
    used: usize,
    /// The width to wrap to, at least 1.
    width: usize,
}

impl Lines {
    /// No lines yet, for wrapping to `width`.
    fn new(width: usize) -> Self {
        Lines {
            done: Vec::new(),
            line: Text::new(),
            used: 0,
            width,
        }
    }

    /// Adds a span to the current line.
    fn push(&mut self, span: Span) {
        self.used += span.width();
        self.line.push_span(span);
    }

    /// Finishes the current line, trimming its trailing whitespace.
    fn finish_line(&mut self) {
        let mut line = std::mem::take(&mut self.line);
        line.trim_end();
        self.done.push(line);
        self.used = 0;
    }

    /// Wraps one paragraph's words onto lines of their own, greedily: each word goes on
    /// the current line if it fits, otherwise on a new one.
    fn paragraph(&mut self, words: &[Word]) {
        for (index, word) in words.iter().enumerate() {
            let at_start = self.used == 0 && self.line.is_empty();
            // A gap at the start of a line is dropped, except at the start of the
            // paragraph: that's indentation.
            if (!at_start || index == 0)
                && self.used + word.gap_width() + word.width() <= self.width
            {
                for span in word.gap.iter().chain(&word.word) {
                    self.push(span.clone());
                }
                continue;
            }
            if !at_start {
                self.finish_line();
            }
            self.place(&word.word);
        }
        self.finish_line();
    }

    /// Puts a word at the start of a line, splitting it over several lines if it's
    /// wider than one, but never inside an atomic span.
    fn place(&mut self, word: &[Span]) {
        for span in word {
            if span.is_atomic() {
                if self.used > 0 && self.used + span.width() > self.width {
                    self.finish_line();
                }
                self.push(span.clone());
                continue;
            }
            let mut rest = span.text();
            while !rest.is_empty() {
                let mut head = prefix_within(rest, self.width.saturating_sub(self.used));
                if head.is_empty() {
                    if self.used > 0 {
                        self.finish_line();
                        continue;
                    }
                    // A character wider than the whole line: it has to go somewhere.
                    let first = rest.chars().next().map_or(0, char::len_utf8);
                    head = &rest[..first];
                }
                self.push(Span::new(head, span.style()));
                rest = &rest[head.len()..];
            }
        }
    }
}

/// Puts `prefix` before the first line and indents the others to match: a hanging
/// indent, as for the mark and label (`⚠ Delays    `) that start an alert line
/// (ALR-LINE). Trailing whitespace is trimmed from each line.
///
/// ```
/// use subway::render::{hang, wrap, Text};
///
/// let body = Text::from("Uptown trains are delayed");
/// let lines = hang(&Text::from("⚠ Delays  "), wrap(&body, 14, None));
/// let lines: Vec<String> = lines.iter().map(|line| line.plain()).collect();
/// assert_eq!(lines, ["⚠ Delays  Uptown trains", "          are delayed"]);
/// ```
#[must_use]
pub fn hang(prefix: &Text, lines: Vec<Text>) -> Vec<Text> {
    let indent = " ".repeat(prefix.width());
    lines
        .into_iter()
        .enumerate()
        .map(|(index, line)| {
            let mut out = if index == 0 {
                prefix.clone()
            } else {
                Text::from(indent.as_str())
            };
            out.append(line).trim_end();
            out
        })
        .collect()
}

/// [Wraps](wrap) `text` to the width left after `prefix`, and [hangs](hang) it from
/// `prefix`: the shape of an alert line on the board (ALR-LINE).
///
/// The text is wrapped to at least 1 column, so with a prefix as wide as `width` or
/// wider, lines stick out.
///
/// ```
/// use subway::render::{route_text, wrap_hanging, Style, Text};
///
/// let prefix = Text::from("• Planned   ");
/// let body = route_text("In Manhattan, downtown [4][5][6] skip 86 St", Style::new());
/// let lines = wrap_hanging(&prefix, &body, 32, Some(2));
/// let lines: Vec<String> = lines.iter().map(|line| line.plain()).collect();
/// assert_eq!(lines, ["• Planned   In Manhattan,", "            downtown  4   5 …"]);
/// ```
#[must_use]
pub fn wrap_hanging(
    prefix: &Text,
    text: &Text,
    width: usize,
    max_lines: Option<usize>,
) -> Vec<Text> {
    hang(
        prefix,
        wrap(text, width.saturating_sub(prefix.width()), max_lines),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{badge, display_width, route_text};

    /// The plain text of each line.
    fn plain(lines: &[Text]) -> Vec<String> {
        lines.iter().map(Text::plain).collect()
    }

    /// The texts of the lines' atomic spans: their badges, in order.
    fn badges(lines: &[Text]) -> Vec<String> {
        lines
            .iter()
            .flat_map(Text::spans)
            .filter(|span| span.is_atomic())
            .map(|span| span.text().to_owned())
            .collect()
    }

    /// The text without any whitespace, to check that wrapping lost nothing.
    fn ink(text: &str) -> String {
        text.chars().filter(|c| !c.is_whitespace()).collect()
    }

    /// Alert headers from `tests/fixtures/alerts.json`, plus a few written for these
    /// tests.
    const HEADERS: [&str; 10] = [
        "Take the [4][5][6][N][Q][R][W] or [L] instead of [A][C][E]",
        "Downtown [4][5][6] skip 86 St; [6X] runs express; [foo] stays",
        "In Manhattan, downtown [4] local and [6] skip 116 St, 110 St, 103 St, 96 St, \
         77 St, 68 St and 51 St while we replace tracks, so plan ahead and allow extra \
         travel time",
        "Downtown [E][F][R] trains are running with delays while we conduct track \
         maintenance in Queens.",
        "All [SIR] trains from Grasmere and Clifton board from the Tottenville-bound \
         platform",
        "In Brooklyn and Manhattan, [C] service is rerouted via [D] and [F] in both \
         directions between Jay St-MetroTech and 59 St-Columbus Circle",
        "In Queens, Jamaica-bound [E][F] local skips 36 St, Steinway St, 46 St, Northern \
         Blvd and 65 St",
        "In Manhattan, uptown [C] skips 72 St, 81 St-Museum of Natural History, 86 St, \
         96 St, 103 St, Cathedral Pkwy-110 St and 116 St",
        "[2][3] runs every 12 minutes",
        "No [5] between E 180 St, Bronx and Bowling Green, Manhattan ↑ ↓ ⚠ • … ◆ · →",
    ];

    /// ALR-LINE: wrapping never splits a badge, never goes past the width, and loses
    /// nothing but whitespace, at every width from 8 to 60.
    #[test]
    fn wrapping_never_splits_a_badge() {
        for header in HEADERS {
            for style in [Style::new(), Style::new().dimmed()] {
                let text = route_text(header, style);
                for width in 8..=60 {
                    let lines = wrap(&text, width, None);
                    for line in &lines {
                        assert!(line.width() <= width, "{line:?} wider than {width}");
                        if let Some(last) = line.spans().last() {
                            let text = last.text();
                            assert!(last.is_atomic() || text == text.trim_end(), "{line:?}");
                        }
                        for span in line.spans().iter().filter(|span| span.is_atomic()) {
                            let label = span.text();
                            assert!(label.len() >= 3, "{label:?}");
                            assert!(label.starts_with(' ') && label.ends_with(' '));
                        }
                    }
                    assert_eq!(
                        badges(&lines),
                        badges(std::slice::from_ref(&text)),
                        "{width}"
                    );
                    let joined: String = plain(&lines).concat();
                    assert_eq!(ink(&joined), ink(&text.plain()), "{width}");
                }
            }
        }
    }

    /// ALR-LINE: with a cap, there are at most that many lines, none past the width, and
    /// a cut last line ends with a dim `…`.
    #[test]
    fn capped_wrapping_stays_in_bounds() {
        for header in HEADERS {
            let text = route_text(header, Style::new());
            for width in 8..=60 {
                let all = wrap(&text, width, None);
                for cap in 1..=3 {
                    let lines = wrap(&text, width, Some(cap));
                    assert_eq!(lines.len(), all.len().min(cap));
                    for line in &lines {
                        assert!(line.width() <= width, "{line:?} wider than {width}");
                    }
                    let last = lines.last().unwrap().spans().last().unwrap();
                    if all.len() > cap {
                        assert_eq!(*last, Span::new("…", Style::new().dimmed()));
                    } else {
                        assert_eq!(lines, all);
                    }
                }
            }
        }
    }

    /// ALR-LINE: lines break at spaces, greedily, like Rich.
    #[test]
    fn breaks_at_spaces() {
        let text = Text::from("Uptown trains are delayed while we fix a signal");
        assert_eq!(
            plain(&wrap(&text, 20, None)),
            ["Uptown trains are", "delayed while we fix", "a signal"]
        );
        assert_eq!(plain(&wrap(&text, 100, None)), [text.plain()]);
    }

    /// Words longer than the line are split between characters.
    #[test]
    fn splits_long_words() {
        let text = Text::from("see https://new.mta.info/alerts now");
        assert_eq!(
            plain(&wrap(&text, 10, None)),
            ["see", "https://ne", "w.mta.info", "/alerts", "now"]
        );
        let wide = Text::from("東京東京東");
        assert_eq!(plain(&wrap(&wide, 5, None)), ["東京", "東京", "東"]);
        assert_eq!(plain(&wrap(&wide, 3, None)), ["東", "京", "東", "京", "東"]);
        // Too wide for the line at all, but every character goes somewhere.
        assert_eq!(plain(&wrap(&wide, 1, None)), ["東", "京", "東", "京", "東"]);
    }

    /// A word that runs into a badge is split before the badge rather than through it.
    #[test]
    fn splits_long_words_around_badges() {
        let mut text = Text::from("abcdef");
        text.push_span(badge("SIR", false))
            .push("ghi", Style::new());
        assert_eq!(plain(&wrap(&text, 8, None)), ["abcdef", " SIR ghi"]);
        assert_eq!(plain(&wrap(&text, 6, None)), ["abcdef", " SIR g", "hi"]);
    }

    /// ALR-LINE: a badge that exactly fills what's left of a line, after the end of a
    /// word split across lines, stays on that line.
    #[test]
    fn badge_exactly_filling_a_line_inside_a_long_word() {
        let text = route_text("abcdefghijklm[A]", Style::new());
        let lines = wrap(&text, 8, None);
        assert_eq!(plain(&lines), ["abcdefgh", "ijklm A "]);
        assert_eq!(badges(&lines), [" A "]);
        assert!(lines.iter().all(|line| line.width() <= 8));
    }

    /// ALR-LINE: a badge wider than the line gets a line of its own rather than being
    /// split.
    #[test]
    fn badge_wider_than_the_line() {
        let text = route_text("[SIR][1] trains", Style::new());
        let lines = wrap(&text, 3, None);
        assert_eq!(plain(&lines), [" SIR ", " 1 ", "tra", "ins"]);
        assert_eq!(badges(&lines), [" SIR ", " 1 "]);
        let lines = wrap(&text, 0, None);
        assert_eq!(badges(&lines), [" SIR ", " 1 "]);
    }

    /// Hard line breaks start new lines; blank lines stay; leading spaces are kept,
    /// spaces at a break are not; tabs count as spaces.
    #[test]
    fn whitespace() {
        let text = Text::from("Take the M101.\n\nOr walk.");
        assert_eq!(
            plain(&wrap(&text, 40, None)),
            ["Take the M101.", "", "Or walk."]
        );
        let text = Text::from("  indented text   with   gaps   ");
        assert_eq!(
            plain(&wrap(&text, 14, None)),
            ["  indented", "text   with", "gaps"]
        );
        assert_eq!(plain(&wrap(&Text::from("a\tb"), 10, None)), ["a b"]);
        assert_eq!(plain(&wrap(&Text::new(), 10, None)), [""]);
        assert_eq!(plain(&wrap(&Text::from("   "), 10, None)), [""]);
        assert_eq!(wrap(&Text::from("a"), 10, Some(0)), []);
    }

    /// Styles survive wrapping, and spans in one style are joined back together.
    #[test]
    fn keeps_styles() {
        let dim = Style::new().dimmed();
        let mut text = Text::styled("Delays on the ", dim);
        text.push_span(badge("6", false));
        text.push(" express", Style::new().bold());
        let lines = wrap(&text, 16, None);
        assert_eq!(lines[0].spans(), [Span::new("Delays on the", dim)]);
        assert_eq!(
            lines[1].spans(),
            [
                badge("6", false),
                Span::new(" express", Style::new().bold())
            ]
        );
    }

    /// ALR-LINE: the line cap cuts the last line short enough for the `…`, keeping a
    /// badge whole or dropping it.
    #[test]
    fn cap_with_badges() {
        let text = route_text("Take the [4][5][6] or [N][Q][R][W] instead", Style::new());
        let lines = wrap(&text, 18, Some(1));
        assert_eq!(plain(&lines), ["Take the  4   5 …"]);
        let lines = wrap(&text, 18, Some(2));
        assert_eq!(plain(&lines), ["Take the  4   5 ", " 6  or  N   Q …"]);
        assert_eq!(badges(&lines), [" 4 ", " 5 ", " 6 ", " N ", " Q "]);
        // A line that is all badge, at a width the badge just fills.
        let text = route_text("[SIR] [SIR] [SIR]", Style::new());
        assert_eq!(plain(&wrap(&text, 5, Some(1))), ["…"]);
    }

    /// ALR-LINE: the hanging indent lines continuation lines up under the text, and
    /// matches the prefix's display width, not its length in bytes.
    #[test]
    fn hanging_indent() {
        let prefix = Text::styled("⚠ Delays    ", Style::new().bold());
        let body = route_text("Uptown [4][5][6] trains are delayed", Style::new());
        let lines = wrap_hanging(&prefix, &body, 30, None);
        assert_eq!(
            plain(&lines),
            [
                "⚠ Delays    Uptown  4   5   6 ",
                "            trains are delayed"
            ]
        );
        assert_eq!(
            lines[0].spans()[0],
            Span::new("⚠ Delays    ", Style::new().bold())
        );
        for line in &lines {
            assert!(display_width(&line.plain()) <= 30);
        }
        // An empty body leaves just the prefix, trimmed.
        assert_eq!(
            plain(&wrap_hanging(&prefix, &Text::new(), 30, None)),
            ["⚠ Delays"]
        );
    }

    /// ALR-LINE: a long alert at 60 columns wraps under its label and is capped at two
    /// lines ending in `…`.
    #[test]
    fn alert_line_wraps_with_hanging_indent_and_cap() {
        let header = HEADERS[2];
        let prefix = Text::from("• Planned   ");
        let body = route_text(header, Style::new().dimmed());
        let lines = plain(&wrap_hanging(&prefix, &body, 60, Some(2)));
        assert_eq!(
            lines,
            [
                "• Planned   In Manhattan, downtown  4  local and  6  skip",
                "            116 St, 110 St, 103 St, 96 St, 77 St, 68 St and…",
            ]
        );
        assert!(
            lines[0].starts_with("• Planned   In Manhattan"),
            "{lines:?}"
        );
        assert!(lines[1].starts_with(&" ".repeat(12)) && lines[1].ends_with('…'));
        assert!(lines.iter().all(|line| display_width(line) <= 60));
    }

    /// The widest word counts a badge as part of the word it touches, and the widest
    /// part is the widest badge or character: the two limits on how narrow a table
    /// column can wrap.
    #[test]
    fn widest_word_and_part() {
        let text = route_text("Times Sq-42 St [N][Q][R] ab[SIR]cd", Style::new());
        assert_eq!(widest_word(&text), "ab SIR cd".len());
        assert_eq!(widest_part(&text), " SIR ".len());
        let text = Text::from("Clinton-Washington Avs\n東京");
        assert_eq!(widest_word(&text), "Clinton-Washington".len());
        assert_eq!(widest_part(&text), 2);
        assert_eq!(widest_word(&Text::new()), 0);
        assert_eq!(widest_part(&Text::new()), 0);
        assert_eq!(widest_word(&Text::from("   ")), 0);
    }
}
