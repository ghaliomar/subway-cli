//! Service alerts as text: one short entry per alert under the board, and the full
//! list that `subway alerts` prints.
//!
//! Each alert starts with a mark and a label, `⚠ Delays    ` or `• Planned   `, and its
//! text wraps under the label (ALR-LINE):
//!
//! ```text
//! ⚠ Delays    Downtown  E   F   R  trains are running with delays while we conduct
//!             track maintenance in Queens.
//! • Reduced    5  runs every 20 minutes · Nov 14 - 15, Sat and Sun, days and
//!             evenings
//! ```
//!
//! - The **mark** says how much it matters: a yellow ⚠ for something wrong right now
//!   ([urgent](Alert::urgent)), a dim • for planned work and information.
//! - The **text** is the alert's summary, with routes drawn as [badges](super::badge).
//!   It's dim unless it's urgent and under way, so the alerts that change a rider's
//!   trip right now stand out.
//! - After the text comes **when** it applies, if that isn't "right now": the start
//!   time of a period about to begin, or the MTA's own words for planned work,
//!   such as "Weekends, 9:45 PM Fri to 5 AM Mon". Times are New York's
//!   ([`time`](crate::time)).
//!
//! Under the board, each alert gets at most two lines ([`alert_line`]): the board is for
//! glancing at. `subway alerts` shows everything ([`alert_details`], [`alert_list`]),
//! and `subway alerts --upcoming` the alerts of the days ahead ([`upcoming_list`]).

use anstyle::AnsiColor;

use super::{Span, Style, Text, display_width, hang, route_text, wrap, wrap_hanging};
use crate::alerts::{Alert, LABEL_WIDTH, Relevant, Upcoming};
use crate::time::{Timestamp, day, same_day, time_of_day, weekday_time};

/// How many lines an alert gets under the board. Two is enough to say what's going on;
/// the full text is a `subway alerts` away.
pub const BOARD_ALERT_LINES: usize = 2;

/// The most alerts under the board (BRD-8). The board is about trains; the rest are a
/// `subway alerts` away, and the board says how many there are.
const MAX_ALERTS: usize = 4;

/// The style of things that need attention: urgent alerts' labels and the board's
/// warnings.
pub(super) fn yellow() -> Style {
    Style::new().fg_color(Some(AnsiColor::Yellow.into()))
}

/// The mark and label before an alert's text: `⚠ Delays    ` in yellow for an urgent
/// alert, `• Planned   ` dimmed otherwise (ALR-LINE). The label is padded to
/// [`LABEL_WIDTH`] plus a space, so the texts of a list line up.
fn prefix(alert: &Alert) -> Text {
    let (mark, mark_style, label_style) = if alert.urgent() {
        ("⚠ ", yellow().bold(), yellow())
    } else {
        ("• ", Style::new().dimmed(), Style::new().dimmed())
    };
    let mut prefix = Text::styled(mark, mark_style);
    prefix.push(format!("{:<LABEL_WIDTH$} ", alert.label()), label_style);
    prefix
}

/// The alert's summary with its routes as badges, dimmed if it's not under way at `now`
/// or not urgent (ALR-LINE).
fn body(alert: &Alert, now: Timestamp) -> Text {
    let style = if alert.active(now) && alert.urgent() {
        Style::new()
    } else {
        Style::new().dimmed()
    };
    route_text(&alert.header, style)
}

/// When the alert applies, if that's worth saying (ALR-LINE):
///
/// - a period starts within the alert's lead time: `from 9:45 PM` if it starts today,
///   `from Sat 9:45 PM` otherwise, in New York time. This holds even if another period
///   is under way, which the rider can see is happening already;
/// - otherwise, if it's urgent: nothing. It's happening now, which is what matters;
/// - otherwise: the MTA's own words, such as "Nov 14 - 15, Sat and Sun", if it gave
///   any.
fn when(alert: &Alert, now: Timestamp) -> Option<String> {
    if let Some(start) = alert.upcoming_start(now) {
        let time = if same_day(start, now) {
            time_of_day(start)
        } else {
            weekday_time(start)
        };
        Some(format!("from {time}"))
    } else if alert.urgent() || alert.when.is_empty() {
        None
    } else {
        Some(alert.when.clone())
    }
}

