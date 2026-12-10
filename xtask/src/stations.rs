//! The station list: how `cargo xtask refresh-data` builds `data/stations.csv`
//! (STN-1, DATA-2), and what `cargo xtask live-check` compares it with (DATA-3).
//!
//! The station list comes from two sources:
//!
//! - The MTA's "MTA Subway Stations" dataset on data.ny.gov, for everything but the
//!   direction labels: stop IDs, complexes, lines, names, boroughs and routes.
//! - `data/direction-labels.tsv`, a table kept by hand, for the labels. data.ny.gov's
//!   labels are mostly generic ("Uptown", "Outbound"), and backwards at 34 St-Hudson
//!   Yards; the table's match the platform signs. A platform the table doesn't list
//!   gets data.ny.gov's labels, and is reported. A refresh never writes the table.
//!
//! The station list keeps only the columns `subway` reads, with the names and in the
//! order of the earlier, web.mta.info file it replaces. Rows are ordered by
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

/// The station list's columns (STN-1), in the earlier file's order. data.ny.gov has
/// columns with the same names.
pub const COLUMNS: [&str; 8] = [
    "Complex ID",
    "GTFS Stop ID",
    "Line",
    "Stop Name",
    "Borough",
    "Daytime Routes",
    "North Direction Label",
    "South Direction Label",
];

/// The position of the stop ID in [`COLUMNS`].
const STOP_ID: usize = 1;

/// The position of the stop name in [`COLUMNS`].
const STOP_NAME: usize = 3;

/// The position of the north label in [`COLUMNS`].
const NORTH: usize = 6;

/// The position of the south label in [`COLUMNS`].
const SOUTH: usize = 7;

/// The positions in [`COLUMNS`] of the columns taken from data.ny.gov: all but the
/// labels.
pub const DATA_COLUMNS: [usize; 6] = [0, 1, 2, 3, 4, 5];

/// data.ny.gov's column that orders the rows.
const STATION_ID: &str = "Station ID";

