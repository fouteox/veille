//! What every encrypted connection shares.
use crate::protocol::CLIENT_TIMEOUT;
use rustls::crypto::{CryptoProvider, aws_lc_rs};
use std::sync::Arc;

/// reqwest reads the global provider of rustls.
pub fn tls_provider() -> Arc<CryptoProvider> {
    if CryptoProvider::get_default().is_none() {
        // Another thread can finish between the two calls.
        let _ = aws_lc_rs::default_provider().install_default();
    }
    CryptoProvider::get_default()
        .cloned()
        .unwrap_or_else(|| aws_lc_rs::default_provider().into())
}

/// A client that talks to one known server: no proxy, no redirect.
pub fn direct_client() -> reqwest::ClientBuilder {
    tls_provider();
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(CLIENT_TIMEOUT)
}