/// One alert as it appears under the board: the mark and label, then the text and when
/// it applies, wrapped under the label to `width` columns, in at most
/// [`BOARD_ALERT_LINES`] lines (ALR-LINE).
///
/// A cut alert ends with a dim `…`. Badges are never split: one that doesn't fit whole
/// before the `…` is left out. Lines can be wider than `width` only if `width` leaves
/// no room for text after the label.
///
/// ```
/// use subway::alerts::Alert;
/// use subway::render::alert_line;
/// use subway::time::Timestamp;
///
/// let alert = Alert {
///     id: "1".to_owned(),
///     kind: "Delays".to_owned(),
///     header: "Uptown [4][5] trains are delayed while we fix a signal at 86 St".to_owned(),
///     description: String::new(),
///     when: String::new(),
///     periods: Vec::new(),
///     lead: jiff::SignedDuration::ZERO,
///     scopes: Vec::new(),
/// };
/// let now = Timestamp::from_second(1_794_673_435).unwrap();
/// let lines: Vec<String> = alert_line(&alert, now, 40).iter().map(|l| l.plain()).collect();
/// assert_eq!(
///     lines,
///     [
///         "⚠ Delays    Uptown  4   5  trains are",
///         "            delayed while we fix a…",
///     ]
/// );
/// ```
#[must_use]
pub fn alert_line(alert: &Alert, now: Timestamp, width: usize) -> Vec<Text> {
    let mut body = body(alert, now);
    if let Some(when) = when(alert, now) {
        body.push(format!(" · {when}"), Style::new().dimmed());
    }
    wrap_hanging(&prefix(alert), &body, width, Some(BOARD_ALERT_LINES))
}

/// The alerts under the board (BRD-8), or under a followed train: up to [`MAX_ALERTS`]
/// of those at the station and line-wide, urgent ones first, then how many more there
/// are and where to see them, with `hint`, the command that lists them all. Empty if
/// there are none at all.
pub(super) fn alerts_block(
    alerts: &Relevant,
    now: Timestamp,
    hint: &str,
    width: usize,
) -> Vec<Text> {
    let candidates = alerts.board_alerts();
    let shown = candidates.len().min(MAX_ALERTS);
    let mut lines: Vec<Text> = candidates[..shown]
        .iter()
        .flat_map(|alert| alert_line(alert, now, width))
        .collect();
    let more = candidates.len() - shown + alerts.elsewhere.len();
    if more > 0 {
        let plural = if more == 1 { "" } else { "s" };
        let dim = Style::new().dimmed();
        let mut text = Text::styled(format!("+ {more} more alert{plural} on these lines"), dim);
        let indent = Text::styled("  ", dim);
        if !hint.is_empty() {
            // The command is kept whole, on the next line if it doesn't fit beside the
            // count, so it can be copied as one: a name split over two lines would
            // paste as two commands. Only one wider than a whole line is wrapped, as no
            // line of the board is wider than the terminal.
            text.push(" · ", dim);
            if indent.width() + display_width(hint) <= width {
                text.push_span(Span::atomic(hint, dim));
            } else {
                text.push(hint, dim);
            }
        }
        lines.extend(wrap_hanging(&indent, &text, width, None));
    }
    lines
}

