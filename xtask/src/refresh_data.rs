//! `cargo xtask refresh-data`: regenerates the bundled headsign and stop tables from the
//! MTA's static GTFS schedule, and the station list from data.ny.gov (DATA-1, DATA-2).
//! This module covers the schedule; [`crate::stations`] covers the station list.
//!
//! The realtime feeds say which route a train runs and where it stops, but not where
//! it's going. Two tables, built from the static schedule, fill that in (ARR-5):
//!
//! - `data/headsigns.tsv` maps a *shape ID* to the trip's headsign. A shape is a
//!   stopping pattern such as `1..S03R` (the 1 train, southbound, pattern 03R). Realtime
//!   trip IDs such as `000600_1..S03R` carry it after the first `_`, and in the static
//!   `trips.txt` it's the third `_`-separated piece of the trip ID.
//! - `data/stops.tsv` maps a GTFS stop ID to its name, for every stop including the
//!   directional platform stops (`101N`, `101S`) that realtime updates use. When a
//!   shape isn't in the headsign table, the name of the trip's last stop stands in.
//!
//! Both files are sorted, tab-separated tables with a short header, so a refresh shows
//! up as a readable diff.
//!
//! The source is the MTA's *regular* subway GTFS, not the *supplemented* one. The
//! supplemented feed adds the next week's service changes and is republished hourly, so
//! it would churn the tables with temporary shapes. It also gives some shapes two
//! headsigns, and against saved realtime feeds it matched no more trips than the regular
//! feed.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, bail};

use crate::http::download;
use crate::stations;

/// A key → value table, sorted by key.
pub type Table = BTreeMap<String, String>;

/// One of the generated files.
pub struct TableFile {
    /// Path from the repository root.
    pub path: &'static str,
    /// What the table maps, for the header comment.
    description: &'static str,
    /// Column names.
    columns: [&'static str; 2],
}

/// The headsign table.
const HEADSIGNS: TableFile = TableFile {
    path: "data/headsigns.tsv",
    description: "Headsign of each trip shape, from trips.txt",
    columns: ["shape_id", "trip_headsign"],
};

/// The stop table.
const STOPS: TableFile = TableFile {
    path: "data/stops.tsv",
    description: "Name of each stop, from stops.txt",
    columns: ["stop_id", "stop_name"],
};

/// The MTA's regular subway GTFS schedule. It's listed as "Regular GTFS" under "Static
/// GTFS data", "Subways", at <https://www.mta.info/developers>, and updated a few times a
/// year. No API key is needed.
const STATIC_GTFS_URL: &str = "https://rrgtfsfeeds.s3.amazonaws.com/gtfs_subway.zip";

/// How many added, removed or changed entries the summary lists by name.
const SUMMARY_EXAMPLES: usize = 10;

/// Runs the command: on the GTFS zip file at `from` and the stations CSV file at
/// `stations_from` if given, otherwise on the current data, downloaded.
///
/// Both sources are read before anything is written, so a failed download leaves every
/// file as it was.
pub fn run(from: Option<&Path>, stations_from: Option<&Path>) -> anyhow::Result<()> {
    let gtfs = load(from)?;
    let station_source = stations::load(stations_from)?;
    let root = repo_root();
    let refreshes = refresh(&gtfs)?;
    let station_refresh = stations::refresh(station_source, &root)?;
    for refresh in &refreshes {
        print!("{}", refresh.summary());
        let path = root.join(refresh.file.path);
        let text = render_table(refresh.file, &gtfs.feed_version, &refresh.new.table)?;
        std::fs::write(&path, text)
            .with_context(|| format!("couldn't write {}", path.display()))?;
    }
    print!("{}", station_refresh.summary(SUMMARY_EXAMPLES));
    station_refresh.write(&root)?;
    let warnings = refreshes
        .iter()
        .flat_map(|refresh| refresh.new.warnings.iter().cloned())
        .chain(station_refresh.merged.coverage_warnings())
        .chain(station_refresh.merged.accessibility_warnings());
    for warning in warnings {
        println!("warning: {warning}");
    }
    Ok(())
}

/// Reads the static GTFS schedule: the zip file at `from` if given, otherwise the
/// current one, downloaded.
pub fn load(from: Option<&Path>) -> anyhow::Result<StaticGtfs> {
    let zip = if let Some(path) = from {
        std::fs::read(path).with_context(|| format!("couldn't read {}", path.display()))?
    } else {
        println!("Downloading {STATIC_GTFS_URL}");
        download(STATIC_GTFS_URL).with_context(|| format!("couldn't download {STATIC_GTFS_URL}"))?
    };
    StaticGtfs::from_zip(&zip)
}

/// One table as a refresh would write it, next to the bundled copy.
pub struct Refresh {
    /// Which file it is.
    pub file: &'static TableFile,
    /// What the bundled file holds now; empty if there's no file yet.
    pub old: Table,
    /// The table built from the schedule.
    pub new: Built,
}

impl Refresh {
    /// A summary of the changes, as [`summarize_changes`] writes it.
    pub fn summary(&self) -> String {
        summarize_changes(self.file.path, &self.old, &self.new.table)
    }
}

/// Builds every table from `gtfs`, and reads the bundled copies to compare. Nothing is
/// written.
pub fn refresh(gtfs: &StaticGtfs) -> anyhow::Result<Vec<Refresh>> {
    let root = repo_root();
    let built = [
        (&HEADSIGNS, headsign_table(&gtfs.trips)?),
        (&STOPS, stop_table(&gtfs.stops)?),
    ];
    built
        .into_iter()
        .map(|(file, new)| {
            let path = root.join(file.path);
            let old = match std::fs::read_to_string(&path) {
                Ok(text) => parse_table(&text),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Table::new(),
                Err(error) => {
                    return Err(error).with_context(|| format!("couldn't read {}", path.display()));
                }
            };
            Ok(Refresh { file, old, new })
        })
        .collect()
}

/// The repository's root directory: the parent of this crate's.
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask is inside the repository")
        .to_owned()
}