/// One row of the station list: the values of [`COLUMNS`], in order.
pub type Row = [String; 8];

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
        let row: Row = std::array::from_fn(|k| field(columns[k]));
        let stop_id = &row[STOP_ID];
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
pub fn parse_station_list(csv: &str) -> anyhow::Result<Vec<Row>> {
    let mut reader = csv::ReaderBuilder::new()
        .comment(Some(b'#'))
        .from_reader(csv.as_bytes());
    let headers = reader.headers()?.clone();
    let columns = COLUMNS
        .iter()
        .map(|name| {
            headers
                .iter()
                .position(|h| h == *name)
                .with_context(|| format!("there's no {name:?} column"))
        })
        .collect::<anyhow::Result<Vec<usize>>>()?;
    reader
        .records()
        .map(|record| {
            let record = record?;
            Ok(std::array::from_fn(|k| {
                record.get(columns[k]).unwrap_or_default().trim().to_owned()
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
                    "stop {} ({}) isn't in {LABEL_TABLE}; used data.ny.gov's labels {:?} and \
                     {:?}",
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

    /// data.ny.gov's header, with columns in its order.
    const HEADER: &str = "GTFS Stop ID,Station ID,Complex ID,Division,Line,Stop Name,Borough,\
                          CBD,Daytime Routes,Structure,North Direction Label,\
                          South Direction Label\n";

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

    /// DATA-2: data.ny.gov's columns are found by name and trimmed; other columns are
    /// dropped.
    #[test]
    fn reads_published_columns() {
        let platforms = published(
            "R01,1,1,BMT,Astoria,Astoria-Ditmars Blvd,Q,false,N W ,Elevated,Last Stop,Manhattan\n",
        );
        assert_eq!(
            platforms,
            [Published {
                station_id: 1,
                row: [
                    "1",
                    "R01",
                    "Astoria",
                    "Astoria-Ditmars Blvd",
                    "Q",
                    "N W",
                    "Last Stop",
                    "Manhattan"
                ]
                .map(String::from),
            }]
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
            error(&format!("{HEADER}R01,x,1,BMT,A,B,Q,false,N,E,,\n")),
            "stop R01: Station ID \"x\" isn't a number"
        );
        assert_eq!(
            error(&format!(
                "{HEADER}R01,1,1,BMT,A,B,Q,false,N,E,,\nR01,2,1,BMT,A,B,Q,false,N,E,,\n"
            )),
            "stop R01 is listed twice"
        );
    }

    /// STN-1: rows are ordered by Station ID as a number, not as text.
    #[test]
    fn ordered_by_station_id() {
        let platforms = published(
            "A,10,1,X,L,A St,M,false,A,S,,\n\
             B,9,1,X,L,B St,M,false,A,S,,\n\
             C,100,1,X,L,C St,M,false,A,S,,\n",
        );
        assert_eq!(stop_ids(&order(platforms, &[])), ["B", "A", "C"]);
    }

    /// STN-1: platforms that share a Station ID keep their order in the current file,
    /// whatever data.ny.gov's order; a new one goes after them, by stop ID.
    #[test]
    fn station_id_ties_keep_current_order() {
        let platforms = published(
            "718,461,461,IRT,Flushing,Queensboro Plaza,Q,false,7,E,,\n\
             N99,461,461,BMT,Astoria,Queensboro Plaza,Q,false,N,E,,\n\
             M99,461,461,BMT,Astoria,Queensboro Plaza,Q,false,N,E,,\n\
             R09,461,461,BMT,Astoria,Queensboro Plaza,Q,false,N W,E,,\n",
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
            "L08,120,120,BMT,Canarsie,Bedford Av,Bk,false,L,Subway,Inbound,Outbound\n\
             726,471,471,IRT,Flushing,34 St-Hudson Yards,M,false,7,Subway,Last Stop,Queens\n\
             X01,500,500,BMT,New,New St,Bk,false,L,Subway,Last Stop,Outbound\n",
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
                "stop X01 (New St) isn't in data/direction-labels.tsv; used data.ny.gov's \
                 labels \"\" and \"Outbound\"",
                "data/direction-labels.tsv lists stop Z99, which data.ny.gov no longer has",
            ]
        );
    }

    /// DATA-2: the station list has comments naming its source, then STN-1's columns in
    /// the earlier file's order, and reads back.
    #[test]
    fn station_list_file() {
        let platforms = published(
            "R01,1,1,BMT,Astoria,Astoria-Ditmars Blvd,Q,false,N W,Elevated,Last Stop,Manhattan\n\
             101,293,293,IRT,\"Broadway, 7th Av\",Van Cortlandt Park-242 St,Bx,false,1,E,,\n",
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
             North Direction Label,South Direction Label\n\
             1,R01,Astoria,Astoria-Ditmars Blvd,Q,N W,,Manhattan\n\
             293,101,\"Broadway, 7th Av\",Van Cortlandt Park-242 St,Bx,1,,\n"
        );
        assert_eq!(parse_station_list(&text).unwrap(), merged.rows);
    }

    /// DATA-2: the snapshot of data.ny.gov's labels keeps them as published, sorted by
    /// stop ID, and reads back as a label table.
    #[test]
    fn upstream_labels_file() {
        let platforms = published(
            "R01,1,1,BMT,Astoria,Astoria-Ditmars Blvd,Q,false,N W,Elevated,Last Stop,Manhattan\n\
             101,293,293,IRT,Broadway,Van Cortlandt Park-242 St,Bx,false,1,E,Last Stop,Downtown\n",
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
        ["1", stop_id, "Line", name, "M", routes, north, "Downtown"].map(String::from)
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
                "{HEADER}R01,1,1,BMT,Astoria,Astoria-Ditmars Blvd,Q,false,N W,E,Last Stop,Manhattan\n"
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
            list.ends_with("\n1,R01,Astoria,Astoria-Ditmars Blvd,Q,N W,,Manhattan\n"),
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
