//! Feeds from a compromised MTA endpoint or CDN: whatever text they carry, no control
//! character, bidi control or invisible character reaches the terminal (ALR-2, ARR-3,
//! BRD-9, ALR-LINE), in JSON output either, where such characters are escaped.
//!
//! The fixtures are built here rather than saved, so the escape sequences are readable:
//! an alerts feed whose headers, descriptions, "when" text and kinds are full of them,
//! and a trip feed (`gtfs.pb`) with trains at 14 St-Union Sq (stop 635) whose route
//! IDs carry them.
//!
//! The binary runs on them through the test hooks (the `test-hooks` feature), without
//! colors, since it colors only a terminal. The same views are drawn in color through
//! the library, as the render tests draw their color snapshots, where the only escape
//! codes allowed are the styles' own.

use jiff::{SignedDuration, Timestamp};
use prost::Message as _;
use subway::alerts::{self, board_routes, disruptions, relevant, relevant_to_train};
use subway::arrivals::{Filter, trip_stops, upcoming};
use subway::direction::Direction;
use subway::gtfs_rt::{
    FeedEntity, FeedHeader, FeedMessage, StopTimeEvent, StopTimeUpdate, TripDescriptor, TripUpdate,
    VehiclePosition, VehicleStopStatus,
};
use subway::render::{Board, ColorMode, Text, TripView, alert_list};
use subway::stations::complex_for_stop;
use subway::trips::Followed;

/// "Now" for the fixtures, in Unix seconds: 2026-11-14 11:23:55 New York time.
const NOW: i64 = 1_794_673_435;

/// Escape sequences and other control characters: OSC 0 (window title), OSC 52
/// (clipboard), OSC 8 (hyperlink), CSI 2J (clear screen), BEL, backspace, DEL, NUL,
/// carriage return, the one-character CSI U+009B, other C1 controls, every bidi
/// embedding, override and isolate control, and the [`INVISIBLE`] characters.
const HOSTILE: &str = "\u{1b}]0;pwned\u{7}\u{1b}]52;c;cm0gLXJmIH4=\u{7}\
    \u{1b}]8;;https://evil.example/\u{1b}\\click\u{1b}]8;;\u{1b}\\\
    \u{1b}[2J\u{1b}[H\u{7}\u{8}\u{8}\u{7f}\u{0}\r\u{9b}31m\u{9b}2J\u{90}q\u{9c}\u{85}\
    \u{202a}\u{202b}\u{202c}\u{202d}\u{202e}\u{2066}\u{2067}\u{2068}\u{2069}\
    \u{200e}\u{200f}\u{61c}\u{200b}\u{200c}\u{200d}\u{2060}\u{feff}\
    \u{2061}\u{2062}\u{2063}\u{2064}\u{180e}";

/// The invisible characters, which show nothing: the bidi marks LRM, RLM and ALM, the
/// zero-width space, non-joiner and joiner, the word joiner, the zero-width no-break
/// space (byte order mark), the invisible math operators and the Mongolian vowel
/// separator.
const INVISIBLE: [char; 13] = [
    '\u{200e}', '\u{200f}', '\u{61c}', '\u{200b}', '\u{200c}', '\u{200d}', '\u{2060}', '\u{feff}',
    '\u{2061}', '\u{2062}', '\u{2063}', '\u{2064}', '\u{180e}',
];

/// Text in the feed's translation format, in English.
fn english(text: &str) -> serde_json::Value {
    serde_json::json!({"translation": [{"text": text, "language": "en"}]})
}

/// The alerts feed: an urgent alert and planned work at Union Sq on the 6, with
/// hostile text in every field that's shown, and hostile route IDs in some scopes.
fn alerts_json() -> String {
    let alert = |id: &str, kind: &str| {
        serde_json::json!({"id": id, "alert": {
            "active_period": [{"start": NOW - 3600}],
            "informed_entity": [
                {"route_id": "6", "stop_id": "635"},
                {"route_id": format!("L{HOSTILE}"), "stop_id": "L03"},
                {"route_id": HOSTILE},
            ],
            "header_text": english(&format!("{HOSTILE}[6] trains{HOSTILE} [6{HOSTILE}] delayed{HOSTILE}")),
            "description_text": english(&format!("First{HOSTILE}\n{HOSTILE}\nSecond\tparagraph{HOSTILE}")),
            "transit_realtime.mercury_alert": {
                "alert_type": kind,
                "human_readable_active_period": english(&format!("Weekends{HOSTILE} until{HOSTILE}")),
            },
        }})
    };
    serde_json::json!({"entity": [
        alert("urgent", &format!("{HOSTILE}Delays{HOSTILE}")),
        alert("planned", &format!("Planned{HOSTILE} Work")),
    ]})
    .to_string()
}

