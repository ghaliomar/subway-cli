//! Service alerts from the real MTA feed, captured as a fixture: the fixture-based
//! test of the Python version's `test_alerts.py`, ported.

use subway::alerts::{Alert, parse};

/// The fixture's alerts.
fn snapshot_alerts() -> Vec<Alert> {
    parse(include_bytes!("fixtures/alerts.json")).unwrap()
}

/// ALR-2, ARR-3: every alert in the fixture parses with a header and a kind, and routes
/// are named as riders know them, not by feed route IDs. Ported from
/// `test_parse_snapshot`.
#[test]
fn parse_snapshot() {
    let alerts = snapshot_alerts();
    assert_eq!(alerts.len(), 48);
    assert!(
        alerts
            .iter()
            .all(|a| !a.header.is_empty() && !a.kind.is_empty())
    );
    let feed_ids = ["6X", "7X", "GS", "FS", "H", "SI"];
    for alert in &alerts {
        for route in alert.routes() {
            assert!(!feed_ids.contains(&route), "{}: route {route}", alert.id);
        }
    }
}

/// ALR-2: the fixture has every kind of field the spec relies on, so the parity test
/// covers them: descriptions, "when" text, lead times, stops and directions.
#[test]
fn snapshot_covers_every_field() {
    let alerts = snapshot_alerts();
    assert!(alerts.iter().any(|a| a.description.contains('\n')));
    assert!(alerts.iter().any(|a| !a.when.is_empty()));
    assert!(alerts.iter().any(|a| !a.lead.is_zero()));
    assert!(alerts.iter().any(|a| a.periods.len() > 1));
    let scopes = || alerts.iter().flat_map(|a| &a.scopes);
    assert!(scopes().any(|s| s.stop_id.is_some()));
    assert!(scopes().any(|s| s.direction.is_some()));
}
