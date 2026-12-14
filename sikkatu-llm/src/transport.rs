// SPDX-License-Identifier: AGPL-3.0-or-later
//! The one way out to the network: a POST of JSON to a profile, over `ureq` with `rustls`
//! (the `ring` provider) and the certificates of the system.

use std::sync::Arc;
use std::time::Duration;

/// The status and the body of an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub body: String,
}

/// Sends a request. Tests put a stand-in here; the client checks the address before it
/// calls `post`.
pub trait Transport: Send + Sync {
    /// POST `body` to `url` with `headers`; an error is a fault of the exchange itself (no
    /// connection, a timeout), not a status.
    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
        timeout_s: u64,
    ) -> Result<Reply, String>;
}

/// The transport over the network.
pub struct UreqTransport;

impl UreqTransport {
    fn agent(timeout_s: u64) -> ureq::Agent {
        // `ring` builds on the tablet with the C compiler alone; `aws-lc-rs`, which rustls
        // now prefers for its post-quantum key exchange, needs more. The classic key
        // exchange of `ring` is what the API hosts accept today.
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let roots: Vec<ureq::tls::Certificate<'static>> = rustls_native_certs::load_native_certs()
            .certs
            .into_iter()
            .map(|c| ureq::tls::Certificate::from_der(c.as_ref()).to_owned())
            .collect();
        let tls = ureq::tls::TlsConfig::builder()
            .unversioned_rustls_crypto_provider(provider)
            .root_certs(ureq::tls::RootCerts::Specific(Arc::new(roots)))
            .build();
        ureq::Agent::config_builder()
            .tls_config(tls)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(timeout_s)))
            .build()
            .into()
    }
}

impl Transport for UreqTransport {
    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
        timeout_s: u64,
    ) -> Result<Reply, String> {
        let agent = UreqTransport::agent(timeout_s);
        let mut req = agent.post(url);
        for (k, v) in headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let mut resp = req.send(body).map_err(|e| e.to_string())?;
        let status = resp.status().as_u16();
        let body = resp
            .body_mut()
            .read_to_string()
            .map_err(|e| e.to_string())?;
        Ok(Reply { status, body })
    }
}