/// The 1 2 3 4 5 6 7 S feed: three trains through Union Sq whose route IDs carry
/// escape sequences, ending at a stop whose ID does too.
fn trip_feed() -> Vec<u8> {
    let stop = |stop_id: &str, offset: i64| StopTimeUpdate {
        stop_id: Some(stop_id.to_owned()),
        arrival: Some(StopTimeEvent {
            time: Some(NOW + offset),
        }),
        departure: None,
    };
    let trip = |id: &str, route_id: &str, direction: &str| FeedEntity {
        id: id.to_owned(),
        trip_update: Some(TripUpdate {
            trip: TripDescriptor {
                trip_id: Some(format!("{HOSTILE}{id}")),
                route_id: Some(route_id.to_owned()),
                nyct: None,
            },
            stop_time_update: vec![
                stop(&format!("635{direction}"), 120),
                stop(&format!("640{direction}{HOSTILE}"), 600),
            ],
        }),
        vehicle: None,
    };
    FeedMessage {
        header: FeedHeader {
            gtfs_realtime_version: "1.0".to_owned(),
            timestamp: Some(NOW.unsigned_abs()),
        },
        entity: vec![
            trip("a", &format!("6{HOSTILE}"), "S"),
            trip("b", "\u{1b}]0;pwned\u{7}", "N"),
            trip("c", "\u{9b}2J", "S"),
            trip("d", "\u{202e}6X", "N"),
        ],
    }
    .encode_to_vec()
}

/// The trip that [`followed_feed`] has.
const FOLLOWED: &str = "063100_6..S01R";

/// The 1 2 3 4 5 6 7 S feed with a downtown 6 that can be followed, [`FOLLOWED`], due at
/// Union Sq in two minutes, whose vehicle is stopped at `vehicle_stop`.
fn followed_feed(vehicle_stop: &str) -> Vec<u8> {
    let stop = |stop_id: &str, offset: i64| StopTimeUpdate {
        stop_id: Some(stop_id.to_owned()),
        arrival: Some(StopTimeEvent {
            time: Some(NOW + offset),
        }),
        departure: None,
    };
    let descriptor = TripDescriptor {
        trip_id: Some(FOLLOWED.to_owned()),
        route_id: Some("6".to_owned()),
        nyct: None,
    };
    let vehicle = VehiclePosition {
        trip: Some(descriptor.clone()),
        current_stop_sequence: Some(20),
        current_status: Some(VehicleStopStatus::StoppedAt.into()),
        stop_id: Some(vehicle_stop.to_owned()),
    };
    let entity = |id: &str| FeedEntity {
        id: id.to_owned(),
        trip_update: None,
        vehicle: None,
    };
    FeedMessage {
        header: FeedHeader {
            gtfs_realtime_version: "1.0".to_owned(),
            timestamp: Some(NOW.unsigned_abs()),
        },
        entity: vec![
            FeedEntity {
                trip_update: Some(TripUpdate {
                    trip: descriptor,
                    stop_time_update: vec![stop("635S", 120), stop("636S", 200), stop("640S", 600)],
                }),
                ..entity("trip")
            },
            FeedEntity {
                vehicle: Some(vehicle.encode_to_vec()),
                ..entity("vehicle")
            },
        ],
    }
    .encode_to_vec()
}

/// Stop IDs for a vehicle that carry the hostile text: after a stop's ID, alone, and
/// before the letter of a direction, as if it were a stop in that direction.
fn hostile_stops() -> [String; 3] {
    [
        format!("635S{HOSTILE}"),
        HOSTILE.to_owned(),
        format!("{HOSTILE}S"),
    ]
}