/// The parts of a static GTFS zip that the tables come from.
pub struct StaticGtfs {
    /// `trips.txt`.
    trips: String,
    /// `stops.txt`.
    stops: String,
    /// `feed_version` from `feed_info.txt`, or empty if there's none.
    pub feed_version: String,
}

/// The most read from any one file in the GTFS zip. On 2026-12-09 the largest file read,
/// `trips.txt`, was 1.6 MB (the largest in the zip, `stop_times.txt`, which isn't
/// read, 37 MB). Compressed text can expand a thousandfold, so without a limit a broken
/// or hostile zip of a few megabytes could fill memory.
const MAX_ENTRY_BYTES: u64 = 64 * 1024 * 1024;

impl StaticGtfs {
    /// Reads the needed files from a GTFS zip archive.
    fn from_zip(zip: &[u8]) -> anyhow::Result<Self> {
        Self::from_zip_with_limit(zip, MAX_ENTRY_BYTES)
    }

    /// Reads the needed files from a GTFS zip archive, failing if any of them is
    /// over `limit` bytes.
    fn from_zip_with_limit(zip: &[u8], limit: u64) -> anyhow::Result<Self> {
        let mut archive =
            zip::ZipArchive::new(std::io::Cursor::new(zip)).context("not a zip file")?;
        let mut read = |name: &str| -> anyhow::Result<Option<String>> {
            let file = match archive.by_name(name) {
                Ok(file) => file,
                Err(zip::result::ZipError::FileNotFound) => return Ok(None),
                Err(error) => return Err(error).with_context(|| format!("couldn't read {name}")),
            };
            // One byte past the limit tells a file that's over it from one that's
            // exactly at it.
            let mut bytes = Vec::new();
            file.take(limit.saturating_add(1))
                .read_to_end(&mut bytes)
                .with_context(|| format!("couldn't read {name}"))?;
            if bytes.len() as u64 > limit {
                bail!("{name} in the zip is over {limit} bytes uncompressed, too big to be right");
            }
            let text = String::from_utf8(bytes)
                .with_context(|| format!("couldn't read {name}: it isn't UTF-8 text"))?;
            Ok(Some(text))
        };
        let trips = read("trips.txt")?.context("the zip has no trips.txt")?;
        let stops = read("stops.txt")?.context("the zip has no stops.txt")?;
        let feed_version = match read("feed_info.txt")? {
            Some(text) => records(&text)?
                .into_iter()
                .next()
                .and_then(|mut row| row.remove("feed_version"))
                .unwrap_or_default(),
            None => String::new(),
        };
        Ok(Self {
            trips,
            stops,
            feed_version,
        })
    }
}

/// The rows of a CSV file, each as column name → value.
fn records(csv: &str) -> anyhow::Result<Vec<BTreeMap<String, String>>> {
    // The csv crate skips a byte order mark at the start; GTFS files sometimes have one.
    let mut reader = csv::Reader::from_reader(csv.as_bytes());
    let headers = reader.headers()?.clone();
    reader
        .records()
        .map(|record| {
            let record = record?;
            Ok(headers
                .iter()
                .zip(record.iter())
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .collect())
        })
        .collect()
}

