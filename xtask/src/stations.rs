//! The station list: how `cargo xtask refresh-data` builds `data/stations.csv`
//! (STN-1, DATA-2), and what `cargo xtask live-check` compares it with (DATA-3).
//!
//! The station list comes from two sources:
//!
//! - The MTA's "MTA Subway Stations" dataset on data.ny.gov, for everything but the
//!   direction labels: stop IDs, complexes, lines, names, boroughs, routes and
//!   accessibility.
//! - `data/direction-labels.tsv`, a table kept by hand, for the labels. data.ny.gov's
//!   labels are mostly generic ("Uptown", "Outbound"), and backwards at 34 St-Hudson
//!   Yards; the table's match the platform signs. A platform the table doesn't list
//!   gets data.ny.gov's labels, and is reported. A refresh never writes the table.
//!
//! The station list keeps only the columns `subway` reads, with the names and in the
//! order of the earlier, web.mta.info file it replaces, followed by data.ny.gov's four
//! accessibility columns, which that file didn't have. Rows are ordered by
//! data.ny.gov's Station ID, numerically, as that file's were: search keeps file order
//! for ties (STN-7) and a complex's first platform stands for it (STN-2), so the order
//! is behavior. A few platforms share a Station ID, such as the two lines at W 4
//! St-Wash Sq. Those keep their order in the current file, and a new one goes after
//! them by stop ID, so the order never depends on how data.ny.gov sorts its rows.
//!
//! A refresh also writes `data/station-labels-upstream.tsv`: data.ny.gov's labels as
//! published. `subway` doesn't read it. The live check compares it with data.ny.gov's
//! current labels, so that a person hears when the MTA changes them and can decide
//! whether the label table should follow.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context as _, bail};
use jiff::Timestamp;
use subway::alerts::{is_bidi_control, is_invisible, is_line_break};
use subway::stations::{LABEL_TABLE_COLUMNS, LabelTable, Labels, clean_label, parse_label_table};

use crate::http::fetch;
use crate::refresh_data::{Table, summarize_changes};

/// The MTA's "MTA Subway Stations" dataset on the State of New York's open data portal,
/// as CSV, from the portal's version 3 export, which uses the dataset's column names. No
/// API key is needed. The older `/api/views/39hk-dx4f/rows.csv` download is retired on
/// 2026-12-22.
pub const URL: &str = "https://data.ny.gov/api/v3/views/39hk-dx4f/export.csv";

/// The dataset, as the generated files' comments name it.
const DATASET: &str = "data.ny.gov dataset 39hk-dx4f (MTA Subway Stations)";

/// The station list, from the repository root.
pub const STATION_LIST: &str = "data/stations.csv";

/// The hand-maintained direction label table, from the repository root.
pub const LABEL_TABLE: &str = "data/direction-labels.tsv";

/// The snapshot of data.ny.gov's own labels, from the repository root.
pub const UPSTREAM_LABELS: &str = "data/station-labels-upstream.tsv";

/// The station list's columns (STN-1), in the earlier file's order, then the
/// accessibility columns. data.ny.gov has columns with the same names.
///
/// data.ny.gov's data dictionary for the accessibility columns: `ADA` is 0 if the
/// station is not accessible, 1 if it's fully accessible and 2 if it's partially
/// accessible; `ADA Northbound` and `ADA Southbound` are 0 or 1, for each railroad
/// direction; and `ADA Notes` says which direction a station that's accessible one
/// way only is accessible in, in words, such as "Manhattan-bound only".
pub const COLUMNS: [&str; 12] = [
    "Complex ID",
    "GTFS Stop ID",
    "Line",
    "Stop Name",
    "Borough",
    "Daytime Routes",
    "North Direction Label",
    "South Direction Label",
    "ADA",
    "ADA Northbound",
    "ADA Southbound",
    "ADA Notes",
];

/// The position of the stop ID in [`COLUMNS`].
const STOP_ID: usize = 1;

/// The position of the stop name in [`COLUMNS`].
const STOP_NAME: usize = 3;

/// The position of the north label in [`COLUMNS`].
const NORTH: usize = 6;

/// The position of the south label in [`COLUMNS`].
const SOUTH: usize = 7;

/// The position of the first accessibility column in [`COLUMNS`]; the others follow
/// it.
const ADA: usize = 8;

/// The position of the accessibility notes in [`COLUMNS`].
const ADA_NOTES: usize = 11;

/// The positions in [`COLUMNS`] of the columns taken from data.ny.gov: all but the
/// labels.
pub const DATA_COLUMNS: [usize; 10] = [0, 1, 2, 3, 4, 5, 8, 9, 10, 11];

/// data.ny.gov's column that orders the rows.
const STATION_ID: &str = "Station ID";

/// What data.ny.gov writes in `ADA Notes` for a platform without notes.
const NO_NOTES: &str = "NaN";

/// The longest `ADA Notes` that isn't reported, in characters. data.ny.gov's are a few
/// words, such as "Uptown & The Bronx local only"; `subway search` shows them in its
/// table, so a much longer one is worth a look before it's bundled.
const MAX_NOTES: usize = 100;

/// One row of the station list: the values of [`COLUMNS`], in order.
pub type Row = [String; 12];

/// One platform as data.ny.gov publishes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Published {
    /// data.ny.gov's Station ID, which orders the rows.
    station_id: u64,
    /// The values of [`COLUMNS`], with data.ny.gov's own labels.
    row: Row,
}

impl Published {
    /// The platform's GTFS stop ID.
    fn stop_id(&self) -> &str {
        &self.row[STOP_ID]
    }
}

/// data.ny.gov's current stations data.
pub struct Source {
    /// The platforms, in data.ny.gov's order.
    platforms: Vec<Published>,
    /// Which version of the data this is, for the generated files' comments: when
    /// data.ny.gov last updated it, or failing that when it was downloaded.
    revision: String,
}

