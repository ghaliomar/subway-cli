//! Station search and resolve, on 1,200-odd queries, against the results recorded in
//! `golden/stations.tsv`: ambiguous names, typos, abbreviations, ordinals, stop IDs,
//! borough and line hints, numbers, and every stop and line name in the data.
//!
//! If a change to search makes this test fail, the change alters which stations some
//! queries find. If that's meant, update the file as [`golden`] describes, and check
//! in its diff that every changed result is better or no worse.
//!
//! Scores are compared bit for bit, not within a tolerance: search ranks by them and
//! counts results within one point of the best as ties (STN-7, STN-8), so even a
//! last-bit difference could change a result.

#[path = "support/golden.rs"]
mod golden;

use subway::stations::{self, Resolution};

/// The golden file's name in `tests/golden/`.
const FILE: &str = "stations.tsv";

/// The recorded results, one query per line after `#` comments.
const EXPECTED: &str = include_str!("golden/stations.tsv");

/// The comments at the top of the golden file.
const HEADER: &str = "\
# Station search and resolve results, checked by tests/stations_golden.rs.
# query<TAB>resolve: first stop IDs<TAB>search: stop ID=score
";

/// One query and what it returns.
struct Case<'a> {
    /// The query, exactly as passed to `search` and `resolve`.
    query: &'a str,
    /// The first stop ID of each complex `resolve` returned, in order.
    resolve: Vec<&'a str>,
    /// The first stop ID and score of each `search` result, in order.
    search: Vec<(&'a str, f64)>,
}

impl Case<'_> {
    /// The case as a line of the golden file. Scores are written as the shortest
    /// decimal that reads back as the same `f64`, so the text keeps every bit.
    fn line(&self) -> String {
        let search: Vec<String> = self
            .search
            .iter()
            .map(|(stop_id, score)| format!("{stop_id}={score:?}"))
            .collect();
        format!(
            "{}\t{}\t{}",
            self.query,
            self.resolve.join(" "),
            search.join(" ")
        )
    }
}

/// Parses the golden file.
fn cases() -> Vec<Case<'static>> {
    EXPECTED
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            let [query, resolve, search] = fields[..] else {
                panic!("malformed golden line: {line:?}");
            };
            let search = search
                .split_whitespace()
                .map(|result| {
                    let (stop_id, score) = result.split_once('=').expect("stop ID=score");
                    (stop_id, score.parse().expect("a float"))
                })
                .collect();
            Case {
                query,
                resolve: resolve.split_whitespace().collect(),
                search,
            }
        })
        .collect()
}

/// What `query` returns now, as a [`Case`].
fn run(query: &str) -> Case<'_> {
    let resolve = match stations::resolve(query) {
        Resolution::NotFound => Vec::new(),
        Resolution::Found(complex) => vec![complex.first_stop_id()],
        Resolution::Ambiguous(complexes) => complexes.iter().map(|c| c.first_stop_id()).collect(),
    };
    let search = stations::search(query)
        .iter()
        .map(|m| (m.complex.first_stop_id(), m.score))
        .collect();
    Case {
        query,
        resolve,
        search,
    }
}

/// STN-4 to STN-8: every query in the golden file searches and resolves exactly as
/// recorded. All differences are reported together.
#[test]
fn search_and_resolve_match_golden_file() {
    let cases = cases();
    assert!(
        cases.len() > 1000,
        "only {} cases in the golden file",
        cases.len()
    );

    let found: Vec<Case> = cases.iter().map(|case| run(case.query)).collect();
    if golden::updating() {
        let lines: Vec<String> = found.iter().map(Case::line).collect();
        golden::write(FILE, HEADER, &lines);
        return;
    }

    let mut differences = Vec::new();
    for (case, found) in cases.iter().zip(&found) {
        if found.resolve != case.resolve {
            differences.push(format!(
                "resolve({:?}): expected {:?}, found {:?}",
                case.query, case.resolve, found.resolve
            ));
        }
        let same = found.search.len() == case.search.len()
            && found
                .search
                .iter()
                .zip(&case.search)
                .all(|(a, b)| a.0 == b.0 && a.1.to_bits() == b.1.to_bits());
        if !same {
            differences.push(format!(
                "search({:?}):\n  expected {:?}\n  found    {:?}",
                case.query, case.search, found.search
            ));
        }
    }
    assert!(
        differences.is_empty(),
        "{} of {} queries differ from {FILE}:\n{}",
        differences.len(),
        cases.len(),
        differences.join("\n")
    );
}

/// The golden file covers what it claims to: matches, ambiguity and no match.
#[test]
fn golden_file_covers_every_outcome() {
    let cases = cases();
    let count = |n: fn(usize) -> bool| cases.iter().filter(|c| n(c.resolve.len())).count();
    assert!(count(|n| n == 0) > 10);
    assert!(count(|n| n == 1) > 500);
    assert!(count(|n| n > 1) > 100);
}
