// SPDX-License-Identifier: AGPL-3.0-or-later
//! The one way out to the network: a POST of JSON to a profile, over `ureq` with `rustls`
//! (the `ring` provider) and the certificates of the system.

use std::sync::Arc;
use std::time::Duration;

/// The status, the headers (names in lower case) and the body of an answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Reply {
    /// An answer with `status` and `body` and no headers.
    pub fn new(status: u16, body: impl Into<String>) -> Reply {
        Reply {
            status,
            headers: Vec::new(),
            body: body.into(),
        }
    }

    /// The value of the header `name` (any case).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// A fault of the exchange itself, not a status: no connection, a broken one, a timeout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// The time of the profile ran out: the request is not sent again.
    pub timeout: bool,
    pub message: String,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl Failure {
    /// A broken or refused connection: the request may go again.
    pub fn broken(message: impl Into<String>) -> Failure {
        Failure {
            timeout: false,
            message: message.into(),
        }
    }
}

/// Sends a request. Tests put a stand-in here; the client checks the address before it
/// calls `post`.
pub trait Transport: Send + Sync {
    /// POST `body` to `url` with `headers`.
    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
        timeout_s: u64,
    ) -> Result<Reply, Failure>;
}

impl<T: Transport + ?Sized> Transport for std::sync::Arc<T> {
    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
        timeout_s: u64,
    ) -> Result<Reply, Failure> {
        (**self).post(url, headers, body, timeout_s)
    }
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

fn failure(e: ureq::Error) -> Failure {
    Failure {
        timeout: matches!(e, ureq::Error::Timeout(_)),
        message: e.to_string(),
    }
}

impl Transport for UreqTransport {
    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
        timeout_s: u64,
    ) -> Result<Reply, Failure> {
        let agent = UreqTransport::agent(timeout_s);
        let mut req = agent.post(url);
        for (k, v) in headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let mut resp = req.send(body).map_err(failure)?;
        let status = resp.status().as_u16();
        let headers = resp
            .headers()
            .iter()
            .map(|(k, v)| {
                (
                    k.as_str().to_ascii_lowercase(),
                    v.to_str().unwrap_or("").to_string(),
                )
            })
            .collect();
        let body = resp.body_mut().read_to_string().map_err(failure)?;
        Ok(Reply {
            status,
            headers,
            body,
        })
    }
}