/// Reads data.ny.gov's stations data: the CSV file at `from` if given, otherwise the
/// current data, downloaded.
pub fn load(from: Option<&Path>) -> anyhow::Result<Source> {
    let today = Timestamp::now().strftime("%Y-%m-%d");
    let (bytes, revision) = if let Some(path) = from {
        let bytes =
            std::fs::read(path).with_context(|| format!("couldn't read {}", path.display()))?;
        (bytes, format!("a copy read {today}"))
    } else {
        println!("Downloading {URL}");
        let download = fetch(URL).with_context(|| format!("couldn't download {URL}"))?;
        let revision = match download.last_modified {
            Some(time) => format!("updated {} UTC", time.strftime("%Y-%m-%d %H:%M:%S")),
            None => format!("downloaded {today}"),
        };
        (download.body, revision)
    };
    let text = String::from_utf8(bytes).context("the stations data isn't UTF-8")?;
    let platforms = parse_published(&text).context("couldn't read the stations data")?;
    Ok(Source {
        platforms,
        revision,
    })
}

/// Reads data.ny.gov's stations CSV. Columns are found by name, and values trimmed.
/// An `ADA Notes` of `NaN`, which is how data.ny.gov writes a platform without notes,
/// becomes empty.
///
/// A value with a control character, a tab or line break included (Unicode's line and
/// paragraph separators too, which alerts read as line breaks), a bidi control or an
/// invisible character such as a zero-width space is an error, so nothing is written:
/// it has no place in station data, and `subway` would show it, as in its search
/// table's notes, where it could reorder the text around it, act on the terminal, or
/// make two names that look the same differ.
fn parse_published(csv: &str) -> anyhow::Result<Vec<Published>> {
    let mut reader = csv::Reader::from_reader(csv.as_bytes());
    let headers = reader.headers()?.clone();
    let index = |name: &str| {
        headers
            .iter()
            .position(|h| h.trim() == name)
            .with_context(|| format!("there's no {name:?} column"))
    };
    let station_id = index(STATION_ID)?;
    let columns = COLUMNS
        .iter()
        .map(|name| index(name))
        .collect::<anyhow::Result<Vec<usize>>>()?;

    let mut platforms = Vec::new();
    let mut seen = HashSet::new();
    for record in reader.records() {
        let record = record?;
        let field = |i: usize| record.get(i).unwrap_or_default().trim().to_owned();
        let mut row: Row = std::array::from_fn(|k| field(columns[k]));
        if row[ADA_NOTES] == NO_NOTES {
            row[ADA_NOTES].clear();
        }
        let stop_id = &row[STOP_ID];
        for (column, value) in COLUMNS.iter().zip(&row) {
            if value.contains(|c: char| {
                c.is_control() || is_line_break(c) || is_bidi_control(c) || is_invisible(c)
            }) {
                bail!(
                    "stop {stop_id:?}: {column} {value:?} has a control, line break, bidi or \
                     invisible character; nothing was written"
                );
            }
        }
        if stop_id.is_empty() {
            bail!("a row has no {:?}", COLUMNS[STOP_ID]);
        }
        if !seen.insert(stop_id.clone()) {
            bail!("stop {stop_id} is listed twice");
        }
        let id = field(station_id);
        let station_id = id
            .parse()
            .with_context(|| format!("stop {stop_id}: {STATION_ID} {id:?} isn't a number"))?;
        platforms.push(Published { station_id, row });
    }
    Ok(platforms)
}

/// Reads a station list: comment lines start with `#`, columns are found by name.
/// The accessibility columns are empty in a list written before they were added, so
/// that a refresh can add them.
pub fn parse_station_list(csv: &str) -> anyhow::Result<Vec<Row>> {
    let mut reader = csv::ReaderBuilder::new()
        .comment(Some(b'#'))
        .from_reader(csv.as_bytes());
    let headers = reader.headers()?.clone();
    let columns = COLUMNS
        .iter()
        .enumerate()
        .map(|(k, name)| match headers.iter().position(|h| h == *name) {
            Some(index) => Ok(Some(index)),
            None if k >= ADA => Ok(None),
            None => bail!("there's no {name:?} column"),
        })
        .collect::<anyhow::Result<Vec<Option<usize>>>>()?;
    reader
        .records()
        .map(|record| {
            let record = record?;
            Ok(std::array::from_fn(|k| {
                columns[k]
                    .and_then(|index| record.get(index))
                    .unwrap_or_default()
                    .trim()
                    .to_owned()
            }))
        })
        .collect()
}

/// Orders platforms by Station ID, numerically. Platforms that share one keep their
/// order in `current`, the station list as it is; any not in it come after, by stop
/// ID.
fn order(mut platforms: Vec<Published>, current: &[Row]) -> Vec<Published> {
    let position: HashMap<&str, usize> = current
        .iter()
        .enumerate()
        .map(|(i, row)| (row[STOP_ID].as_str(), i))
        .collect();
    let rank = |p: &Published| position.get(p.stop_id()).copied().unwrap_or(usize::MAX);
    platforms.sort_by(|a, b| {
        a.station_id
            .cmp(&b.station_id)
            .then_with(|| rank(a).cmp(&rank(b)))
            .then_with(|| a.stop_id().cmp(b.stop_id()))
    });
    platforms
}

/// The station list built from data.ny.gov's platforms and the label table.
#[derive(Debug)]
pub struct Merged {
    /// The rows, in the platforms' order.
    pub rows: Vec<Row>,
    /// Stop IDs the label table doesn't list, in row order. They have data.ny.gov's
    /// labels.
    pub uncovered: Vec<String>,
    /// Stop IDs the label table lists but data.ny.gov doesn't.
    pub gone: Vec<String>,
}

impl Merged {
    /// The uncovered and gone stops, as warnings for a person to act on.
    pub fn coverage_warnings(&self) -> Vec<String> {
        let mut warnings = Vec::new();
        for row in &self.rows {
            if self.uncovered.contains(&row[STOP_ID]) {
                warnings.push(format!(
                    "stop {:?} ({:?}) isn't in {LABEL_TABLE}; used data.ny.gov's labels {:?} \
                     and {:?}",
                    row[STOP_ID], row[STOP_NAME], row[NORTH], row[SOUTH]
                ));
            }
        }
        for stop_id in &self.gone {
            warnings.push(format!(
                "{LABEL_TABLE} lists stop {stop_id}, which data.ny.gov no longer has"
            ));
        }
        warnings
    }

