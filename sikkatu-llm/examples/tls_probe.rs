// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo run -p sikkatu-llm --example tls_probe -- URL`: one POST without a key through
//! the transport of the client (rustls with `ring`, the certificates of the system) and
//! the status it gets. An API without a key answers 401: the connection and its
//! certificate are what is checked.

use sikkatu_llm::{check_address, Transport, UreqTransport};

fn main() {
    let url = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "https://api.anthropic.com/v1/messages".to_string());
    if let Err(why) = check_address(&url, false) {
        eprintln!("tls_probe: {why}");
        std::process::exit(2);
    }
    // An empty store fails every https address with an unknown issuer: say it first.
    let roots = rustls_native_certs::load_native_certs().certs.len();
    println!("tls_probe: {roots} root certificates of the system");
    if roots == 0 {
        println!("tls_probe: none found; point SSL_CERT_FILE at the CA bundle of the system");
    }
    let headers = [("content-type".to_string(), "application/json".to_string())];
    match UreqTransport.post(&url, &headers, "{}", 30) {
        Ok(reply) => println!("tls_probe: {url} answered HTTP {}", reply.status),
        Err(e) => {
            println!("tls_probe: {url} failed: {e}");
            std::process::exit(1);
        }
    }
}
