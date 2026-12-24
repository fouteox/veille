//! What every encrypted connection shares.
use crate::protocol::CLIENT_TIMEOUT;
use anyhow::Result;
use reqwest::{Client, ClientBuilder, redirect::Policy};
use rustls::{
    ClientConfig, RootCertStore,
    crypto::{CryptoProvider, aws_lc_rs},
};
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
pub fn direct_client() -> ClientBuilder {
    tls_provider();
    Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(CLIENT_TIMEOUT)
}

/// A client for the services of the user on the Internet.
pub fn public_client() -> Result<Client> {
    // The public authorities, in the program: the container image holds none.
    let public = webpki_roots::TLS_SERVER_ROOTS.iter().cloned();
    let tls = ClientConfig::builder_with_provider(tls_provider())
        .with_safe_default_protocol_versions()?
        .with_root_certificates(RootCertStore::from_iter(public))
        .with_no_client_auth();
    let client = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .tls_backend_preconfigured(tls);
    Ok(client.build()?)
}