/// A table built from GTFS data, with anything worth a maintainer's attention.
pub struct Built {
    /// The table.
    pub table: Table,
    /// Problems in the data that didn't stop the table from being built.
    pub warnings: Vec<String>,
}

/// The value of a required column in a row.
fn column<'a>(row: &'a BTreeMap<String, String>, name: &str) -> anyhow::Result<&'a str> {
    row.get(name)
        .map(String::as_str)
        .with_context(|| format!("a row has no {name:?} column"))
}

/// Builds the shape → headsign table from `trips.txt`.
///
/// A shape is keyed by the third `_`-separated piece of the static trip ID, which is
/// what realtime trip IDs carry; the `shape_id` column is used only when the trip ID
/// has no such piece, and a disagreement between the two is reported. If one shape has
/// several headsigns, the most common one wins (ties go to the alphabetically first),
/// and the conflict is reported, since a board would then show the same headsign for
/// trains that go to different places.
fn headsign_table(trips_txt: &str) -> anyhow::Result<Built> {
    let mut counts: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    let mut warnings = Vec::new();
    let mut mismatched = BTreeMap::<(String, String), usize>::new();
    for row in records(trips_txt).context("couldn't parse trips.txt")? {
        let trip_id = column(&row, "trip_id")?;
        let explicit = row.get("shape_id").map_or("", String::as_str);
        let shape = match trip_id.split('_').nth(2) {
            Some(implicit) => {
                if !explicit.is_empty() && explicit != implicit {
                    *mismatched
                        .entry((implicit.to_owned(), explicit.to_owned()))
                        .or_default() += 1;
                }
                implicit
            }
            None if !explicit.is_empty() => explicit,
            None => {
                warnings.push(format!("trip {trip_id:?} has no shape; skipped"));
                continue;
            }
        };
        let headsign = column(&row, "trip_headsign")?;
        *counts
            .entry(shape.to_owned())
            .or_default()
            .entry(headsign.to_owned())
            .or_default() += 1;
    }
    for ((implicit, explicit), trips) in mismatched {
        warnings.push(format!(
            "shape {implicit:?} from the trip ID, but shape_id {explicit:?} ({trips} trips); \
             used {implicit:?}"
        ));
    }

    let mut table = Table::new();
    for (shape, headsigns) in counts {
        // Most trips first, then alphabetical, so the choice doesn't depend on row order.
        let mut ranked: Vec<(String, usize)> = headsigns.into_iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        if ranked.len() > 1 {
            let listed: Vec<String> = ranked
                .iter()
                .map(|(headsign, trips)| format!("{headsign:?} ({trips} trips)"))
                .collect();
            warnings.push(format!(
                "shape {shape:?} has several headsigns: {}; used {:?}",
                listed.join(", "),
                ranked[0].0
            ));
        }
        table.insert(shape, ranked.swap_remove(0).0);
    }
    Ok(Built { table, warnings })
}

/// Builds the stop ID → name table from `stops.txt`. A stop ID listed twice with
/// different names keeps the first and is reported.
fn stop_table(stops_txt: &str) -> anyhow::Result<Built> {
    let mut table = Table::new();
    let mut warnings = Vec::new();
    for row in records(stops_txt).context("couldn't parse stops.txt")? {
        let stop_id = column(&row, "stop_id")?;
        let name = column(&row, "stop_name")?;
        match table.get(stop_id) {
            Some(existing) if existing != name => warnings.push(format!(
                "stop {stop_id:?} is named both {existing:?} and {name:?}; used the first"
            )),
            Some(_) => {}
            None => {
                table.insert(stop_id.to_owned(), name.to_owned());
            }
        }
    }
    Ok(Built { table, warnings })
}

/// The text of a table file: comment lines, a header row, then one tab-separated row
/// per entry, sorted by key.
fn render_table(file: &TableFile, feed_version: &str, table: &Table) -> anyhow::Result<String> {
    let mut out = String::new();
    writeln!(out, "# {}.", file.description)?;
    writeln!(out, "# MTA static GTFS, feed_version {feed_version}.")?;
    writeln!(
        out,
        "# Generated by `cargo xtask refresh-data`; don't edit by hand."
    )?;
    writeln!(out, "{}\t{}", file.columns[0], file.columns[1])?;
    for (key, value) in table {
        for text in [key, value] {
            if text.is_empty() || text.contains(['\t', '\n', '\r']) {
                bail!(
                    "{}: can't store {text:?} in a tab-separated table",
                    file.path
                );
            }
        }
        writeln!(out, "{key}\t{value}")?;
    }
    Ok(out)
}

