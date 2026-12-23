//! The server to reach, named by the settings.
use crate::{
    certificate,
    cli::Settings,
    network::direct_client,
    protocol::{BATCHES_PATH, SERVER_NAME},
    secret_file::parse_key,
};
use anyhow::{Context, Result, anyhow, ensure};
use axum::http::uri::Authority;
use reqwest::{
    Certificate, ClientBuilder,
    dns::{Addrs, Name, Resolve, Resolving},
};
use rustls::{
    RootCertStore,
    pki_types::{CertificateDer, pem::PemObject},
};
use secrecy::ExposeSecret;
use std::sync::Arc;

const PORT: u16 = 8443;

pub(super) struct Target {
    pub endpoint: String,
    pub key: String,
    authority: Certificate,
    /// Resolved again at each connection.
    pub address: String,
}

impl Target {
    pub fn from_settings(settings: &Settings) -> Result<Self> {
        let server = settings.server.as_ref().context("VEILLE_SERVER: missing")?;
        let key = settings.key.as_ref().context("VEILLE_KEY: missing")?;
        let authority = settings.ca.as_ref().context("VEILLE_CA: missing")?;
        Self::new(server, key.expose_secret(), authority)
    }

    fn new(server: &str, key: &str, authority: &str) -> Result<Self> {
        let expected = "VEILLE_SERVER: expected host or host:port";
        let address = server.parse::<Authority>().context(expected)?;
        let host = address.host();
        let port = if host == server {
            PORT
        } else {
            address.port_u16().unwrap_or(0)
        };
        ensure!(!host.is_empty() && port != 0, expected);
        Ok(Self {
            endpoint: format!("https://{SERVER_NAME}:{port}{BATCHES_PATH}"),
            key: parse_key(key).context("VEILLE_KEY")?,
            authority: parse_authority(authority)
                .map_err(|_| anyhow!("VEILLE_CA: invalid certificate"))?,
            address: format!("{host}:{port}"),
        })
    }

    /// Only trusts the authority of this installation.
    pub fn client(&self) -> ClientBuilder {
        direct_client()
            .https_only(true)
            .tls_certs_only([self.authority.clone()])
            .dns_resolver(Arc::new(FixedAddress(self.address.clone())))
    }
}

/// reqwest only checks a certificate when it builds a client, without saying which one it refuses.
fn parse_authority(text: &str) -> Result<Certificate> {
    let pem = certificate::from_body("CERTIFICATE", &certificate::body(text));
    let der = CertificateDer::from_pem_slice(pem.as_bytes())?;
    let certificate = Certificate::from_der(&der)?;
    RootCertStore::empty().add(der)?;
    Ok(certificate)
}

/// Reaches the server at its address, but always checks the name in its certificate.
struct FixedAddress(String);

impl Resolve for FixedAddress {
    fn resolve(&self, _: Name) -> Resolving {
        let address = self.0.clone();
        Box::pin(async move {
            let found = tokio::net::lookup_host(address).await?;
            Ok(Box::new(found.collect::<Vec<_>>().into_iter()) as Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A throwaway authority without its key: only its reading is checked here.
    const CA: &str = "MIIBdzCCAR2gAwIBAgIUNGrTtkE8tFwEsbozjG5X0E0CneEwCgYIKoZIzj0EAwIwETEPMA0GA1UEAwwGVmVpbGxl\
        MB4XDTI2MTIyMjA4NDIzN1oXDTM2MTIxOTA4NDIzN1owETEPMA0GA1UEAwwGVmVpbGxlMFkwEwYHKoZIzj0CAQYI\
        KoZIzj0DAQcDQgAEuCQcmk72tQ9xtdKB7FAZdHHpcjDG48dVpu5i20tmlgfTZs2fKW9jy3lInf4Tedcp+siCHhch\
        lqpnRg0iBZ81b6NTMFEwHQYDVR0OBBYEFCHldmptrApWj1+uilW/LgNew2eJMB8GA1UdIwQYMBaAFCHldmptrApW\
        j1+uilW/LgNew2eJMA8GA1UdEwEB/wQFMAMBAf8wCgYIKoZIzj0EAwIDSAAwRQIgHN6x1ISJvu5Mg8Lv1+DaCSRh\
        61n+lzDYph3Xr2kaAFoCIQDvges4qt1MV2agBmF58GqT2h5Q77iXoL5AdDcOUWEWGg==";

    #[test]
    fn a_remote_server_keeps_the_name_of_its_certificate() {
        let key = "a".repeat(64);
        for (server, address, port) in [
            ("veille.internal", "veille.internal:8443", 8443),
            ("10.0.0.5:9443", "10.0.0.5:9443", 9443),
            ("[::1]:443", "[::1]:443", 443),
            ("[fd00::5]", "[fd00::5]:8443", 8443),
        ] {
            let target = Target::new(server, &key, CA).unwrap();
            assert_eq!(target.address, address);
            assert_eq!(target.endpoint, format!("https://veille:{port}/v1/batches"));
            assert_eq!(target.key, key);
            target.client().build().unwrap();
        }
        // As the file that holds it, too.
        Target::new("veille", &key, &certificate::from_body("CERTIFICATE", CA)).unwrap();
    }

    #[test]
    fn a_wrong_setting_is_named_without_its_value() {
        let key = "a".repeat(64);
        for (server, secret, ca, name) in [
            ("", &*key, CA, "VEILLE_SERVER"),
            (":8443", &key, CA, "VEILLE_SERVER"),
            ("veille:", &key, CA, "VEILLE_SERVER"),
            ("veille:port", &key, CA, "VEILLE_SERVER"),
            ("veille:0", &key, CA, "VEILLE_SERVER"),
            ("veille:99999", &key, CA, "VEILLE_SERVER"),
            // The last part would pass for a port.
            ("fd00::5", &key, CA, "VEILLE_SERVER"),
            ("ve ille", &key, CA, "VEILLE_SERVER"),
            ("https://veille", &key, CA, "VEILLE_SERVER"),
            ("veille", "secret", CA, "VEILLE_KEY"),
            ("veille", &key, "secret", "VEILLE_CA"),
            ("veille", &key, "c2VjcmV0", "VEILLE_CA"),
        ] {
            let error = Target::new(server, secret, ca).err().expect(server);
            assert!(error.to_string().starts_with(name), "{error}");
            assert!(!format!("{error:?}").contains("secret"));
        }
        let settings = Settings::from_args(&["--server", "veille"]);
        let error = Target::from_settings(&settings).err().unwrap();
        assert_eq!(error.to_string(), "VEILLE_KEY: missing");
    }
}
