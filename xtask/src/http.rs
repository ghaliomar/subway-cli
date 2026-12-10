//! Downloads for the maintenance commands.

use std::sync::Arc;
use std::time::Duration;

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
/// certificate list is bundled.
pub fn fetch(url: &str) -> anyhow::Result<Download> {
    let crypto = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(crypto)
        .build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(DOWNLOAD_TIMEOUT))
        .build()
        .new_agent();
    let mut response = agent.get(url).call()?;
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