/// A directory with the hostile feeds, as `SUBWAY_FIXTURES` reads them.
#[cfg(feature = "test-hooks")]
fn hostile_fixtures() -> tempfile::TempDir {
    fixtures(&alerts_json())
}

/// A directory with `alerts` as the alerts feed and the hostile trip feed, as
/// `SUBWAY_FIXTURES` reads them.
#[cfg(feature = "test-hooks")]
fn fixtures(alerts: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("alerts.json"), alerts).unwrap();
    std::fs::write(dir.path().join("gtfs.pb"), trip_feed()).unwrap();
    dir
}

/// Fails if `output` has a control character other than `\n` (C0, DEL, C1), a bidi
/// control or an invisible character. With `color`, Select Graphic Rendition codes
/// (`ESC [ … m`), which the styles write, are allowed, and there must be some. `what`
/// names the output.
fn assert_clean(output: &[u8], color: bool, what: &str) {
    let text = std::str::from_utf8(output).unwrap_or_else(|_| panic!("{what}: not UTF-8"));
    let mut styles = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((index, c)) = chars.next() {
        if color && c == '\u{1b}' {
            // ESC [ digits and semicolons m, and nothing else.
            let rest = &text[index + 1..];
            let parameters = rest.strip_prefix('[').map(|after| {
                after
                    .find(|c: char| !(c.is_ascii_digit() || c == ';'))
                    .map(|end| &after[end..])
            });
            match parameters {
                Some(Some(after)) if after.starts_with('m') => {
                    styles += 1;
                    let length = rest.len() - after.len() + 1;
                    while chars
                        .peek()
                        .is_some_and(|&(next, _)| next <= index + length)
                    {
                        chars.next();
                    }
                    continue;
                }
                _ => panic!("{what}: escape sequence other than a style at byte {index}: {text:?}"),
            }
        }
        let control = (c.is_control() && c != '\n')
            || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            || INVISIBLE.contains(&c);
        assert!(!control, "{what}: {c:?} at byte {index}: {text:?}");
    }
    assert_eq!(color, styles > 0, "{what}: {styles} styles");
}

/// The binary, as the user would run it, on the hostile feeds in `fixtures`, with a
/// config directory of its own, without colors and at `columns` columns.
#[cfg(feature = "test-hooks")]
fn subway(
    fixtures: &std::path::Path,
    config: &std::path::Path,
    args: &[&str],
    columns: usize,
) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_subway"))
        .args(args)
        .env("XDG_CONFIG_HOME", config)
        .env("APPDATA", config)
        .env("SUBWAY_FIXTURES", fixtures)
        .env("SUBWAY_NOW", NOW.to_string())
        .env("NO_COLOR", "1")
        .env("COLUMNS", columns.to_string())
        .env_remove("COLORTERM")
        .output()
        .unwrap()
}

/// ALR-2, ARR-3, BRD-9, ALR-LINE: `subway alerts`, `subway alerts union sq` and
/// `subway union sq` print the hostile feeds' alerts and trains with every control
/// character gone, at any width; what's left of the escape sequences shows as text,
/// and the trains' routes as `?`.
#[cfg(feature = "test-hooks")]
#[test]
fn cli_output_has_no_control_characters() {
    let fixtures = hostile_fixtures();
    let config = tempfile::tempdir().unwrap();
    for args in [
        &["alerts"][..],
        &["alerts", "union", "sq"],
        &["union sq"],
        &["union sq", "--trips"],
    ] {
        for columns in [40, 80, 160] {
            let what = format!("subway {} at {columns} columns", args.join(" "));
            let output = subway(fixtures.path(), config.path(), args, columns);
            assert!(output.status.success(), "{what}: {output:?}");
            assert_clean(&output.stdout, false, &what);
            assert_eq!(String::from_utf8_lossy(&output.stderr), "", "{what}");
            let stdout = String::from_utf8(output.stdout).unwrap();
            assert!(stdout.contains("]0;pwned"), "{what}: {stdout}");
            if columns == 80 {
                println!("$ {what}\n{stdout}");
            }
        }
    }
    let board = subway(fixtures.path(), config.path(), &["union sq"], 80);
    let board = String::from_utf8(board.stdout).unwrap();
    assert_eq!(board.matches(" ? ").count(), 4, "{board}");
}