/// One alert in full, as `subway alerts` shows it: the mark, label and text as on the
/// board ([`alert_line`]) but never cut, then when it applies on a line of its own (dim
/// italic), then the description's paragraphs (dim), all under the label (ALR-LINE).
///
/// ```
/// use subway::alerts::Alert;
/// use subway::render::alert_details;
/// use subway::time::Timestamp;
///
/// let alert = Alert {
///     id: "1".to_owned(),
///     kind: "Planned - Part Suspended".to_owned(),
///     header: "No [7] between Hunters Point Av and 34 St-Hudson Yards".to_owned(),
///     description: "Take the [E] instead.\nShuttle buses run all weekend.".to_owned(),
///     when: "Sat and Sun, all day".to_owned(),
///     periods: Vec::new(),
///     lead: jiff::SignedDuration::ZERO,
///     scopes: Vec::new(),
/// };
/// let now = Timestamp::from_second(1_794_673_435).unwrap();
/// let lines: Vec<String> = alert_details(&alert, now, 50).iter().map(|l| l.plain()).collect();
/// assert_eq!(
///     lines,
///     [
///         "• Planned   No  7  between Hunters Point Av and 34",
///         "            St-Hudson Yards",
///         "            Sat and Sun, all day",
///         "            Take the  E  instead.",
///         "            Shuttle buses run all weekend.",
///     ]
/// );
/// ```
#[must_use]
pub fn alert_details(alert: &Alert, now: Timestamp, width: usize) -> Vec<Text> {
    details(alert, now, when(alert, now), width)
}

/// [`alert_details`], with `when` as the line saying when the alert applies, if any.
fn details(alert: &Alert, now: Timestamp, when: Option<String>, width: usize) -> Vec<Text> {
    let prefix = prefix(alert);
    let text_width = width.saturating_sub(prefix.width());
    let mut lines = wrap(&body(alert, now), text_width, None);
    if let Some(when) = when {
        let when = Text::styled(when, Style::new().dimmed().italic());
        lines.extend(wrap(&when, text_width, None));
    }
    if !alert.description.is_empty() {
        let description = route_text(&alert.description, Style::new().dimmed());
        lines.extend(wrap(&description, text_width, None));
    }
    hang(&prefix, lines)
}

/// The full list of alerts that `subway alerts` prints (BRD-10).
///
/// `title` comes first, in bold, wrapped if it's too long for `width`. Then each group that has alerts: a blank line, its
/// heading (bold and underlined) unless the heading is empty, and its alerts in full
/// ([`alert_details`]), with a blank line between alerts. Groups without alerts are
/// left out, and if every group is empty, the list says `No current alerts.` (dim).
///
/// ```
/// use subway::alerts::Alert;
/// use subway::render::alert_list;
/// use subway::time::Timestamp;
///
/// let alert = Alert {
///     id: "1".to_owned(),
///     kind: "Delays".to_owned(),
///     header: "Uptown [6] trains are delayed".to_owned(),
///     description: String::new(),
///     when: String::new(),
///     periods: Vec::new(),
///     lead: jiff::SignedDuration::ZERO,
///     scopes: Vec::new(),
/// };
/// let now = Timestamp::from_second(1_794_673_435).unwrap();
/// let groups = [("At this station", &[][..]), ("Line-wide", &[&alert][..])];
/// let lines: Vec<String> = alert_list("Alerts · 86 St", &groups, now, 80)
///     .iter()
///     .map(|line| line.plain())
///     .collect();
/// assert_eq!(
///     lines,
///     [
///         "Alerts · 86 St",
///         "",
///         "Line-wide",
///         "⚠ Delays    Uptown  6  trains are delayed",
///     ]
/// );
///
/// let lines = alert_list("Current disruptions", &[("", &[][..])], now, 80);
/// assert_eq!(lines[1].plain(), "No current alerts.");
/// ```
#[must_use]
pub fn alert_list(
    title: &str,
    groups: &[(&str, &[&Alert])],
    now: Timestamp,
    width: usize,
) -> Vec<Text> {
    let mut lines = wrap(&Text::styled(title, Style::new().bold()), width, None);
    let mut empty = true;
    for &(heading, alerts) in groups {
        if alerts.is_empty() {
            continue;
        }
        empty = false;
        lines.push(Text::new());
        if !heading.is_empty() {
            let heading = Text::styled(heading, Style::new().bold().underline());
            lines.extend(wrap(&heading, width, None));
        }
        for (index, alert) in alerts.iter().enumerate() {
            if index > 0 {
                lines.push(Text::new());
            }
            lines.extend(alert_details(alert, now, width));
        }
    }
    if empty {
        lines.push(Text::styled("No current alerts.", Style::new().dimmed()));
    }
    lines
}