    /// Accessibility data worth a person's look, as warnings:
    ///
    /// - values outside data.ny.gov's data dictionary (see [`COLUMNS`]), which `subway`
    ///   reads as unknown;
    /// - `ADA` values that disagree with the direction columns: 1 (fully accessible)
    ///   without both directions 1, 0 (not accessible) with a direction 1, or 2
    ///   (partly accessible) with both directions or neither 1, which says nothing of
    ///   which way. `subway` goes by `ADA`;
    /// - notes longer than [`MAX_NOTES`] characters.
    pub fn accessibility_warnings(&self) -> Vec<String> {
        let mut warnings = Vec::new();
        for row in &self.rows {
            let stop = format!("stop {:?} ({:?})", row[STOP_ID], row[STOP_NAME]);
            let mut valid = true;
            for (column, allowed, listed) in [
                (ADA, &["0", "1", "2"][..], "0, 1 or 2"),
                (ADA + 1, &["0", "1"], "0 or 1"),
                (ADA + 2, &["0", "1"], "0 or 1"),
            ] {
                let value = &row[column];
                if !allowed.contains(&value.as_str()) {
                    valid = false;
                    warnings.push(format!(
                        "{stop} has {} {value:?}, which isn't {listed}; subway reads it as \
                         unknown",
                        COLUMNS[column],
                    ));
                }
            }
            let (ada, north, south) = (&row[ADA], &row[ADA + 1], &row[ADA + 2]);
            let agree = match ada.as_str() {
                "1" => north == "1" && south == "1",
                "0" => north == "0" && south == "0",
                _ => north != south,
            };
            if valid && !agree {
                warnings.push(format!(
                    "{stop} has ADA {ada:?} but ADA Northbound {north:?} and ADA Southbound \
                     {south:?}, which disagree; subway goes by ADA"
                ));
            }
            let notes = row[ADA_NOTES].chars().count();
            if notes > MAX_NOTES {
                warnings.push(format!(
                    "{stop} has ADA Notes {notes} characters long, over {MAX_NOTES}: {:?}",
                    row[ADA_NOTES]
                ));
            }
        }
        warnings
    }
}

/// Builds the station list's rows: data.ny.gov's values, with each platform's labels
/// from `labels`, or data.ny.gov's if `labels` doesn't list it. Labels are cleaned
/// either way, so `Last Stop` becomes empty (STN-9).
fn merge(platforms: &[Published], labels: &LabelTable) -> Merged {
    let mut uncovered = Vec::new();
    let rows = platforms
        .iter()
        .map(|platform| {
            let mut row = platform.row.clone();
            let listed = labels.get(platform.stop_id());
            if listed.is_none() {
                uncovered.push(platform.stop_id().to_owned());
            }
            let (north, south) = listed.map_or((&row[NORTH], &row[SOUTH]), |listed| {
                (&listed.north, &listed.south)
            });
            (row[NORTH], row[SOUTH]) =
                (clean_label(north).to_owned(), clean_label(south).to_owned());
            row
        })
        .collect();
    let listed: HashSet<&str> = platforms.iter().map(Published::stop_id).collect();
    let gone = labels
        .keys()
        .filter(|stop_id| !listed.contains(stop_id.as_str()))
        .cloned()
        .collect();
    Merged {
        rows,
        uncovered,
        gone,
    }
}

/// data.ny.gov's labels as published, by stop ID.
fn published_labels(platforms: &[Published]) -> LabelTable {
    platforms
        .iter()
        .map(|p| {
            let labels = Labels {
                north: p.row[NORTH].clone(),
                south: p.row[SOUTH].clone(),
            };
            (p.stop_id().to_owned(), labels)
        })
        .collect()
}

/// The comment lines that start a generated file: what it holds, its source and the
/// source's `revision`.
fn comments(what: &str, revision: &str) -> String {
    format!(
        "# {what}\n\
         # {DATASET}, {revision}.\n\
         # Generated by `cargo xtask refresh-data`; don't edit by hand.\n"
    )
}

/// The text of the station list: comments, then CSV with a header row.
fn render_station_list(rows: &[Row], revision: &str) -> anyhow::Result<String> {
    let mut writer = csv::WriterBuilder::new()
        .terminator(csv::Terminator::Any(b'\n'))
        .from_writer(Vec::new());
    writer.write_record(COLUMNS)?;
    for row in rows {
        // subway's own reader takes a line at a time, and skips lines starting with #.
        if row.iter().any(|value| value.contains(['\n', '\r'])) || row[0].starts_with('#') {
            bail!(
                "{STATION_LIST}: can't store stop {}'s row {row:?}",
                row[STOP_ID]
            );
        }
        writer.write_record(row)?;
    }
    let csv = String::from_utf8(writer.into_inner()?)?;
    let what =
        format!("Subway stations, one row per platform, with direction labels from {LABEL_TABLE}.");
    Ok(comments(&what, revision) + &csv)
}

/// The text of a direction label file: comments, a header row, then a line per stop,
/// sorted by stop ID. [`parse_label_table`] reads it.
fn render_labels(labels: &LabelTable, what: &str, revision: &str) -> anyhow::Result<String> {
    let mut out = comments(what, revision);
    writeln!(out, "{}", LABEL_TABLE_COLUMNS.join("\t"))?;
    for (stop_id, Labels { north, south }) in labels {
        if [stop_id, north, south]
            .iter()
            .any(|text| text.contains(['\t', '\n', '\r']))
        {
            bail!("{UPSTREAM_LABELS}: can't store stop {stop_id}'s labels");
        }
        writeln!(out, "{stop_id}\t{north}\t{south}")?;
    }
    Ok(out)
}

/// A label table as a [`Table`] of stop ID → `north<TAB>south`, for
/// [`summarize_changes`].
fn label_lines(labels: &LabelTable) -> Table {
    labels
        .iter()
        .map(|(stop_id, l)| (stop_id.clone(), format!("{}\t{}", l.north, l.south)))
        .collect()
}

/// How a station list changed, platform by platform.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    /// How many platforms the old list has.
    pub old_count: usize,
    /// How many platforms the new list has.
    pub new_count: usize,
    /// Stop IDs only in the new list.
    added: Vec<String>,
    /// Stop IDs only in the old list.
    removed: Vec<String>,
    /// How many platforms in both lists have a value that changed.
    changed: usize,
    /// Column name → each change in it, as `stop: "old" → "new"`.
    by_column: BTreeMap<&'static str, Vec<String>>,
    /// Where the platforms in both lists first come in a different order.
    reordered: Option<String>,
}