/// Reads a table file written by [`render_table`]: comment lines start with `#`, and
/// the first other line is the header row.
fn parse_table(text: &str) -> Table {
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .skip(1)
        .filter_map(|line| line.split_once('\t'))
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}

/// A summary of how a table changed: counts, then up to [`SUMMARY_EXAMPLES`] entries
/// of each kind of change.
pub fn summarize_changes(name: &str, old: &Table, new: &Table) -> String {
    let added: Vec<String> = new
        .iter()
        .filter(|(key, _)| !old.contains_key(*key))
        .map(|(key, value)| format!("+ {key}\t{value}"))
        .collect();
    let removed: Vec<String> = old
        .iter()
        .filter(|(key, _)| !new.contains_key(*key))
        .map(|(key, value)| format!("- {key}\t{value}"))
        .collect();
    let changed: Vec<String> = new
        .iter()
        .filter_map(|(key, value)| match old.get(key) {
            Some(before) if before != value => Some(format!("~ {key}\t{before} → {value}")),
            _ => None,
        })
        .collect();

    let mut out = format!(
        "{name}: {} entries (was {}): {} added, {} removed, {} changed\n",
        new.len(),
        old.len(),
        added.len(),
        removed.len(),
        changed.len()
    );
    for lines in [&added, &removed, &changed] {
        for line in lines.iter().take(SUMMARY_EXAMPLES) {
            out.push_str("  ");
            out.push_str(line);
            out.push('\n');
        }
        if lines.len() > SUMMARY_EXAMPLES {
            let _ = writeln!(out, "  … and {} more", lines.len() - SUMMARY_EXAMPLES);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A table from key-value pairs.
    fn table<const N: usize>(entries: [(&str, &str); N]) -> Table {
        entries
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect()
    }

    /// The header of the current trips.txt, with columns in its order.
    const TRIPS_HEADER: &str = "route_id,trip_id,service_id,trip_headsign,direction_id,shape_id\n";

    /// A zip archive holding `files`, uncompressed.
    fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
        use std::io::Write as _;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, text) in files {
            zip.start_file(*name, options).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    /// DATA-2: the files are read from the zip, each up to the limit; one over it
    /// fails, by name, rather than being read whole.
    #[test]
    fn zip_entry_limit() {
        let trips = format!("{TRIPS_HEADER}1,x_000600_1..S03R,S,South Ferry,1,1..S03R\n");
        let zip = zip_of(&[
            ("trips.txt", &trips),
            (
                "stops.txt",
                "stop_id,stop_name\n101,Van Cortlandt Park-242 St\n",
            ),
            ("feed_info.txt", "feed_version\nv1\n"),
        ]);
        let limit = trips.len() as u64;
        let gtfs = StaticGtfs::from_zip_with_limit(&zip, limit).unwrap();
        assert_eq!(gtfs.trips, trips);
        assert_eq!(gtfs.feed_version, "v1");
        let error = StaticGtfs::from_zip_with_limit(&zip, limit - 1)
            .err()
            .unwrap();
        assert!(
            error
                .to_string()
                .starts_with("trips.txt in the zip is over"),
            "{error}"
        );
    }

    /// DATA-2, ARR-5: shapes come from the trip ID, whatever the column order.
    #[test]
    fn headsigns_by_shape() {
        let trips = format!(
            "{TRIPS_HEADER}\
             1,AFA-Sunday-00_000600_1..S03R,Sunday,South Ferry,1,1..S03R\n\
             1,AFA-Sunday-00_002600_1..S03R,Sunday,South Ferry,1,1..S03R\n\
             L,AFA-Weekday-00_065150_L..N01R,Weekday,8 Av,0,\n"
        );
        let built = headsign_table(&trips).unwrap();
        assert_eq!(
            built.table,
            table([("1..S03R", "South Ferry"), ("L..N01R", "8 Av")])
        );
        assert_eq!(built.warnings, Vec::<String>::new());
    }

    /// DATA-2: a shape with several headsigns takes the most common, and is reported.
    #[test]
    fn headsign_conflicts_are_reported() {
        let trips = format!(
            "{TRIPS_HEADER}\
             E,S-1_1_E..N05R,S,Jamaica Center-Parsons/Archer,0,E..N05R\n\
             E,S-1_2_E..N05R,S,Jamaica Center-York College,0,E..N05R\n\
             E,S-1_3_E..N05R,S,Jamaica Center-York College,0,E..N05R\n\
             A,S-1_4_A..N,S,B,0,A..N\n\
             A,S-1_5_A..N,S,A,0,A..N\n"
        );
        let built = headsign_table(&trips).unwrap();
        assert_eq!(built.table["E..N05R"], "Jamaica Center-York College");
        assert_eq!(
            built.table["A..N"], "A",
            "a tie goes to the alphabetically first"
        );
        assert_eq!(built.warnings.len(), 2, "{:?}", built.warnings);
        assert!(
            built.warnings[1].contains("E..N05R"),
            "{:?}",
            built.warnings
        );
    }

    /// DATA-2: a `shape_id` column that disagrees with the trip ID is reported, and the
    /// trip ID wins, because realtime trip IDs carry the same piece.
    #[test]
    fn shape_id_mismatch_is_reported() {
        let trips = format!("{TRIPS_HEADER}1,S-1_000600_1..S03R,S,South Ferry,1,1..S99\n");
        let built = headsign_table(&trips).unwrap();
        assert_eq!(built.table, table([("1..S03R", "South Ferry")]));
        assert_eq!(built.warnings.len(), 1, "{:?}", built.warnings);
    }

    /// DATA-2: without a third trip ID piece, the `shape_id` column is used; without
    /// either, the trip is skipped and reported.
    #[test]
    fn shape_fallbacks() {
        let trips =
            format!("{TRIPS_HEADER}1,odd_trip,S,South Ferry,1,1..S03R\n1,odd,S,Nowhere,1,\n");
        let built = headsign_table(&trips).unwrap();
        assert_eq!(built.table, table([("1..S03R", "South Ferry")]));
        assert_eq!(built.warnings.len(), 1, "{:?}", built.warnings);
    }

    /// DATA-2: every stop is kept, platforms included, and a byte order mark is
    /// ignored.
    #[test]
    fn stops() {
        let stops = "\u{feff}stop_id,stop_name,stop_lat,stop_lon,location_type,parent_station\n\
                     101,Van Cortlandt Park-242 St,40.88,-73.89,1,\n\
                     101N,Van Cortlandt Park-242 St,40.88,-73.89,,101\n\
                     101S,Van Cortlandt Park-242 St,40.88,-73.89,,101\n";
        let built = stop_table(stops).unwrap();
        assert_eq!(built.table.len(), 3);
        assert_eq!(built.table["101N"], "Van Cortlandt Park-242 St");
        assert_eq!(built.warnings, Vec::<String>::new());
    }

    /// DATA-2: a stop listed twice with different names keeps the first.
    #[test]
    fn stop_conflicts_are_reported() {
        let stops = "stop_id,stop_name\nA,First\nA,Second\nA,First\n";
        let built = stop_table(stops).unwrap();
        assert_eq!(built.table, table([("A", "First")]));
        assert_eq!(built.warnings.len(), 1, "{:?}", built.warnings);
    }

    /// The file format: comments, a header, sorted rows; and it reads back.
    #[test]
    fn table_file_round_trip() {
        let entries = table([("b", "Two"), ("a", "One, with a comma")]);
        let text = render_table(&STOPS, "v1", &entries).unwrap();
        assert_eq!(
            text,
            "# Name of each stop, from stops.txt.\n\
             # MTA static GTFS, feed_version v1.\n\
             # Generated by `cargo xtask refresh-data`; don't edit by hand.\n\
             stop_id\tstop_name\n\
             a\tOne, with a comma\n\
             b\tTwo\n"
        );
        assert_eq!(parse_table(&text), entries);
    }

    /// Text that can't be stored in a tab-separated table is an error, not a corrupt
    /// file.
    #[test]
    fn unstorable_text() {
        for (key, value) in [("a", "tab\there"), ("a", "line\nbreak"), ("", "empty key")] {
            assert!(render_table(&STOPS, "v1", &table([(key, value)])).is_err());
        }
    }

    /// The summary counts and lists changes.
    #[test]
    fn summary() {
        let old = table([("a", "1"), ("b", "2"), ("c", "3")]);
        let new = table([("a", "1"), ("b", "two"), ("d", "4")]);
        assert_eq!(
            summarize_changes("t", &old, &new),
            "t: 3 entries (was 3): 1 added, 1 removed, 1 changed\n\
             \x20 + d\t4\n\
             \x20 - c\t3\n\
             \x20 ~ b\t2 → two\n"
        );
    }

    /// The summary lists at most ten entries of each kind.
    #[test]
    fn summary_is_capped() {
        let new: Table = (0..25)
            .map(|i| (format!("{i:02}"), "x".to_owned()))
            .collect();
        let summary = summarize_changes("t", &Table::new(), &new);
        assert_eq!(summary.lines().count(), 1 + SUMMARY_EXAMPLES + 1);
        assert!(summary.ends_with("  … and 15 more\n"), "{summary}");
    }
}