/// The list of alerts coming up that `subway alerts --upcoming` prints.
///
/// `title` comes first, in bold, wrapped if it's too long for `width`. Then, for each
/// New York day an alert next starts on, in order: a blank line, the day as `Sat Nov
/// 14` (bold and underlined), and that day's alerts in full, as [`alert_details`] shows
/// them, with a blank line between alerts. Each says when it applies as `from 10:15 PM`,
/// its next start, followed by the MTA's own words for when it applies, if it gave any,
/// which cover its other periods. `upcoming` must be in order of start, as
/// [`upcoming`](crate::alerts::upcoming) gives them. With no alerts, the list says
/// `empty` (dim) after the title.
///
/// ```
/// use subway::alerts::{Alert, Period, Upcoming};
/// use subway::render::upcoming_list;
/// use subway::time::Timestamp;
///
/// let now = Timestamp::from_second(1_794_673_435).unwrap(); // Sat Nov 14, 11:23 AM
/// let start = Timestamp::from_second(1_794_708_000).unwrap(); // Sat Nov 14, 9:00 PM
/// let alert = Alert {
///     id: "1".to_owned(),
///     kind: "Planned - Part Suspended".to_owned(),
///     header: "No [7] between Hunters Point Av and 34 St-Hudson Yards".to_owned(),
///     description: String::new(),
///     when: "Weekends, 9 PM Sat to 5 AM Mon".to_owned(),
///     periods: vec![Period { start, end: None }],
///     lead: jiff::SignedDuration::ZERO,
///     scopes: Vec::new(),
/// };
/// let upcoming = [Upcoming { start, alert: &alert }];
/// let lines: Vec<String> = upcoming_list("Coming up", &upcoming, now, "None.", 80)
///     .iter()
///     .map(|line| line.plain())
///     .collect();
/// assert_eq!(
///     lines,
///     [
///         "Coming up",
///         "",
///         "Sat Nov 14",
///         "• Planned   No  7  between Hunters Point Av and 34 St-Hudson Yards",
///         "            from 9:00 PM · Weekends, 9 PM Sat to 5 AM Mon",
///     ]
/// );
/// ```
#[must_use]
pub fn upcoming_list(
    title: &str,
    upcoming: &[Upcoming],
    now: Timestamp,
    empty: &str,
    width: usize,
) -> Vec<Text> {
    let mut lines = wrap(&Text::styled(title, Style::new().bold()), width, None);
    if upcoming.is_empty() {
        lines.push(Text::styled(empty, Style::new().dimmed()));
    }
    let mut previous: Option<Timestamp> = None;
    for item in upcoming {
        lines.push(Text::new());
        if previous.is_none_or(|previous| !same_day(previous, item.start)) {
            let heading = Text::styled(day(item.start), Style::new().bold().underline());
            lines.extend(wrap(&heading, width, None));
        }
        previous = Some(item.start);
        let mut when = format!("from {}", time_of_day(item.start));
        if !item.alert.when.is_empty() {
            when.push_str(" · ");
            when.push_str(&item.alert.when);
        }
        lines.extend(details(item.alert, now, Some(when), width));
    }
    lines
}

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;

    use super::*;
    use crate::alerts::{Period, Scope};

    /// The tests' "now": 2026-11-14 08:00 in New York.
    fn now() -> Timestamp {
        "2026-11-14T08:00:00-05:00".parse().unwrap()
    }

    /// An alert of `kind` with `header`, on the R, that started an hour ago and is
    /// shown an hour before it starts.
    fn alert(kind: &str, header: &str) -> Alert {
        Alert {
            id: "id".to_owned(),
            kind: kind.to_owned(),
            header: header.to_owned(),
            description: String::new(),
            when: String::new(),
            periods: vec![Period {
                start: now() - SignedDuration::from_hours(1),
                end: None,
            }],
            lead: SignedDuration::from_hours(1),
            scopes: vec![Scope {
                route: Some("R".to_owned()),
                stop_id: None,
                direction: None,
            }],
        }
    }

    /// The same alert, starting `minutes` from now instead.
    fn starting_in(mut alert: Alert, minutes: i64) -> Alert {
        alert.periods[0].start = now() + SignedDuration::from_mins(minutes);
        alert
    }

    /// The plain text of each line.
    fn plain(lines: &[Text]) -> Vec<String> {
        lines.iter().map(Text::plain).collect()
    }

    /// A long planned-work header.
    const LONG: &str = "In Manhattan, downtown [4] local and [6] skip 116 St, 110 St, 103 St, \
                        96 St, 77 St, 68 St and 51 St while we replace tracks, so plan ahead \
                        and allow extra travel time";

    /// ALR-LINE: a long alert at 60 columns starts with its dim mark and label, padded
    /// to 9 columns, wraps under the label and is cut at two lines with `…`. The
    /// wrapping on its own is tested in `wrap.rs`.
    #[test]
    fn alert_line_wraps_with_hanging_indent_and_cap() {
        let lines = alert_line(&alert("Planned - Stops Skipped", LONG), now(), 60);
        assert_eq!(
            plain(&lines),
            [
                "• Planned   In Manhattan, downtown  4  local and  6  skip",
                "            116 St, 110 St, 103 St, 96 St, 77 St, 68 St and…",
            ]
        );
        let dim = Style::new().dimmed();
        assert_eq!(
            lines[0].spans()[0],
            Span::new("• Planned   In Manhattan, downtown ", dim)
        );
        assert!(lines.iter().all(|line| line.width() <= 60));
    }

    /// ALR-LINE: an urgent alert has a bold yellow ⚠ and a yellow label, and its text
    /// isn't dimmed while it's under way; its badges keep their colors.
    #[test]
    fn urgent_alerts_stand_out() {
        let lines = alert_line(
            &alert("Delays", "Downtown [E][F][R] trains are delayed"),
            now(),
            80,
        );
        assert_eq!(
            plain(&lines),
            ["⚠ Delays    Downtown  E   F   R  trains are delayed"]
        );
        let spans = lines[0].spans();
        assert_eq!(spans[0], Span::new("⚠ ", yellow().bold()));
        assert_eq!(spans[1], Span::new("Delays    ", yellow()));
        assert_eq!(spans[2], Span::new("Downtown ", Style::new()));
        assert_eq!(spans[3], crate::render::badge("E", false));
    }

    /// ALR-3, ALR-LINE: labels are padded to the label column whatever their length,
    /// and kinds the MTA may add later are cut to fit it, between words where they can
    /// be.
    #[test]
    fn labels_line_up() {
        for (kind, start) in [
            ("Delays", "⚠ Delays    Trains"),
            ("Information Outage", "⚠ No data   Trains"),
            ("Station Notice", "• Notice    Trains"),
            ("Boarding Change", "• Boarding  Trains"),
            ("Part Suspended", "⚠ Suspended Trains"),
            ("Slow Speeds Ahead", "⚠ Slow      Trains"),
            ("Accessibility", "⚠ Accessibi Trains"),
        ] {
            let lines = alert_line(&alert(kind, "Trains"), now(), 80);
            assert_eq!(plain(&lines), [start], "{kind}");
        }
    }

    /// ALR-LINE, TIME-1: an alert that hasn't started yet says when it starts, in New
    /// York time, and is dim even if it's urgent.
    #[test]
    fn upcoming_alert_says_when() {
        let reroute = starting_in(alert("Planned - Reroute", "Reroute"), 45);
        assert_eq!(
            plain(&alert_line(&reroute, now(), 80)),
            ["• Planned   Reroute · from 8:45 AM"]
        );
        let delays = starting_in(alert("Delays", "Delays"), 30);
        let lines = alert_line(&delays, now(), 80);
        assert_eq!(plain(&lines), ["⚠ Delays    Delays · from 8:30 AM"]);
        assert_eq!(
            lines[0].spans()[2],
            Span::new("Delays · from 8:30 AM", Style::new().dimmed())
        );
    }

    /// ALR-LINE, TIME-1: an alert starting on another day in New York names the day,
    /// even when it's still the same day in UTC.
    #[test]
    fn upcoming_alert_on_another_day() {
        let mut late = alert("Planned - Reroute", "Reroute");
        late.lead = SignedDuration::from_hours(48);
        // 23:30 New York time is 04:30 the next day in UTC; 00:15 is the next day in
        // New York too.
        for (start, expected) in [
            ("2026-11-14T23:30:00-05:00", "from 11:30 PM"),
            ("2026-11-15T00:15:00-05:00", "from Sun 12:15 AM"),
        ] {
            late.periods[0].start = start.parse().unwrap();
            let lines = plain(&alert_line(&late, now(), 80));
            assert_eq!(lines, [format!("• Planned   Reroute · {expected}")]);
        }
    }

    /// ALR-LINE: planned work under way shows the MTA's "when"; an urgent alert under
    /// way shows none, even if it has one.
    #[test]
    fn when_under_way() {
        let mut planned = alert("Planned - Reroute", "Reroute");
        planned.when = "Weekends".to_owned();
        assert_eq!(
            plain(&alert_line(&planned, now(), 80)),
            ["• Planned   Reroute · Weekends"]
        );
        let mut delays = alert("Delays", "Delays");
        delays.when = "Weekends".to_owned();
        assert_eq!(
            plain(&alert_line(&delays, now(), 80)),
            ["⚠ Delays    Delays"]
        );
    }

    /// ALR-LINE: an alert under way with another period starting within its lead time
    /// says when that one starts, rather than its "when" text; its text isn't dimmed,
    /// since it's under way.
    #[test]
    fn under_way_with_a_period_starting_soon() {
        for (kind, start) in [
            ("Planned - Reroute", "• Planned "),
            ("Delays", "⚠ Delays  "),
        ] {
            let mut again = alert(kind, "Reroute");
            again.when = "Weekends".to_owned();
            again.periods.push(Period {
                start: now() + SignedDuration::from_mins(40),
                end: None,
            });
            assert!(again.active(now()));
            let lines = alert_line(&again, now(), 80);
            assert_eq!(
                plain(&lines),
                [format!("{start}  Reroute · from 8:40 AM")],
                "{kind}"
            );
            assert_eq!(
                plain(&alert_details(&again, now(), 80)),
                [
                    format!("{start}  Reroute"),
                    "            from 8:40 AM".to_owned()
                ],
                "{kind}"
            );
        }
        let mut delays = alert("Delays", "Reroute");
        delays.periods.push(Period {
            start: now() + SignedDuration::from_mins(40),
            end: None,
        });
        let lines = alert_line(&delays, now(), 80);
        assert_eq!(lines[0].spans()[2], Span::new("Reroute", Style::new()));
    }

    /// ALR-LINE: in details mode nothing is cut, and when it applies and the description
    /// follow on lines of their own, under the label.
    #[test]
    fn alert_details_are_uncapped() {
        let mut planned = alert("Planned - Stops Skipped", LONG);
        planned.description = "Take the M101.\nOr walk.".to_owned();
        planned.when = "Weekends".to_owned();
        let lines = alert_details(&planned, now(), 60);
        assert_eq!(
            plain(&lines),
            [
                "• Planned   In Manhattan, downtown  4  local and  6  skip",
                "            116 St, 110 St, 103 St, 96 St, 77 St, 68 St and",
                "            51 St while we replace tracks, so plan ahead and",
                "            allow extra travel time",
                "            Weekends",
                "            Take the M101.",
                "            Or walk.",
            ]
        );
        assert!(lines.iter().all(|line| display_width(&line.plain()) <= 60));
        assert_eq!(
            lines[4].spans()[1],
            Span::new("Weekends", Style::new().dimmed().italic())
        );
        assert_eq!(
            lines[5].spans()[1],
            Span::new("Take the M101.", Style::new().dimmed())
        );
    }

    /// BRD-10: groups without alerts are left out, and a list with no alerts at all
    /// says so.
    #[test]
    fn alert_list_skips_empty_groups() {
        let delays = alert("Delays", "Downtown [R] trains are delayed");
        let groups = [("Line-wide", &[&delays][..]), ("Empty", &[][..])];
        let lines = alert_list("Alerts · X", &groups, now(), 80);
        assert_eq!(
            plain(&lines),
            [
                "Alerts · X",
                "",
                "Line-wide",
                "⚠ Delays    Downtown  R  trains are delayed",
            ]
        );
        assert_eq!(lines[0].spans()[0].style(), Style::new().bold());
        assert_eq!(lines[2].spans()[0].style(), Style::new().bold().underline());

        let lines = alert_list("Alerts · X", &[("Line-wide", &[][..])], now(), 80);
        assert_eq!(plain(&lines), ["Alerts · X", "No current alerts."]);
        assert_eq!(lines[1].spans()[0].style(), Style::new().dimmed());
    }

    /// BRD-10: alerts in a group are separated by blank lines, and a group without a
    /// heading (the system-wide disruptions) starts straight after its blank line.
    #[test]
    fn alert_list_layout() {
        let first = alert("Delays", "First");
        let second = alert("Part Suspended", "Second");
        let lines = alert_list(
            "Current disruptions",
            &[("", &[&first, &second][..])],
            now(),
            80,
        );
        assert_eq!(
            plain(&lines),
            [
                "Current disruptions",
                "",
                "⚠ Delays    First",
                "",
                "⚠ Suspended Second",
            ]
        );
        // A title too long for the width wraps rather than overflowing.
        let lines = alert_list(
            "Alerts · Sutphin Blvd-Archer Av-JFK Airport (E J Z) ↓",
            &[],
            now(),
            40,
        );
        assert_eq!(
            plain(&lines),
            [
                "Alerts · Sutphin Blvd-Archer Av-JFK",
                "Airport (E J Z) ↓",
                "No current alerts."
            ]
        );
    }

    /// Alerts coming up are under the day they start on in New York, with a blank
    /// line between them and before each day, and say when they start, then the
    /// MTA's "when", if any. A list without any says so.
    #[test]
    fn upcoming_list_layout() {
        // 10:15 PM and 11:59 PM today, and midnight.
        let mut first = starting_in(alert("Planned - Reroute", "First"), 855);
        first.when = "Weekends".to_owned();
        let second = starting_in(alert("Delays", "Second"), 959);
        let third = starting_in(alert("Part Suspended", "Third"), 960);
        let upcoming = [&first, &second, &third].map(|alert| Upcoming {
            start: alert.periods[0].start,
            alert,
        });
        let lines = upcoming_list("Coming up", &upcoming, now(), "None.", 80);
        assert_eq!(
            plain(&lines),
            [
                "Coming up",
                "",
                "Sat Nov 14",
                "• Planned   First",
                "            from 10:15 PM · Weekends",
                "",
                "⚠ Delays    Second",
                "            from 11:59 PM",
                "",
                "Sun Nov 15",
                "⚠ Suspended Third",
                "            from 12:00 AM",
            ]
        );
        assert_eq!(lines[0].spans()[0].style(), Style::new().bold());
        assert_eq!(lines[2].spans()[0].style(), Style::new().bold().underline());
        assert_eq!(
            lines[4].spans()[1],
            Span::new("from 10:15 PM · Weekends", Style::new().dimmed().italic())
        );

        let lines = upcoming_list("Coming up", &[], now(), "None.", 80);
        assert_eq!(plain(&lines), ["Coming up", "None."]);
        assert_eq!(lines[1].spans()[0].style(), Style::new().dimmed());
    }

    /// ALR-LINE: an urgent alert under way has no "when" line in details mode, and
    /// routes in its description are badges.
    #[test]
    fn alert_details_of_urgent_alert() {
        let mut delays = alert("Delays", "Downtown [R] trains are delayed");
        delays.when = "Weekends".to_owned();
        delays.description = "Take the [N] instead.".to_owned();
        assert_eq!(
            plain(&alert_details(&delays, now(), 80)),
            [
                "⚠ Delays    Downtown  R  trains are delayed",
                "            Take the  N  instead.",
            ]
        );
    }
}
