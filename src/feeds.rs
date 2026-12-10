//! Fetching the MTA's realtime trip feeds.
//!
//! The MTA splits realtime subway data into eight GTFS-realtime feeds by route group
//! ([`FEEDS`]). Every refresh fetches all eight, in parallel, even when a station is
//! only served by one or two (ARR-1): together they take a fraction of a second, and
//! late-night and weekend reroutes send trains through stations their routes don't
//! normally serve, so those trains would be missed otherwise.
//!
//! Each feed has its own 10 second timeout, and feeds fail independently: the board
//! shows what loaded and notes what didn't, with a short reason such as `timed out` or
//! `HTTP 503` ([`FetchError`], ARR-2, OUT-6).
//!
//! Parsing is separate from fetching ([`FeedSet::from_responses`]), so everything
//! after the network can be tested on saved feeds.
//!
//! # HTTPS and certificates
//!
//! The feeds are fetched over HTTPS with rustls. Server certificates are checked by
//! the operating system's own verifier, against its trust store, so no list of root
//! certificates is bundled, and roots that users or companies install are honored.
//!
//! The client speaks only HTTPS and follows no redirects. The MTA's endpoints don't
//! redirect, and following one would let whoever answers send the request to any
//! host, over plain HTTP too. A redirect is reported by its status, such as `HTTP 302`.
//!
//! On Linux the trust store is the system's CA certificates package. Minimal
//! containers often don't install it, and then every connection fails. That case is
//! detected and gets its own reason, [`FetchError::MissingCertificates`], which tells
//! the user to install the package (`ca-certificates` on most distributions).

use std::sync::Arc;
use std::time::Duration;

use prost::Message as _;

use crate::gtfs_rt::FeedMessage;

/// One of the MTA's realtime trip feeds.
#[derive(Debug, PartialEq, Eq)]
pub struct FeedSource {
    /// The feed's name in its URL, such as `gtfs-ace`.
    pub name: &'static str,
    /// The routes it carries, as riders name them, for messages about it: "A C E".
    pub lines: &'static str,
}

impl FeedSource {
    /// The feed's URL. No API key is needed.
    #[must_use]
    pub fn url(&self) -> String {
        format!("{BASE_URL}{}", self.name)
    }
}

/// Where the feeds are: each feed's name follows (ARR-1).
pub const BASE_URL: &str = "https://api-endpoint.mta.info/Dataservice/mtagtfsfeeds/nyct%2F";

/// The eight realtime trip feeds and the routes each carries (ARR-1).
pub const FEEDS: [FeedSource; 8] = [
    FeedSource {
        name: "gtfs",
        lines: "1 2 3 4 5 6 7 S",
    },
    FeedSource {
        name: "gtfs-ace",
        lines: "A C E",
    },
    FeedSource {
        name: "gtfs-bdfm",
        lines: "B D F M",
    },
    FeedSource {
        name: "gtfs-g",
        lines: "G",
    },
    FeedSource {
        name: "gtfs-jz",
        lines: "J Z",
    },
    FeedSource {
        name: "gtfs-nqrw",
        lines: "N Q R W",
    },
    FeedSource {
        name: "gtfs-l",
        lines: "L",
    },
    FeedSource {
        name: "gtfs-si",
        lines: "SIR",
    },
];

/// How long one feed, or the alerts feed, may take, from connecting to the last byte
/// (ARR-1, ALR-1).
pub const TIMEOUT: Duration = Duration::from_secs(10);

// Response size limits. A response is held in memory and decoded whole, and decoding
// multiplies its size: an empty feed entity is 2 bytes on the wire and 96 in memory,
// so 20 MB of them would decode to about 1 GB. The limits keep a wrong or hostile
// response from doing that, while leaving real feeds plenty of room to grow. Measured
// on 2026-12-09, the largest trip feed (`gtfs`, the 1 to 7 and S) was 91 KB, and the
// alerts feed about 790 KB.

/// The largest trip feed accepted: 4 MiB, over 40 times the largest real one.
pub(crate) const MAX_FEED_BYTES: u64 = 4 * 1024 * 1024;

/// The largest alerts feed accepted: 8 MiB, 10 times the real one, whose size
/// depends on how many alerts are posted.
pub(crate) const MAX_ALERTS_BYTES: u64 = 8 * 1024 * 1024;