/// ALR-2, ARR-3: `subway union sq --json` on the hostile feeds is one valid JSON
/// object, with no control character, bidi control or invisible character in the
/// output itself. The trains have no line, headsign or trip ID, since their route
/// IDs, last stops and trip IDs carry them, and alert text has them removed, as on
/// the board.
#[cfg(feature = "test-hooks")]
#[test]
fn json_output_has_no_control_characters() {
    let fixtures = hostile_fixtures();
    let config = tempfile::tempdir().unwrap();
    let output = subway(fixtures.path(), config.path(), &["union sq", "--json"], 80);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    assert_clean(&output.stdout, false, "subway union sq --json");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(stdout.matches('\n').count(), 1, "{stdout}");

    let json: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    let trains: Vec<&serde_json::Value> = json["directions"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|direction| direction["arrivals"].as_array().unwrap())
        .collect();
    assert_eq!(trains.len(), 4, "{json}");
    for train in trains {
        for field in ["line", "headsign", "trip_id"] {
            assert!(train[field].is_null(), "{field}: {json}");
        }
    }
    let headers: Vec<&str> = json["alerts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|alert| alert["header"].as_str().unwrap())
        .collect();
    assert_eq!(headers.len(), 2, "{json}");
    for header in headers {
        assert!(header.contains("]0;pwned"), "{header:?}");
        assert!(
            !header.contains(|c: char| c.is_control() || INVISIBLE.contains(&c)),
            "{header:?}"
        );
    }
}

/// ALR-2: `subway alerts --json`, for the whole system, a station and lines, is one
/// valid JSON object, with no control character, bidi control or invisible character
/// in the output itself. Every piece of alert text has them removed, as in the text
/// list: the header, the "when", the kind and the description, which keeps only its
/// line breaks between paragraphs, escaped as `\n`. Route IDs that aren't routes are
/// left out.
#[cfg(feature = "test-hooks")]
#[test]
fn alert_list_json_has_no_control_characters() {
    let fixtures = hostile_fixtures();
    let config = tempfile::tempdir().unwrap();
    // The urgent alert is a disruption; the planned work isn't.
    for (args, expected) in [
        (&["alerts", "--json"][..], 1),
        (&["alerts", "union", "sq", "--json"], 2),
        (&["alerts", "-l", "6", "--json"], 2),
    ] {
        let what = format!("subway {}", args.join(" "));
        let output = subway(fixtures.path(), config.path(), args, 80);
        assert!(output.status.success(), "{what}: {output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stderr), "", "{what}");
        assert_clean(&output.stdout, false, &what);
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(stdout.matches('\n').count(), 1, "{what}: {stdout}");

        let json: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        let alerts = json["alerts"].as_array().unwrap();
        assert_eq!(alerts.len(), expected, "{what}: {json}");
        for alert in alerts {
            assert_eq!(alert["routes"], serde_json::json!(["6"]), "{what}: {json}");
            for field in ["kind", "header", "when", "description"] {
                let text = alert[field].as_str().unwrap();
                let allowed = if field == "description" { "\n" } else { "" };
                assert!(
                    !text.contains(|c: char| {
                        (c.is_control() && !allowed.contains(c))
                            || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                            || INVISIBLE.contains(&c)
                    }),
                    "{what}: {field} {text:?}"
                );
            }
            assert!(
                alert["header"].as_str().unwrap().contains("]0;pwned"),
                "{what}"
            );
            assert!(
                alert["description"]
                    .as_str()
                    .unwrap()
                    .contains("\nSecond paragraph"),
                "{what}: {json}"
            );
        }
    }
}

/// ARR-3, BRD-4: a trip ID is kept only if it's 1 to 64 printable ASCII characters.
/// One a character longer is `null`, as is a huge one, which would otherwise make the
/// line of JSON huge, and one with a control character or bidi control in it, which a
/// script decoding the JSON could print to a terminal. The trains are still listed.
/// `--trips` shows the one kept, whole, and no other.
#[cfg(feature = "test-hooks")]
#[test]
fn json_leaves_out_untrusted_trip_ids() {
    let longest = "063100_6..S01R".to_owned() + &"x".repeat(50);
    let trip_ids = [
        longest.clone(),
        format!("{longest}x"),
        "\u{1}".repeat(1_000_000),
        format!("063100_6..S01R{HOSTILE}"),
        "\u{202e}063100_6..S01R".to_owned(),
    ];
    let stop = |stop_id: &str, offset: i64| StopTimeUpdate {
        stop_id: Some(stop_id.to_owned()),
        arrival: Some(StopTimeEvent {
            time: Some(NOW + offset),
        }),
        departure: None,
    };
    let feed = FeedMessage {
        header: FeedHeader {
            gtfs_realtime_version: "1.0".to_owned(),
            timestamp: Some(NOW.unsigned_abs()),
        },
        entity: trip_ids
            .iter()
            .enumerate()
            .map(|(index, trip_id)| FeedEntity {
                id: index.to_string(),
                trip_update: Some(TripUpdate {
                    trip: TripDescriptor {
                        trip_id: Some(trip_id.clone()),
                        route_id: Some("6".to_owned()),
                        nyct: None,
                    },
                    stop_time_update: vec![
                        stop("635S", 60 * i64::try_from(index + 1).unwrap()),
                        stop("640S", 900),
                    ],
                }),
                vehicle: None,
            })
            .collect(),
    };
    let fixtures = tempfile::tempdir().unwrap();
    std::fs::write(fixtures.path().join("gtfs.pb"), feed.encode_to_vec()).unwrap();
    let config = tempfile::tempdir().unwrap();
    let output = subway(
        fixtures.path(),
        config.path(),
        &["635", "--json", "--no-alerts"],
        80,
    );
    assert!(output.status.success(), "{output:?}");
    assert_clean(&output.stdout, false, "subway 635 --json");
    assert!(
        output.stdout.len() < 10_000,
        "{} bytes",
        output.stdout.len()
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let found: Vec<&serde_json::Value> = json["directions"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|direction| direction["arrivals"].as_array().unwrap())
        .map(|train| &train["trip_id"])
        .collect();
    let null = serde_json::Value::Null;
    assert_eq!(
        found,
        [
            &serde_json::Value::from(longest.clone()),
            &null,
            &null,
            &null,
            &null
        ]
    );

    let output = subway(
        fixtures.path(),
        config.path(),
        &["635", "--trips", "--no-alerts"],
        80,
    );
    assert!(output.status.success(), "{output:?}");
    assert_clean(&output.stdout, false, "subway 635 --trips");
    let board = String::from_utf8(output.stdout).unwrap();
    assert_eq!(board.matches("063100_6..S01R").count(), 1, "{board}");
    assert!(board.contains(&format!("       {longest}\n")), "{board}");
}

/// ALR-2, ARR-3: `subway follow` lists the hostile alerts under the train, in text and
/// JSON, with every control character, bidi control and invisible character gone, as a
/// board does. The stop ID a vehicle position names, hostile too, is nowhere in the
/// output, and no stop the train has left is made up from it.
#[cfg(feature = "test-hooks")]
#[test]
fn follow_output_has_no_control_characters() {
    let config = tempfile::tempdir().unwrap();
    let at = ["follow", "635", "-l", "6", "-d", "down"];
    for vehicle_stop in hostile_stops() {
        let dir = hostile_fixtures();
        std::fs::write(dir.path().join("gtfs.pb"), followed_feed(&vehicle_stop)).unwrap();
        for args in [&at[..], &["follow", "--trip", FOLLOWED, "--all-stops"]] {
            for columns in [40, 80, 160] {
                let what = format!("subway {} at {columns} columns", args.join(" "));
                let output = subway(dir.path(), config.path(), args, columns);
                assert!(output.status.success(), "{what}: {output:?}");
                assert_eq!(String::from_utf8_lossy(&output.stderr), "", "{what}");
                assert_clean(&output.stdout, false, &what);
                let stdout = String::from_utf8(output.stdout).unwrap();
                // Both alerts, and nothing of it above them, down to the last stop.
                let (track, alerts) = stdout.split_once("]0;pwned").unwrap();
                assert!(track.contains("\n  ●   Brooklyn Brid"), "{what}: {stdout}");
                assert!(alerts.contains("\n• Planned   "), "{what}: {stdout}");
            }
        }
        let output = subway(
            dir.path(),
            config.path(),
            &[&at[..], &["--json"]].concat(),
            80,
        );
        assert!(output.status.success(), "{output:?}");
        assert_clean(&output.stdout, false, "subway follow --json");
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(stdout.matches('\n').count(), 1, "{stdout}");
        let json: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert!(!json["trip"].to_string().contains("pwned"), "{json}");
        assert_eq!(json["trip"]["passed"], serde_json::json!([]), "{json}");
        let alerts = json["alerts"].as_array().unwrap();
        assert_eq!(alerts.len(), 2, "{json}");
        for alert in alerts {
            for field in ["kind", "header", "when", "description"] {
                let text = alert[field].as_str().unwrap();
                assert!(text.contains("]0;pwned"), "{field}: {text:?}");
                assert_clean(text.as_bytes(), false, field);
            }
        }
    }
}

/// ALR-2: the invisible characters show nothing, so taking them out leaves the alerts
/// as they look: the text and JSON that `subway alerts` and `subway union sq` print for
/// the hostile feeds are the same as for the same feeds without them.
#[cfg(feature = "test-hooks")]
#[test]
fn invisible_characters_leave_text_as_it_shows() {
    let feed = alerts_json();
    assert!(INVISIBLE.iter().all(|&c| feed.contains(c)));
    let visible = fixtures(&feed.replace(INVISIBLE, ""));
    let hostile = fixtures(&feed);
    let config = tempfile::tempdir().unwrap();
    for args in [
        &["alerts"][..],
        &["alerts", "union", "sq"],
        &["alerts", "union", "sq", "--json"],
        &["union sq"],
        &["union sq", "--json"],
    ] {
        let what = format!("subway {}", args.join(" "));
        let expected = subway(visible.path(), config.path(), args, 80);
        let output = subway(hostile.path(), config.path(), args, 80);
        assert!(output.status.success(), "{what}: {output:?}");
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(expected.stdout).unwrap(),
            "{what}"
        );
    }
}

/// CLI-5, OUT-7: a usage error repeats the hostile value given to `-d` or `-l`, or a
/// hostile unknown option, as `clap` does, but with every control character, bidi
/// control and invisible character gone, from both its copy and the list of unknown
/// lines.
#[cfg(feature = "test-hooks")]
#[test]
fn usage_errors_have_no_control_characters() {
    let fixtures = hostile_fixtures();
    let config = tempfile::tempdir().unwrap();
    // An argument can't hold a NUL; everything else can. The zero-width non-joiner and
    // joiner are left out: they're kept in what someone typed, as they change how it
    // shows (see `render::Span`).
    let hostile = HOSTILE.replace(['\0', '\u{200c}', '\u{200d}'], "");
    let option = format!("--{hostile}");
    let lines = format!("f,{hostile}");
    for (args, what) in [
        (&["union sq", "-d", &hostile][..], "subway union sq -d"),
        (&["union sq", &option], "subway union sq --<hostile>"),
        (&["union sq", "-l", &lines], "subway union sq -l"),
        (&["alerts", "-l", &hostile], "subway alerts -l"),
    ] {
        let output = subway(fixtures.path(), config.path(), args, 80);
        assert_eq!(output.status.code(), Some(2), "{what}: {output:?}");
        assert_eq!(output.stdout, b"", "{what}");
        assert_clean(&output.stderr, false, what);
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("]0;pwned"), "{what}: {stderr}");
    }
}

/// ALR-2, ARR-3, BRD-9, ALR-LINE, OUT-2a: the same views, drawn in color
/// through the library as the commands draw them: the only escape codes are the
/// styles'.
#[test]
fn colored_output_has_no_control_characters() {
    let alerts = alerts::parse(alerts_json().as_bytes()).unwrap();
    let feeds = [subway::feeds::parse(&trip_feed()).unwrap()];
    let now = Timestamp::from_second(NOW).unwrap();
    let station = complex_for_stop("635").unwrap();
    let stop_ids: Vec<&str> = station.stop_ids().collect();
    let arrivals = upcoming(
        &feeds,
        &stop_ids,
        now,
        SignedDuration::from_mins(30),
        &Filter::default(),
    );
    assert_eq!(arrivals.len(), 4);
    let routes = board_routes(&[], &station.routes, &arrivals);
    let on_board = relevant(&alerts, now, &routes, &stop_ids, None);
    let board = Board {
        station,
        arrivals: &arrivals,
        now,
        lines: &[],
        direction: None,
        window_minutes: 30,
        walk: None,
        later: &[],
        stale_minutes: None,
        retrying_every: None,
        failures: &[],
        alerts: Some(&on_board),
        hint: "subway alerts union sq",
        footer: true,
        trips: false,
        bell: None,
    };

    let station_routes: Vec<&str> = station.routes.iter().map(String::as_str).collect();
    let at_station = relevant(&alerts, now, &station_routes, &stop_ids, None);
    let everywhere = disruptions(&alerts, now);
    assert!(!at_station.here.is_empty() && !everywhere.is_empty());
    let station_groups: [(&str, &[&alerts::Alert]); 3] = [
        ("At this station", &at_station.here),
        ("Line-wide", &at_station.line),
        ("Elsewhere on these lines", &at_station.elsewhere),
    ];

    let followed_feeds =
        hostile_stops().map(|stop| subway::feeds::parse(&followed_feed(&stop)).unwrap());
    let trains = followed_feeds.each_ref().map(|feed| {
        let (_, trip) = trip_stops([feed], FOLLOWED, now).unwrap();
        Followed::found(trip, feed, now)
    });
    let for_train = relevant_to_train(
        &alerts,
        now,
        "6",
        Some(Direction::South),
        &["635", "636", "640"],
        &[],
    );
    assert_eq!(for_train.here.len(), 2);
    let track = |followed: &Followed, width| {
        TripView {
            followed,
            now,
            station: Some(station),
            stale_minutes: None,
            retrying_every: None,
            failures: &[],
            alerts: Some(&for_train),
            hint: "subway alerts -l 6 -d down",
            all_stops: false,
            next: None,
        }
        .draw(width)
    };

    for width in [40, 80, 160] {
        let views: [(&str, Vec<Text>); 6] = [
            ("subway follow", track(&trains[0], width)),
            ("subway follow", track(&trains[1], width)),
            ("subway follow", track(&trains[2], width)),
            (
                "subway alerts",
                alert_list("Current disruptions", &[("", &everywhere)], now, width),
            ),
            (
                "subway alerts union sq",
                alert_list("Alerts · 14 St-Union Sq", &station_groups, now, width),
            ),
            ("subway union sq", board.draw(width)),
        ];
        for (name, lines) in views {
            for mode in [ColorMode::TrueColor, ColorMode::Ansi256] {
                let output: String = lines.iter().map(|line| line.render(mode) + "\n").collect();
                assert_clean(
                    output.as_bytes(),
                    true,
                    &format!("{name} at {width}, {mode:?}"),
                );
            }
        }
    }
}

/// The checker itself: it catches each kind of character it's meant to, and lets
/// styles through only in color.
#[test]
fn checker_catches_controls() {
    let caught = |output: &str, color: bool| {
        std::panic::catch_unwind(|| assert_clean(output.as_bytes(), color, "test")).is_err()
    };
    for bad in [
        "\u{1b}]0;x\u{7}",
        "\u{7}",
        "\r",
        "\u{7f}",
        "\u{9b}",
        "\u{85}",
        "\u{202e}",
        "\u{2066}",
        "\u{200b}",
        "\u{200d}",
        "\u{200f}",
        "\u{61c}",
        "\u{2060}",
        "\u{feff}",
    ] {
        assert!(caught(&format!("a{bad}b\n"), false), "{bad:?}");
        assert!(
            caught(&format!("\u{1b}[1ma{bad}b\u{1b}[0m\n"), true),
            "{bad:?}"
        );
    }
    assert!(!caught("plain\ntext · 東京 é Москва 🚇 👍🏽\n", false));
    assert!(caught("\u{1b}[1mstyled\u{1b}[0m\n", false));
    assert!(!caught("\u{1b}[1;38;5;231mstyled\u{1b}[0m\n", true));
    assert!(caught("\u{1b}[2J\u{1b}[1mstyled\n", true));
    assert!(caught("no styles\n", true));
}
