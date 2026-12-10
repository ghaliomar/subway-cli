//! Downloads for the maintenance commands.

use std::sync::Arc;
use std::time::Duration;

use anyhow::bail;
use jiff::Timestamp;

/// How long a download may take in all. The largest, the static GTFS zip, is about
/// 6 MB.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(120);

/// The largest download accepted, well above the GTFS zip's size, so a wrong URL can't
/// fill memory.
const DOWNLOAD_LIMIT: u64 = 100 * 1024 * 1024;

/// A downloaded file.
pub struct Download {
    /// The file's contents.
    pub body: Vec<u8>,
    /// When the server says the file last changed (its `Last-Modified` header), if it
    /// says and the date parses.
    pub last_modified: Option<Timestamp>,
}

/// Downloads `url` over HTTPS.
pub fn download(url: &str) -> anyhow::Result<Vec<u8>> {
    Ok(fetch(url)?.body)
}

/// Downloads `url` over HTTPS, keeping the date it last changed.
///
/// TLS is set up as in the `subway` binary: rustls with the aws-lc-rs crypto provider,
/// and certificates checked by the operating system's own verifier, so no root
/// certificate list is bundled. As there, only HTTPS is spoken and redirects aren't
/// followed: none of the sources redirects, and following one would let whoever
/// answers send the request to any host, over plain HTTP too.
pub fn fetch(url: &str) -> anyhow::Result<Download> {
    fetch_with(&agent_config().build().new_agent(), url)
}

/// The download client's configuration.
fn agent_config() -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    let crypto = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(crypto)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        // A redirect comes back as the response itself, which fetch_with refuses.
        .max_redirects(0)
        .timeout_global(Some(DOWNLOAD_TIMEOUT))
}

/// Downloads `url` with `agent`. Any status but success is an error.
fn fetch_with(agent: &ureq::Agent, url: &str) -> anyhow::Result<Download> {
    let mut response = agent.get(url).call()?;
    // The client reports 4xx and 5xx itself; this catches redirects, which it returns
    // unfollowed.
    let status = response.status();
    if !status.is_success() {
        bail!(
            "HTTP {}, where the file was expected (redirects aren't followed)",
            status.as_u16()
        );
    }
    let last_modified = response
        .headers()
        .get("last-modified")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            jiff::fmt::rfc2822::DateTimeParser::new()
                .parse_timestamp(value)
                .ok()
        });
    let body = response
        .body_mut()
        .with_config()
        .limit(DOWNLOAD_LIMIT)
        .read_to_vec()?;
    Ok(Download {
        body,
        last_modified,
    })
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// Starts a server on a free local port that hands each connection to `handle`,
    /// after reading the request's head, and returns its address.
    fn serve(handle: impl Fn(TcpStream) + Send + 'static) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 0) && line != "\r\n" {
                    line.clear();
                }
                handle(stream);
            }
        });
        address
    }

    /// The real client speaks only HTTPS and follows no redirects.
    #[test]
    fn client_settings() {
        let agent = agent_config().build().new_agent();
        assert!(agent.config().https_only());
        assert_eq!(agent.config().max_redirects(), 0);
    }

    /// A redirect is an error that names its status, and the place it points to never
    /// hears from the client. (The local server speaks plain HTTP, so this client
    /// allows it; nothing else differs.)
    #[test]
    fn redirect_not_followed() {
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&hits);
        let target = serve(move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        let address = serve(move |mut stream| {
            let response = format!(
                "HTTP/1.1 302 Found\r\nLocation: http://{target}/elsewhere\r\n\
                 Content-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(response.as_bytes());
        });
        let agent = agent_config()
            .https_only(false)
            .proxy(None)
            .build()
            .new_agent();
        let error = fetch_with(&agent, &format!("http://{address}/file"))
            .err()
            .unwrap();
        assert!(error.to_string().starts_with("HTTP 302"), "{error}");
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }
}