/// Why a feed couldn't be loaded, in a few words a rider can act on (OUT-6).
///
/// The [`Display`](std::fmt::Display) text is the reason shown on the board, as in
/// "Couldn't load A C E (timed out)". The service alerts feed fails with the same
/// reasons ([`alerts::fetch`](crate::alerts::fetch)).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FetchError {
    /// The feed didn't arrive within [`TIMEOUT`].
    #[error("timed out")]
    TimedOut,
    /// The server answered with an error status, or with a redirect, which isn't
    /// followed.
    #[error("HTTP {0}")]
    Http(u16),
    /// The server couldn't be reached: no network, DNS failure, connection refused or
    /// dropped.
    #[error("no connection")]
    NoConnection,
    /// The system has no CA certificates to check the server against, as in a minimal
    /// Linux container.
    #[error(
        "no CA certificates on this system; install its CA certificates package, such as ca-certificates"
    )]
    MissingCertificates,
    /// The secure connection failed for another reason, such as a certificate the
    /// system doesn't trust.
    #[error("secure connection failed")]
    Tls,
    /// The response wasn't what was expected: not a GTFS-realtime feed, or not alerts
    /// JSON.
    #[error("bad data")]
    BadData,
    /// Anything else, which shouldn't happen.
    #[error("request failed")]
    Other,
}

/// A feed that loaded.
#[derive(Debug, Clone, PartialEq)]
pub struct Feed {
    /// Which feed it is.
    pub source: &'static FeedSource,
    /// Its contents.
    pub message: FeedMessage,
}

/// The result of fetching every feed: those that loaded and those that didn't, each in
/// [`FEEDS`] order (ARR-2).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FeedSet {
    /// The feeds that loaded.
    pub feeds: Vec<Feed>,
    /// The feeds that didn't, with the reason.
    pub failures: Vec<(&'static FeedSource, FetchError)>,
}