/// Compares two station lists in the `columns` given (positions in [`COLUMNS`]), and
/// the order of the platforms in both.
pub fn compare(old: &[Row], new: &[Row], columns: &[usize]) -> Comparison {
    let old_by_stop: HashMap<&str, &Row> = old.iter().map(|r| (r[STOP_ID].as_str(), r)).collect();
    let new_by_stop: HashMap<&str, &Row> = new.iter().map(|r| (r[STOP_ID].as_str(), r)).collect();
    let mut comparison = Comparison {
        old_count: old.len(),
        new_count: new.len(),
        ..Comparison::default()
    };
    for row in new {
        if !old_by_stop.contains_key(row[STOP_ID].as_str()) {
            comparison.added.push(row[STOP_ID].clone());
        }
    }
    for before in old {
        let stop_id = before[STOP_ID].as_str();
        let Some(after) = new_by_stop.get(stop_id) else {
            comparison.removed.push(stop_id.to_owned());
            continue;
        };
        let mut changed = false;
        for &column in columns {
            let (a, b) = (&before[column], &after[column]);
            if a != b {
                changed = true;
                comparison
                    .by_column
                    .entry(COLUMNS[column])
                    .or_default()
                    .push(format!("{stop_id}: {a:?} → {b:?}"));
            }
        }
        comparison.changed += usize::from(changed);
    }
    let in_both = |rows: &[Row], other: &HashMap<&str, &Row>| -> Vec<String> {
        rows.iter()
            .map(|r| r[STOP_ID].clone())
            .filter(|id| other.contains_key(id.as_str()))
            .collect()
    };
    let (old_order, new_order) = (in_both(old, &new_by_stop), in_both(new, &old_by_stop));
    comparison.reordered = old_order
        .iter()
        .zip(&new_order)
        .position(|(a, b)| a != b)
        .map(|i| {
            format!(
                "stop {} now comes where stop {} was (row {} of those in both)",
                new_order[i],
                old_order[i],
                i + 1
            )
        });
    comparison
}

impl Comparison {
    /// Whether the lists agree.
    pub fn is_unchanged(&self) -> bool {
        self.added.is_empty()
            && self.removed.is_empty()
            && self.changed == 0
            && self.reordered.is_none()
    }

    /// A one-line summary of the counts.
    pub fn headline(&self) -> String {
        format!(
            "{} platforms (was {}): {}",
            self.new_count,
            self.old_count,
            self.counts()
        )
    }

    /// The numbers of added, removed and changed platforms, and whether the order
    /// changed.
    pub fn counts(&self) -> String {
        format!(
            "{} added, {} removed, {} changed, {}",
            self.added.len(),
            self.removed.len(),
            self.changed,
            if self.reordered.is_some() {
                "order changed"
            } else {
                "same order"
            },
        )
    }

    /// The changes, one per line, listing at most `examples` of each kind.
    pub fn details(&self, examples: usize) -> String {
        let list = |ids: &[String]| {
            let mut text = ids
                .iter()
                .take(examples)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            if ids.len() > examples {
                let _ = write!(text, ", … and {} more", ids.len() - examples);
            }
            text
        };
        let mut out = String::new();
        if !self.added.is_empty() {
            let _ = writeln!(out, "Added: {}", list(&self.added));
        }
        if !self.removed.is_empty() {
            let _ = writeln!(out, "Removed: {}", list(&self.removed));
        }
        if let Some(reordered) = &self.reordered {
            let _ = writeln!(out, "Order: {reordered}");
        }
        for (column, changes) in &self.by_column {
            let _ = writeln!(out, "{column}: {} platforms", changes.len());
            for change in changes.iter().take(examples) {
                let _ = writeln!(out, "  {change}");
            }
            if changes.len() > examples {
                let _ = writeln!(out, "  … and {} more", changes.len() - examples);
            }
        }
        out
    }
}

/// The station files as a refresh would write them, next to the bundled copies.
pub struct Refresh {
    /// The station list as it is.
    pub current: Vec<Row>,
    /// The station list built from data.ny.gov and the label table.
    pub merged: Merged,
    /// data.ny.gov's labels now, as published.
    pub published: LabelTable,
    /// The bundled snapshot of data.ny.gov's labels; empty if there's none yet.
    pub snapshot: LabelTable,
    /// Which version of data.ny.gov's data this is.
    revision: String,
}

/// Builds the station files from `source`, reading the label table and the bundled
/// files under `root` to merge and compare. Nothing is written.
pub fn refresh(source: Source, root: &Path) -> anyhow::Result<Refresh> {
    let read = |path: &str, required: bool| -> anyhow::Result<Option<String>> {
        let full = root.join(path);
        match std::fs::read_to_string(&full) {
            Ok(text) => Ok(Some(text)),
            Err(error) if !required && error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).with_context(|| format!("couldn't read {}", full.display())),
        }
    };
    let labels = read(LABEL_TABLE, true)?.unwrap_or_default();
    let labels = parse_label_table(&labels).context(LABEL_TABLE)?;
    let current = match read(STATION_LIST, false)? {
        Some(text) => parse_station_list(&text).context(STATION_LIST)?,
        None => Vec::new(),
    };
    let snapshot = match read(UPSTREAM_LABELS, false)? {
        Some(text) => parse_label_table(&text).context(UPSTREAM_LABELS)?,
        None => LabelTable::new(),
    };
    let platforms = order(source.platforms, &current);
    Ok(Refresh {
        merged: merge(&platforms, &labels),
        published: published_labels(&platforms),
        current,
        snapshot,
        revision: source.revision,
    })
}

impl Refresh {
    /// Writes the station list and the snapshot of data.ny.gov's labels under `root`.
    pub fn write(&self, root: &Path) -> anyhow::Result<()> {
        let files = [
            (
                STATION_LIST,
                render_station_list(&self.merged.rows, &self.revision)?,
            ),
            (
                UPSTREAM_LABELS,
                render_labels(
                    &self.published,
                    "data.ny.gov's direction labels, as published, for `cargo xtask live-check`.",
                    &self.revision,
                )?,
            ),
        ];
        for (path, text) in files {
            let path = root.join(path);
            std::fs::write(&path, text)
                .with_context(|| format!("couldn't write {}", path.display()))?;
        }
        Ok(())
    }

    /// How data.ny.gov's columns (not the labels) differ between the station list and
    /// the current one.
    pub fn data_changes(&self) -> Comparison {
        compare(&self.current, &self.merged.rows, &DATA_COLUMNS)
    }

    /// Whether data.ny.gov's labels differ from the snapshot.
    pub fn labels_changed(&self) -> bool {
        self.published != self.snapshot
    }