impl FeedSet {
    /// Builds the set from each feed's response body or fetch error, parsing the
    /// bodies. A body that isn't a feed is a [`FetchError::BadData`] failure.
    pub fn from_responses(
        responses: impl IntoIterator<Item = (&'static FeedSource, Result<Vec<u8>, FetchError>)>,
    ) -> Self {
        let mut set = Self::default();
        for (source, response) in responses {
            match response.and_then(|bytes| parse(&bytes)) {
                Ok(message) => set.feeds.push(Feed { source, message }),
                Err(error) => set.failures.push((source, error)),
            }
        }
        set
    }

    /// The contents of the feeds that loaded, for [`upcoming`](crate::arrivals::upcoming).
    pub fn messages(&self) -> impl Iterator<Item = &FeedMessage> {
        self.feeds.iter().map(|feed| &feed.message)
    }

    /// Whether no feed loaded at all, which the command line reports as an error rather
    /// than an empty board (ARR-2).
    #[must_use]
    pub fn all_failed(&self) -> bool {
        self.feeds.is_empty() && !self.failures.is_empty()
    }
}

/// Decodes a GTFS-realtime feed.
///
/// The MTA's feeds always say when they were generated, so a message without a header
/// timestamp isn't taken for one. Protocol buffer decoding doesn't enforce required
/// fields, and without this check an empty response would decode to a feed with no
/// trains, and show a board with no trains and no warning.
///
/// # Errors
///
/// [`FetchError::BadData`] if the bytes aren't a feed, or have no header timestamp.
pub fn parse(bytes: &[u8]) -> Result<FeedMessage, FetchError> {
    let message = FeedMessage::decode(bytes).map_err(|_| FetchError::BadData)?;
    if message.header.timestamp.is_none() {
        return Err(FetchError::BadData);
    }
    Ok(message)
}

/// Fetches all eight feeds in parallel (ARR-1).
#[must_use]
pub fn fetch_all() -> FeedSet {
    let agent = agent();
    fetch_all_with(|source| fetch_bytes(&agent, &source.url(), MAX_FEED_BYTES))
}

/// Fetches every feed with `fetch`, each in its own thread, and parses them. A thread
/// that panics is a [`FetchError::Other`] failure for its feed.
fn fetch_all_with(
    fetch: impl Fn(&'static FeedSource) -> Result<Vec<u8>, FetchError> + Sync,
) -> FeedSet {
    let fetch = &fetch;
    let responses: Vec<Result<Vec<u8>, FetchError>> = std::thread::scope(|scope| {
        let threads: Vec<_> = FEEDS
            .iter()
            .map(|source| scope.spawn(move || fetch(source)))
            .collect();
        threads
            .into_iter()
            .map(|thread| thread.join().unwrap_or(Err(FetchError::Other)))
            .collect()
    });
    FeedSet::from_responses(FEEDS.iter().zip(responses))
}

/// An HTTP client for the MTA's feeds, trip feeds and alerts alike: HTTPS only,
/// through rustls with the aws-lc-rs crypto provider and the operating system's
/// certificate verifier, no redirects followed, and [`TIMEOUT`] per request.
pub(crate) fn agent() -> ureq::Agent {
    agent_config(TIMEOUT).build().new_agent()
}

/// The configuration of [`agent`], with `timeout` per request. The tests build their
/// client from it too, so they exercise the same settings.
fn agent_config(timeout: Duration) -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        // A redirect comes back as the response itself, which fetch_bytes refuses.
        .max_redirects(0)
        .timeout_global(Some(timeout))
        .user_agent(concat!("subway-cli/", env!("CARGO_PKG_VERSION")))
}

/// Downloads one response's bytes, at most `limit` of them, with failures as short
/// reasons (OUT-6). A longer response is [`FetchError::BadData`]: one that says its
/// length up front is refused before its body is read, and one that doesn't is cut off
/// at the limit. Any status but success, including a redirect, is
/// [`FetchError::Http`].
pub(crate) fn fetch_bytes(
    agent: &ureq::Agent,
    url: &str,
    limit: u64,
) -> Result<Vec<u8>, FetchError> {
    let mut response = agent.get(url).call().map_err(classify)?;
    // The client reports 4xx and 5xx itself; this catches redirects, which it
    // returns unfollowed.
    if !response.status().is_success() {
        return Err(FetchError::Http(response.status().as_u16()));
    }
    if response
        .body()
        .content_length()
        .is_some_and(|len| len > limit)
    {
        return Err(FetchError::BadData);
    }
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(classify)
}

/// The short reason for an HTTP client error (OUT-6).
fn classify(error: ureq::Error) -> FetchError {
    match error {
        ureq::Error::Timeout(_) | ureq::Error::BodyStalled => FetchError::TimedOut,
        ureq::Error::StatusCode(status) => FetchError::Http(status),
        ureq::Error::Io(error) if is_tls_error(&error) => tls_failure(system_has_no_certificates()),
        ureq::Error::Io(error) if error.kind() == std::io::ErrorKind::TimedOut => {
            FetchError::TimedOut
        }
        ureq::Error::Io(_)
        | ureq::Error::HostNotFound
        | ureq::Error::ConnectionFailed
        | ureq::Error::ConnectProxyFailed(_) => FetchError::NoConnection,
        ureq::Error::Rustls(_) | ureq::Error::Tls(_) | ureq::Error::Pem(_) => {
            tls_failure(system_has_no_certificates())
        }
        // Redirects aren't followed, so too many of them can't happen; if it ever
        // did, the server would have answered with something other than the feed.
        ureq::Error::Protocol(_)
        | ureq::Error::BodyExceedsLimit(_)
        | ureq::Error::LargeResponseHeader(..)
        | ureq::Error::TooManyRedirects => FetchError::BadData,
        // RequireHttpsOnly among them: every URL here is HTTPS.
        _ => FetchError::Other,
    }
}

/// Whether an I/O error is a failed secure connection. rustls reports a rejected
/// certificate, or a server that doesn't speak TLS, as an I/O error carrying a
/// [`rustls::Error`], and ureq passes it on as it is.
fn is_tls_error(error: &std::io::Error) -> bool {
    matches!(error.get_ref(), Some(inner) if inner.is::<rustls::Error>())
}

/// The reason for a failed secure connection: missing certificates, if the system has
/// none, otherwise a general TLS failure.
fn tls_failure(no_certificates: bool) -> FetchError {
    if no_certificates {
        FetchError::MissingCertificates
    } else {
        FetchError::Tls
    }
}

/// Whether the system's trust store is empty. On Linux and other Unix systems that
/// aren't Apple's, the verifier reads the CA certificates package, through the same
/// loader as here; it honors `SSL_CERT_FILE` and `SSL_CERT_DIR`.
#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
fn system_has_no_certificates() -> bool {
    rustls_native_certs::load_native_certs().certs.is_empty()
}

/// Whether the system's trust store is empty: never, on macOS and Windows, whose trust
/// stores are part of the operating system.
#[cfg(not(all(unix, not(target_vendor = "apple"), not(target_os = "android"))))]
fn system_has_no_certificates() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The source named `name`.
    fn source(name: &str) -> &'static FeedSource {
        FEEDS.iter().find(|source| source.name == name).unwrap()
    }

    /// ARR-1: eight feeds, with their URLs.
    #[test]
    fn feed_list() {
        assert_eq!(FEEDS.len(), 8);
        assert_eq!(
            source("gtfs-ace").url(),
            "https://api-endpoint.mta.info/Dataservice/mtagtfsfeeds/nyct%2Fgtfs-ace"
        );
        assert_eq!(source("gtfs-si").lines, "SIR");
    }

    /// The saved feeds parse.
    #[test]
    fn fixtures_parse() {
        for bytes in [
            &include_bytes!("../tests/fixtures/gtfs.pb")[..],
            &include_bytes!("../tests/fixtures/gtfs-l.pb")[..],
            &include_bytes!("../tests/fixtures/gtfs-nqrw.pb")[..],
        ] {
            let feed = parse(bytes).unwrap();
            assert!(feed.header.timestamp.is_some());
            assert_ne!(feed.entity.len(), 0);
        }
    }

    /// An empty response, or a feed without a header timestamp, is bad data rather
    /// than a feed with no trains. A header with a timestamp is enough, though.
    #[test]
    fn feed_without_timestamp() {
        assert_eq!(parse(b""), Err(FetchError::BadData));
        // A header with only its version, "2.0", then an empty entity.
        let untimed = b"\x0a\x05\x0a\x032.0\x12\x03\x0a\x011";
        assert_eq!(parse(untimed), Err(FetchError::BadData));
        // The same header with timestamp 1.
        let timed = b"\x0a\x07\x0a\x032.0\x18\x01";
        assert_eq!(parse(timed).unwrap().header.timestamp, Some(1));
    }

    /// ARR-2: feeds that load and feeds that fail are kept apart, in order, and a body
    /// that isn't a feed is bad data.
    #[test]
    fn partial_failure() {
        let set = FeedSet::from_responses([
            (
                source("gtfs"),
                Ok(include_bytes!("../tests/fixtures/gtfs.pb").to_vec()),
            ),
            (source("gtfs-ace"), Err(FetchError::TimedOut)),
            (
                source("gtfs-l"),
                Ok(include_bytes!("../tests/fixtures/gtfs-l.pb").to_vec()),
            ),
            (source("gtfs-g"), Ok(b"<html>busy</html>".to_vec())),
            (source("gtfs-si"), Ok(Vec::new())),
        ]);
        let loaded: Vec<&str> = set.feeds.iter().map(|feed| feed.source.name).collect();
        assert_eq!(loaded, ["gtfs", "gtfs-l"]);
        assert_eq!(
            set.failures,
            [
                (source("gtfs-ace"), FetchError::TimedOut),
                (source("gtfs-g"), FetchError::BadData),
                (source("gtfs-si"), FetchError::BadData),
            ]
        );
        assert_eq!(set.messages().count(), 2);
        assert!(!set.all_failed());
    }

    /// ARR-2: only a set where every feed failed counts as all failed.
    #[test]
    fn all_failed() {
        let failed = FeedSet::from_responses([(source("gtfs"), Err(FetchError::NoConnection))]);
        assert!(failed.all_failed());
        assert!(!FeedSet::default().all_failed());
    }

    /// ARR-1, ARR-2: every feed is fetched, all at once, and each result lands with
    /// its feed, in order. A fetch that panics fails only its own feed.
    #[test]
    fn fetch_all_feeds() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let running = AtomicUsize::new(0);
        let most_at_once = AtomicUsize::new(0);
        let set = fetch_all_with(|source| {
            let now = running.fetch_add(1, Ordering::SeqCst) + 1;
            most_at_once.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(200));
            running.fetch_sub(1, Ordering::SeqCst);
            match source.name {
                "gtfs" => Ok(include_bytes!("../tests/fixtures/gtfs.pb").to_vec()),
                "gtfs-l" => Ok(include_bytes!("../tests/fixtures/gtfs-l.pb").to_vec()),
                "gtfs-g" => panic!("deliberate panic in a test fetch"),
                "gtfs-si" => Err(FetchError::Http(503)),
                _ => Err(FetchError::TimedOut),
            }
        });
        assert_eq!(most_at_once.into_inner(), FEEDS.len());
        let loaded: Vec<&str> = set.feeds.iter().map(|feed| feed.source.name).collect();
        assert_eq!(loaded, ["gtfs", "gtfs-l"]);
        let failed: Vec<(&str, &FetchError)> = set
            .failures
            .iter()
            .map(|(source, error)| (source.name, error))
            .collect();
        assert_eq!(
            failed,
            [
                ("gtfs-ace", &FetchError::TimedOut),
                ("gtfs-bdfm", &FetchError::TimedOut),
                ("gtfs-g", &FetchError::Other),
                ("gtfs-jz", &FetchError::TimedOut),
                ("gtfs-nqrw", &FetchError::TimedOut),
                ("gtfs-si", &FetchError::Http(503)),
            ]
        );
    }

    /// OUT-6: the reasons shown on the board.
    #[test]
    fn reasons() {
        assert_eq!(FetchError::TimedOut.to_string(), "timed out");
        assert_eq!(FetchError::Http(503).to_string(), "HTTP 503");
        assert_eq!(FetchError::NoConnection.to_string(), "no connection");
        assert_eq!(FetchError::BadData.to_string(), "bad data");
        assert!(
            FetchError::MissingCertificates
                .to_string()
                .contains("ca-certificates")
        );
    }

    /// OUT-6: client errors map to short reasons.
    #[test]
    fn classify_errors() {
        use std::io::{Error, ErrorKind};
        let cases = [
            (
                ureq::Error::Timeout(ureq::Timeout::Global),
                FetchError::TimedOut,
            ),
            (ureq::Error::StatusCode(503), FetchError::Http(503)),
            (ureq::Error::HostNotFound, FetchError::NoConnection),
            (ureq::Error::ConnectionFailed, FetchError::NoConnection),
            (
                ureq::Error::Io(Error::from(ErrorKind::ConnectionReset)),
                FetchError::NoConnection,
            ),
            (
                ureq::Error::Io(Error::from(ErrorKind::TimedOut)),
                FetchError::TimedOut,
            ),
            // How ureq reports a certificate rustls rejects.
            (
                ureq::Error::Io(Error::new(
                    ErrorKind::InvalidData,
                    rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer),
                )),
                FetchError::Tls,
            ),
            (
                ureq::Error::Io(Error::new(ErrorKind::InvalidData, "something else")),
                FetchError::NoConnection,
            ),
            (ureq::Error::BodyExceedsLimit(1), FetchError::BadData),
            (ureq::Error::TooManyRedirects, FetchError::BadData),
            (
                ureq::Error::RequireHttpsOnly("http://example.com/".to_owned()),
                FetchError::Other,
            ),
        ];
        for (error, expected) in cases {
            let shown = error.to_string();
            assert_eq!(classify(error), expected, "{shown}");
        }
    }

    /// OUT-6: a failed secure connection on a system without CA certificates says so;
    /// otherwise it's a general TLS failure.
    #[test]
    fn tls_failures() {
        assert_eq!(tls_failure(true), FetchError::MissingCertificates);
        assert_eq!(tls_failure(false), FetchError::Tls);
    }

    /// The development and CI machines have CA certificates, so a TLS error there is
    /// a general one.
    #[test]
    fn this_system_has_certificates() {
        assert!(!system_has_no_certificates());
    }

    /// The HTTP client, talking to a local server ([`serve`](http::serve)).
    mod http {
        use std::io::{BufRead as _, BufReader, Write as _};
        use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::Instant;

        use super::*;

        /// How long a test request may take. Long enough for a slow CI machine, short
        /// enough that a test that goes wrong fails rather than hangs.
        const TEST_TIMEOUT: Duration = Duration::from_secs(5);

        /// A client configured as [`agent`] is, with the differences the local server
        /// needs: plain `http://` allowed, `timeout` instead of [`TIMEOUT`], and no
        /// proxy, even if the environment names one. Redirects are still refused.
        fn test_agent(timeout: Duration) -> ureq::Agent {
            agent_config(timeout)
                .https_only(false)
                .proxy(None)
                .build()
                .new_agent()
        }

        /// The real client speaks only HTTPS and follows no redirects.
        #[test]
        fn real_client_settings() {
            let agent = agent();
            assert!(agent.config().https_only());
            assert_eq!(agent.config().max_redirects(), 0);
            assert_eq!(agent.config().timeouts().global, Some(TIMEOUT));
        }

        /// The real client refuses a plain `http://` URL without connecting.
        #[test]
        fn real_client_refuses_plain_http() {
            let hits = Arc::new(AtomicUsize::new(0));
            let counter = Arc::clone(&hits);
            let address = serve(move |stream| {
                counter.fetch_add(1, Ordering::SeqCst);
                drop(stream);
            });
            let url = format!("http://{address}/feed");
            let result = fetch_bytes(&agent(), &url, MAX_FEED_BYTES);
            assert_eq!(result, Err(FetchError::Other));
            assert_eq!(hits.load(Ordering::SeqCst), 0);
        }

        /// A redirect is an error, by its status, and isn't followed: the place it
        /// points to never hears from the client.
        #[test]
        fn redirect_not_followed() {
            let hits = Arc::new(AtomicUsize::new(0));
            let counter = Arc::clone(&hits);
            let target = serve(move |stream| {
                counter.fetch_add(1, Ordering::SeqCst);
                read_request(&stream);
            });
            let address = serve(move |mut stream| {
                read_request(&stream);
                let location = format!("Location: http://{target}/elsewhere\r\n");
                let headers = format!("{location}Content-Length: 0\r\n");
                let _ = stream.write_all(head("302 Found", &headers).as_bytes());
            });
            assert_eq!(get(address, "/feed"), Err(FetchError::Http(302)));
            assert_eq!(hits.load(Ordering::SeqCst), 0);
        }

        /// Starts a server on a free local port that hands each connection to
        /// `handle`, one at a time, and returns its address. The server runs until
        /// the tests end.
        pub(super) fn serve(handle: impl Fn(TcpStream) + Send + 'static) -> SocketAddr {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    handle(stream);
                }
            });
            address
        }

        /// Reads an HTTP request's head from `stream` and returns its path.
        fn read_request(stream: &TcpStream) -> String {
            let mut reader = BufReader::new(stream);
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 0) && line != "\r\n" {
                line.clear();
            }
            first.split(' ').nth(1).unwrap_or_default().to_owned()
        }

        /// The head of a response with `status` (such as `200 OK`) and `headers`
        /// (each ending in CRLF), which closes the connection afterwards.
        fn head(status: &str, headers: &str) -> String {
            format!("HTTP/1.1 {status}\r\n{headers}Connection: close\r\n\r\n")
        }

        /// A server that answers every request with `status` and `body`.
        fn serve_body(status: &'static str, body: Vec<u8>) -> SocketAddr {
            serve(move |mut stream| {
                read_request(&stream);
                let head = head(status, &format!("Content-Length: {}\r\n", body.len()));
                // The client may hang up early; that's its business.
                let _ = stream
                    .write_all(head.as_bytes())
                    .and_then(|()| stream.write_all(&body));
            })
        }

        /// `len` bytes that aren't all the same.
        fn bytes(len: usize) -> Vec<u8> {
            (0..len).map(|i| u8::try_from(i % 251).unwrap()).collect()
        }

        /// Fetches `path` from the server at `address` over plain HTTP, as a trip feed.
        fn get(address: SocketAddr, path: &str) -> Result<Vec<u8>, FetchError> {
            get_limited(address, path, MAX_FEED_BYTES)
        }

        /// Fetches `path` from the server at `address` over plain HTTP, accepting at
        /// most `limit` bytes.
        fn get_limited(address: SocketAddr, path: &str, limit: u64) -> Result<Vec<u8>, FetchError> {
            fetch_bytes(
                &test_agent(TEST_TIMEOUT),
                &format!("http://{address}{path}"),
                limit,
            )
        }

        /// A server that answers every request with a chunked body of `len` bytes, in
        /// 64 KiB chunks, without saying its length up front.
        fn serve_chunked(len: usize) -> SocketAddr {
            serve(move |mut stream| {
                read_request(&stream);
                let mut send = || -> std::io::Result<()> {
                    let head = head("200 OK", "Transfer-Encoding: chunked\r\n");
                    stream.write_all(head.as_bytes())?;
                    let body = bytes(len);
                    for chunk in body.chunks(64 * 1024) {
                        write!(stream, "{:x}\r\n", chunk.len())?;
                        stream.write_all(chunk)?;
                        stream.write_all(b"\r\n")?;
                    }
                    stream.write_all(b"0\r\n\r\n")
                };
                // The client hangs up when it has had enough.
                let _ = send();
            })
        }

        /// A successful response's body arrives whole.
        #[test]
        fn body() {
            let body = bytes(2 * 1024 * 1024);
            let address = serve_body("200 OK", body.clone());
            assert!(get(address, "/feed").unwrap() == body);
        }

        /// A response that says up front that it's over the limit is bad data, without
        /// waiting for its body: this server never sends one.
        #[test]
        fn content_length_over_limit() {
            let address = serve(|mut stream| {
                read_request(&stream);
                let length = format!("Content-Length: {}\r\n", MAX_FEED_BYTES + 1);
                let _ = stream.write_all(head("200 OK", &length).as_bytes());
                std::thread::sleep(TEST_TIMEOUT);
            });
            assert_eq!(get(address, "/feed"), Err(FetchError::BadData));
        }

        /// A response that doesn't say its length is cut off at the limit, as bad data.
        /// One of exactly the limit is fine.
        #[test]
        fn chunked_over_limit() {
            let limit = usize::try_from(MAX_FEED_BYTES).unwrap();
            let address = serve_chunked(limit + 1);
            assert_eq!(get(address, "/feed"), Err(FetchError::BadData));
            let address = serve_chunked(limit);
            assert_eq!(get(address, "/feed").map(|body| body.len()), Ok(limit));
        }

        /// The alerts feed has a higher limit than trip feeds: a response between the
        /// two is fine for alerts, and too much for a trip feed.
        #[test]
        fn alerts_limit() {
            let body = bytes(6 * 1024 * 1024);
            let address = serve_body("200 OK", body.clone());
            let alerts = get_limited(address, "/alerts", MAX_ALERTS_BYTES);
            assert!(alerts.unwrap() == body);
            assert_eq!(get(address, "/feed"), Err(FetchError::BadData));
        }

        /// ARR-2, OUT-6: an error status is its reason.
        #[test]
        fn error_status() {
            let address = serve_body("503 Service Unavailable", Vec::new());
            assert_eq!(get(address, "/feed"), Err(FetchError::Http(503)));
        }

        /// OUT-6: a secure connection to a server that doesn't speak TLS fails as one,
        /// not as no connection.
        #[test]
        fn not_tls() {
            let address = serve(|mut stream| {
                // Read some of the client's greeting, and answer in plain HTTP.
                let _ = stream.set_read_timeout(Some(TEST_TIMEOUT));
                let mut greeting = [0; 1024];
                let _ = std::io::Read::read(&mut stream, &mut greeting);
                let _ = stream.write_all(head("400 Bad Request", "").as_bytes());
                // Then wait for the client to hang up. Closing with part of its
                // greeting unread would reset the connection, and on Windows the
                // client sees the reset before the answer.
                let _ = stream.shutdown(Shutdown::Write);
                let _ = std::io::copy(&mut stream, &mut std::io::sink());
            });
            let url = format!("https://{address}/feed");
            let result = fetch_bytes(&test_agent(TEST_TIMEOUT), &url, MAX_FEED_BYTES);
            assert_eq!(result, Err(FetchError::Tls));
        }

        /// OUT-6: a server that isn't there is no connection.
        #[test]
        fn closed_port() {
            let address = TcpListener::bind("127.0.0.1:0")
                .unwrap()
                .local_addr()
                .unwrap();
            // The listener is dropped already, so nothing listens there now.
            assert_eq!(get(address, "/feed"), Err(FetchError::NoConnection));
        }

        /// ARR-1, OUT-6: a server that never answers is cut off by the timeout.
        #[test]
        fn timeout() {
            let address = serve(|stream| {
                read_request(&stream);
                // Keep the connection open, saying nothing, until long after the
                // client gives up.
                std::thread::sleep(TEST_TIMEOUT);
                drop(stream);
            });
            let agent = test_agent(Duration::from_millis(300));
            let started = Instant::now();
            let url = format!("http://{address}/feed");
            let result = fetch_bytes(&agent, &url, MAX_FEED_BYTES);
            assert_eq!(result, Err(FetchError::TimedOut));
            assert!(started.elapsed() < TEST_TIMEOUT, "{:?}", started.elapsed());
        }
    }
}