    /// How data.ny.gov's labels differ from the snapshot, as [`summarize_changes`]
    /// writes it.
    pub fn label_changes(&self) -> String {
        summarize_changes(
            UPSTREAM_LABELS,
            &label_lines(&self.snapshot),
            &label_lines(&self.published),
        )
    }

    /// A summary of what a refresh changes, listing at most `examples` of each kind.
    pub fn summary(&self, examples: usize) -> String {
        let all: Vec<usize> = (0..COLUMNS.len()).collect();
        let list = compare(&self.current, &self.merged.rows, &all);
        let mut out = format!("{STATION_LIST}: {}\n", list.headline());
        for line in list.details(examples).lines() {
            let _ = writeln!(out, "  {line}");
        }
        out.push_str(&self.label_changes());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// data.ny.gov's header, with columns in its order, but for its coordinates.
    const HEADER: &str = "GTFS Stop ID,Station ID,Complex ID,Division,Line,Stop Name,Borough,\
                          CBD,Daytime Routes,Structure,North Direction Label,\
                          South Direction Label,ADA,ADA Northbound,ADA Southbound,ADA Notes\n";

    /// Platforms from data.ny.gov's CSV with [`HEADER`] and these lines.
    fn published(lines: &str) -> Vec<Published> {
        parse_published(&format!("{HEADER}{lines}")).unwrap()
    }

    /// A label table with these lines after its header.
    fn labels(lines: &str) -> LabelTable {
        parse_label_table(&format!("stop_id\tnorth_label\tsouth_label\n{lines}")).unwrap()
    }

    /// The stop IDs of some platforms, in order.
    fn stop_ids(platforms: &[Published]) -> Vec<&str> {
        platforms.iter().map(Published::stop_id).collect()
    }

    /// DATA-2: data.ny.gov's columns are found by name and trimmed, the accessibility
    /// columns included; other columns are dropped. `NaN` notes are no notes.
    #[test]
    fn reads_published_columns() {
        let platforms = published(
            "R01,1,1,BMT,Astoria,Astoria-Ditmars Blvd,Q,false,N W ,Elevated,Last Stop,Manhattan,\
             0,0,0,NaN\n\
             L20,130,130,BMT,Canarsie,Wilson Av,Bk,false,L,Subway,Manhattan,Outbound,2,1,0,\
             Manhattan-bound only \n",
        );
        assert_eq!(
            platforms,
            [
                Published {
                    station_id: 1,
                    row: [
                        "1",
                        "R01",
                        "Astoria",
                        "Astoria-Ditmars Blvd",
                        "Q",
                        "N W",
                        "Last Stop",
                        "Manhattan",
                        "0",
                        "0",
                        "0",
                        "",
                    ]
                    .map(String::from),
                },
                Published {
                    station_id: 130,
                    row: [
                        "130",
                        "L20",
                        "Canarsie",
                        "Wilson Av",
                        "Bk",
                        "L",
                        "Manhattan",
                        "Outbound",
                        "2",
                        "1",
                        "0",
                        "Manhattan-bound only",
                    ]
                    .map(String::from),
                },
            ]
        );
    }

    /// DATA-2: data that can't be read is an error that says why.
    #[test]
    fn published_errors() {
        let error = |csv: &str| parse_published(csv).unwrap_err().to_string();
        assert_eq!(
            error(&HEADER.replace("Daytime Routes", "Routes")),
            "there's no \"Daytime Routes\" column"
        );
        assert_eq!(
            error(&HEADER.replace("ADA Southbound", "ADA SB")),
            "there's no \"ADA Southbound\" column"
        );
        assert_eq!(
            error(&format!(
                "{HEADER}R01,x,1,BMT,A,B,Q,false,N,E,,,0,0,0,NaN\n"
            )),
            "stop R01: Station ID \"x\" isn't a number"
        );
        assert_eq!(
            error(&format!(
                "{HEADER}R01,1,1,BMT,A,B,Q,false,N,E,,,0,0,0,NaN\nR01,2,1,BMT,A,B,Q,false,N,E,,,0,0,0,NaN\n"
            )),
            "stop R01 is listed twice"
        );
    }

    /// STN-1: rows are ordered by Station ID as a number, not as text.
    #[test]
    fn ordered_by_station_id() {
        let platforms = published(
            "A,10,1,X,L,A St,M,false,A,S,,,0,0,0,NaN\n\
             B,9,1,X,L,B St,M,false,A,S,,,0,0,0,NaN\n\
             C,100,1,X,L,C St,M,false,A,S,,,0,0,0,NaN\n",
        );
        assert_eq!(stop_ids(&order(platforms, &[])), ["B", "A", "C"]);
    }

    /// STN-1: platforms that share a Station ID keep their order in the current file,
    /// whatever data.ny.gov's order; a new one goes after them, by stop ID.
    #[test]
    fn station_id_ties_keep_current_order() {
        let platforms = published(
            "718,461,461,IRT,Flushing,Queensboro Plaza,Q,false,7,E,,,0,0,0,NaN\n\
             N99,461,461,BMT,Astoria,Queensboro Plaza,Q,false,N,E,,,0,0,0,NaN\n\
             M99,461,461,BMT,Astoria,Queensboro Plaza,Q,false,N,E,,,0,0,0,NaN\n\
             R09,461,461,BMT,Astoria,Queensboro Plaza,Q,false,N W,E,,,0,0,0,NaN\n",
        );
        let current: Vec<Row> = ["R09", "718"]
            .into_iter()
            .map(|id| {
                std::array::from_fn(|k| {
                    if k == STOP_ID {
                        id.to_owned()
                    } else {
                        String::new()
                    }
                })
            })
            .collect();
        assert_eq!(
            stop_ids(&order(platforms, &current)),
            ["R09", "718", "M99", "N99"]
        );
    }

    /// STN-1, STN-9, DATA-2: labels come from the label table, cleaned; a platform it
    /// doesn't list gets data.ny.gov's labels with `Last Stop` blanked, and is
    /// reported, as is a table entry for a stop data.ny.gov doesn't have.
    #[test]
    fn merges_labels() {
        let platforms = published(
            "L08,120,120,BMT,Canarsie,Bedford Av,Bk,false,L,Subway,Inbound,Outbound,0,0,0,NaN\n\
             726,471,471,IRT,Flushing,34 St-Hudson Yards,M,false,7,Subway,Last Stop,Queens,0,0,0,NaN\n\
             X01,500,500,BMT,New,New St,Bk,false,L,Subway,Last Stop,Outbound,0,0,0,NaN\n",
        );
        let table = labels(
            "L08\tManhattan\tCanarsie - Rockaway Parkway\n\
             726\tQueens\tlast stop\n\
             Z99\tGone\t\n",
        );
        let merged = merge(&platforms, &table);
        let row_labels: Vec<(&str, &str)> = merged
            .rows
            .iter()
            .map(|r| (r[NORTH].as_str(), r[SOUTH].as_str()))
            .collect();
        assert_eq!(
            row_labels,
            [
                ("Manhattan", "Canarsie - Rockaway Parkway"),
                ("Queens", ""),
                ("", "Outbound"),
            ]
        );
        assert_eq!(merged.uncovered, ["X01"]);
        assert_eq!(merged.gone, ["Z99"]);
        assert_eq!(
            merged.coverage_warnings(),
            [
                "stop \"X01\" (\"New St\") isn't in data/direction-labels.tsv; used \
                 data.ny.gov's labels \"\" and \"Outbound\"",
                "data/direction-labels.tsv lists stop Z99, which data.ny.gov no longer has",
            ]
        );
    }

    /// DATA-2: the station list has comments naming its source, then STN-1's columns in
    /// the earlier file's order, then the accessibility columns, and reads back.
    #[test]
    fn station_list_file() {
        let platforms = published(
            "R01,1,1,BMT,Astoria,Astoria-Ditmars Blvd,Q,false,N W,Elevated,Last Stop,Manhattan,\
             2,0,1,\"Downtown, local only\"\n\
             101,293,293,IRT,\"Broadway, 7th Av\",Van Cortlandt Park-242 St,Bx,false,1,E,,,\
             1,1,1,NaN\n",
        );
        let merged = merge(&order(platforms, &[]), &labels("R01\t\tManhattan\n"));
        let text = render_station_list(&merged.rows, "updated 2026-12-09 05:17:47 UTC").unwrap();
        assert_eq!(
            text,
            "# Subway stations, one row per platform, with direction labels from \
             data/direction-labels.tsv.\n\
             # data.ny.gov dataset 39hk-dx4f (MTA Subway Stations), updated 2026-12-09 \
             05:17:47 UTC.\n\
             # Generated by `cargo xtask refresh-data`; don't edit by hand.\n\
             Complex ID,GTFS Stop ID,Line,Stop Name,Borough,Daytime Routes,\
             North Direction Label,South Direction Label,ADA,ADA Northbound,ADA Southbound,\
             ADA Notes\n\
             1,R01,Astoria,Astoria-Ditmars Blvd,Q,N W,,Manhattan,2,0,1,\"Downtown, local only\"\n\
             293,101,\"Broadway, 7th Av\",Van Cortlandt Park-242 St,Bx,1,,,1,1,1,\n"
        );
        assert_eq!(parse_station_list(&text).unwrap(), merged.rows);
    }

    /// DATA-2: a station list written before the accessibility columns were added
    /// reads with them empty, so that a refresh can add them; any other missing column
    /// is an error.
    #[test]
    fn station_list_without_accessibility() {
        let header = "Complex ID,GTFS Stop ID,Line,Stop Name,Borough,Daytime Routes,\
                      North Direction Label,South Direction Label\n";
        let rows = parse_station_list(&format!("{header}1,R01,Astoria,Ditmars,Q,N W,,Manhattan\n"))
            .unwrap();
        assert_eq!(
            rows,
            [[
                "1",
                "R01",
                "Astoria",
                "Ditmars",
                "Q",
                "N W",
                "",
                "Manhattan",
                "",
                "",
                "",
                ""
            ]
            .map(String::from)]
        );
        let error = parse_station_list(&header.replace("Line,", "")).unwrap_err();
        assert_eq!(error.to_string(), "there's no \"Line\" column");
    }

    /// DATA-2: accessibility values outside data.ny.gov's data dictionary are reported,
    /// and only that: they aren't also said to disagree.
    #[test]
    fn unexpected_accessibility_values() {
        let platforms = published(
            "A01,1,1,X,L,A St,M,false,A,S,,,1,1,1,NaN\n\
             B01,2,2,X,L,B St,M,false,A,S,,,3,1,,NaN\n\
             C01,3,3,X,L,C St,M,false,A,S,,,2,x,1,NaN\n\
             D01,4,4,X,L,D St,M,false,A,S,,,,1,1,NaN\n",
        );
        let merged = merge(&platforms, &labels(""));
        assert_eq!(
            merged.accessibility_warnings(),
            [
                "stop \"B01\" (\"B St\") has ADA \"3\", which isn't 0, 1 or 2; subway reads \
                 it as unknown",
                "stop \"B01\" (\"B St\") has ADA Southbound \"\", which isn't 0 or 1; subway \
                 reads it as unknown",
                "stop \"C01\" (\"C St\") has ADA Northbound \"x\", which isn't 0 or 1; subway \
                 reads it as unknown",
                "stop \"D01\" (\"D St\") has ADA \"\", which isn't 0, 1 or 2; subway reads it \
                 as unknown",
            ]
        );
    }

    /// DATA-2: an `ADA` value that disagrees with the direction columns is reported:
    /// fully accessible without both directions, not accessible with one, and partly
    /// accessible with both or neither. Those that agree aren't.
    #[test]
    fn contradictory_accessibility_values() {
        let platforms = published(
            "A01,1,1,X,L,A St,M,false,A,S,,,1,1,1,NaN\n\
             A02,2,2,X,L,B St,M,false,A,S,,,0,0,0,NaN\n\
             A03,3,3,X,L,C St,M,false,A,S,,,2,1,0,Uptown only\n\
             A04,4,4,X,L,D St,M,false,A,S,,,2,0,1,Downtown only\n\
             B01,5,5,X,L,E St,M,false,A,S,,,1,1,0,NaN\n\
             B02,6,6,X,L,F St,M,false,A,S,,,0,0,1,NaN\n\
             B03,7,7,X,L,G St,M,false,A,S,,,2,1,1,NaN\n\
             B04,8,8,X,L,H St,M,false,A,S,,,2,0,0,NaN\n",
        );
        let merged = merge(&platforms, &labels(""));
        let disagree = |stop: &str, name: &str, values: [&str; 3]| {
            format!(
                "stop {stop:?} ({name:?}) has ADA {:?} but ADA Northbound {:?} and ADA \
                 Southbound {:?}, which disagree; subway goes by ADA",
                values[0], values[1], values[2]
            )
        };
        assert_eq!(
            merged.accessibility_warnings(),
            [
                disagree("B01", "E St", ["1", "1", "0"]),
                disagree("B02", "F St", ["0", "0", "1"]),
                disagree("B03", "G St", ["2", "1", "1"]),
                disagree("B04", "H St", ["2", "0", "0"]),
            ]
        );
    }

    /// DATA-2: notes over [`MAX_NOTES`] characters are reported, those up to it aren't.
    #[test]
    fn long_notes() {
        let platforms = published(&format!(
            "A01,1,1,X,L,A St,M,false,A,S,,,2,1,0,{}\n\
             B01,2,2,X,L,B St,M,false,A,S,,,2,1,0,{}\n",
            "é".repeat(MAX_NOTES),
            "é".repeat(MAX_NOTES + 1),
        ));
        let merged = merge(&platforms, &labels(""));
        assert_eq!(
            merged.accessibility_warnings(),
            [format!(
                "stop \"B01\" (\"B St\") has ADA Notes 101 characters long, over 100: {:?}",
                "é".repeat(MAX_NOTES + 1)
            )]
        );
    }

    /// DATA-2: a value with a control, bidi or invisible character, or a line break,
    /// in any column, is an error that shows it escaped, so the refresh writes nothing.
    #[test]
    fn control_characters_are_refused() {
        let error = |row: &str| {
            parse_published(&format!("{HEADER}{row}\n"))
                .unwrap_err()
                .to_string()
        };
        let refused = "has a control, line break, bidi or invisible character; nothing was \
                       written";
        assert_eq!(
            error("A01,1,1,X,L,A St,M,false,A,S,,,2,1,0,Uptown\u{1b}[2J only"),
            format!("stop \"A01\": ADA Notes \"Uptown\\u{{1b}}[2J only\" {refused}")
        );
        assert_eq!(
            error("A01,1,1,X,L,A \u{202e}St,M,false,A,S,,,0,0,0,NaN"),
            format!("stop \"A01\": Stop Name \"A \\u{{202e}}St\" {refused}")
        );
        assert_eq!(
            error("A01,1,1,X,L,A St,M,false,A,S,,\"Down\ttown\",0,0,0,NaN"),
            format!("stop \"A01\": South Direction Label \"Down\\ttown\" {refused}")
        );
        assert_eq!(
            error("\"A\u{85}01\",1,1,X,L,A St,M,false,A,S,,,0,0,0,NaN"),
            format!("stop \"A\\u{{85}}01\": GTFS Stop ID \"A\\u{{85}}01\" {refused}")
        );
        // The invisible characters, and the line and paragraph separators, which
        // alerts read as line breaks.
        for c in [
            '\u{200e}', '\u{200f}', '\u{61c}', '\u{200b}', '\u{200c}', '\u{200d}', '\u{2060}',
            '\u{feff}', '\u{2061}', '\u{2062}', '\u{2063}', '\u{2064}', '\u{180e}', '\u{2028}',
            '\u{2029}',
        ] {
            let code = u32::from(c);
            assert_eq!(
                error(&format!("A01,1,1,X,L,A{c}St,M,false,A,S,,,0,0,0,NaN")),
                format!("stop \"A01\": Stop Name \"A\\u{{{code:x}}}St\" {refused}"),
                "{c:?}"
            );
            assert!(
                error(&format!(
                    "A01,1,1,X,L,A St,M,false,A,S,Up{c}town,,0,0,0,NaN"
                ))
                .starts_with("stop \"A01\": North Direction Label"),
                "{c:?}"
            );
        }
    }

    /// DATA-2: accents, other scripts and emoji are ordinary text, which station data
    /// keeps as it is.
    #[test]
    fn ordinary_text_is_kept() {
        let name = "Café Москва القطار 東京 🚇 👍🏽";
        let platforms = parse_published(&format!(
            "{HEADER}A01,1,1,X,L,{name},M,false,A,S,,,0,0,0,{name}\n"
        ))
        .unwrap();
        assert_eq!(platforms[0].row[STOP_NAME], name);
        assert_eq!(platforms[0].row[ADA_NOTES], name);
    }

    /// DATA-2: the snapshot of data.ny.gov's labels keeps them as published, sorted by
    /// stop ID, and reads back as a label table.
    #[test]
    fn upstream_labels_file() {
        let platforms = published(
            "R01,1,1,BMT,Astoria,Astoria-Ditmars Blvd,Q,false,N W,Elevated,Last Stop,Manhattan,0,0,0,NaN\n\
             101,293,293,IRT,Broadway,Van Cortlandt Park-242 St,Bx,false,1,E,Last Stop,Downtown,0,0,0,NaN\n",
        );
        let published = published_labels(&platforms);
        let text = render_labels(&published, "Labels.", "a copy read 2026-12-10").unwrap();
        assert_eq!(
            text,
            "# Labels.\n\
             # data.ny.gov dataset 39hk-dx4f (MTA Subway Stations), a copy read 2026-12-10.\n\
             # Generated by `cargo xtask refresh-data`; don't edit by hand.\n\
             stop_id\tnorth_label\tsouth_label\n\
             101\tLast Stop\tDowntown\n\
             R01\tLast Stop\tManhattan\n"
        );
        assert_eq!(parse_label_table(&text).unwrap(), published);
    }

    /// A station list row for tests: stop ID, name and routes, with the rest fixed.
    fn row(stop_id: &str, name: &str, routes: &str, north: &str) -> Row {
        [
            "1", stop_id, "Line", name, "M", routes, north, "Downtown", "0", "0", "0", "",
        ]
        .map(String::from)
    }

    /// DATA-2, DATA-3: a comparison counts added, removed and changed platforms, lists
    /// changes by column, and notices a change of order. Only the given columns count.
    #[test]
    fn comparison() {
        let old = [
            row("A", "A St", "1", "Up"),
            row("B", "B St", "1 2", "Up"),
            row("C", "C St", "1", "Up"),
        ];
        let new = [
            row("B", "B St", "2 1", "Uptown"),
            row("A", "A Street", "1", "Up"),
            row("D", "D St", "1", "Up"),
        ];
        let data = compare(&old, &new, &DATA_COLUMNS);
        assert_eq!(
            data.headline(),
            "3 platforms (was 3): 1 added, 1 removed, 2 changed, order changed"
        );
        assert_eq!(
            data.details(5),
            "Added: D\n\
             Removed: C\n\
             Order: stop B now comes where stop A was (row 1 of those in both)\n\
             Daytime Routes: 1 platforms\n  B: \"1 2\" → \"2 1\"\n\
             Stop Name: 1 platforms\n  A: \"A St\" → \"A Street\"\n"
        );
        assert!(!data.is_unchanged());

        // A change in accessibility counts.
        let mut accessible = old.clone();
        accessible[2][ADA..].clone_from_slice(&["2", "1", "0", "Uptown only"].map(String::from));
        let changes = compare(&old, &accessible, &DATA_COLUMNS);
        assert_eq!(
            changes.counts(),
            "0 added, 0 removed, 1 changed, same order"
        );
        assert_eq!(
            changes.details(5),
            "ADA: 1 platforms\n  C: \"0\" → \"2\"\n\
             ADA Northbound: 1 platforms\n  C: \"0\" → \"1\"\n\
             ADA Notes: 1 platforms\n  C: \"\" → \"Uptown only\"\n"
        );

        // A change in a column that isn't compared doesn't count.
        let mut relabeled = old.clone();
        relabeled[1][NORTH] = "Uptown".to_owned();
        assert!(compare(&old, &relabeled, &DATA_COLUMNS).is_unchanged());
        let all: Vec<usize> = (0..COLUMNS.len()).collect();
        assert_eq!(compare(&old, &relabeled, &all).changed, 1);
        assert!(compare(&old, &old, &all).is_unchanged());
    }

    /// The details list at most the number of examples asked for.
    #[test]
    fn comparison_details_are_capped() {
        let old: Vec<Row> = (0..8)
            .map(|i| row(&format!("S{i}"), "St", "1", "Up"))
            .collect();
        let new: Vec<Row> = (0..8)
            .map(|i| row(&format!("S{i}"), "St", "2", "Up"))
            .collect();
        let details = compare(&old, &new, &DATA_COLUMNS).details(5);
        assert_eq!(details.lines().count(), 1 + 5 + 1, "{details}");
        assert!(details.ends_with("  … and 3 more\n"), "{details}");
    }

    /// DATA-2: a refresh reads a local CSV with `--stations-from`, writes the station
    /// list and the snapshot, summarizes the changes, and leaves the label table alone.
    /// It adds the accessibility columns to a list written before they were added.
    #[test]
    fn refresh_writes_station_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        std::fs::create_dir(root.join("data")).unwrap();
        let table = "# Kept by hand.\nstop_id\tnorth_label\tsouth_label\nR01\t\tManhattan\n";
        std::fs::write(root.join(LABEL_TABLE), table).unwrap();
        std::fs::write(
            root.join(STATION_LIST),
            "Complex ID,GTFS Stop ID,Line,Stop Name,Borough,Daytime Routes,\
             North Direction Label,South Direction Label\n\
             1,R01,Astoria,Ditmars Blvd,Q,N W,,Manhattan\n",
        )
        .unwrap();
        let csv = root.join("download.csv");
        std::fs::write(
            &csv,
            format!(
                "{HEADER}R01,1,1,BMT,Astoria,Astoria-Ditmars Blvd,Q,false,N W,E,Last Stop,Manhattan,\
                 2,0,1,Downtown only\n"
            ),
        )
        .unwrap();

        let refresh = refresh(load(Some(&csv)).unwrap(), root).unwrap();
        refresh.write(root).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join(LABEL_TABLE)).unwrap(),
            table
        );
        let list = std::fs::read_to_string(root.join(STATION_LIST)).unwrap();
        assert!(
            list.ends_with(
                "\nComplex ID,GTFS Stop ID,Line,Stop Name,Borough,Daytime Routes,\
                 North Direction Label,South Direction Label,ADA,ADA Northbound,\
                 ADA Southbound,ADA Notes\n\
                 1,R01,Astoria,Astoria-Ditmars Blvd,Q,N W,,Manhattan,2,0,1,Downtown only\n"
            ),
            "{list}"
        );
        assert!(list.contains(", a copy read "), "{list}");
        let snapshot = std::fs::read_to_string(root.join(UPSTREAM_LABELS)).unwrap();
        assert!(
            snapshot.ends_with("\nR01\tLast Stop\tManhattan\n"),
            "{snapshot}"
        );
        assert_eq!(
            refresh.summary(10),
            "data/stations.csv: 1 platforms (was 1): 0 added, 0 removed, 1 changed, same order\n\
             \x20 ADA: 1 platforms\n\
             \x20   R01: \"\" → \"2\"\n\
             \x20 ADA Northbound: 1 platforms\n\
             \x20   R01: \"\" → \"0\"\n\
             \x20 ADA Notes: 1 platforms\n\
             \x20   R01: \"\" → \"Downtown only\"\n\
             \x20 ADA Southbound: 1 platforms\n\
             \x20   R01: \"\" → \"1\"\n\
             \x20 Stop Name: 1 platforms\n\
             \x20   R01: \"Ditmars Blvd\" → \"Astoria-Ditmars Blvd\"\n\
             data/station-labels-upstream.tsv: 1 entries (was 0): 1 added, 0 removed, 0 changed\n\
             \x20 + R01\tLast Stop\tManhattan\n"
        );

        // Refreshing again finds nothing to change.
        let again = super::refresh(load(Some(&csv)).unwrap(), root).unwrap();
        assert!(again.data_changes().is_unchanged());
        assert!(!again.labels_changed());
    }

    /// STN-1: the bundled station list reads, and its labels are the label table's, so
    /// a hand edit to the table hasn't been left without a refresh.
    #[test]
    fn bundled_station_list_matches_label_table() {
        let rows = parse_station_list(include_str!("../../data/stations.csv")).unwrap();
        let table = parse_label_table(include_str!("../../data/direction-labels.tsv")).unwrap();
        for row in &rows {
            let Some(listed) = table.get(&row[STOP_ID]) else {
                continue;
            };
            assert_eq!(
                (row[NORTH].as_str(), row[SOUTH].as_str()),
                (clean_label(&listed.north), clean_label(&listed.south)),
                "stop {}",
                row[STOP_ID]
            );
        }
        assert_eq!(rows.len(), 496);
    }
}
