//! A certificate authority of this installation, and the certificate it signs at each start for the relays. No
//! browser sees them.
use crate::{protocol::SERVER_NAME, secret_file};
use anyhow::Result;
use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose,
    GeneralSubtree, IsCa, Issuer, KeyPair, KeyUsagePurpose, NameConstraints,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use std::path::Path;
use time::{Duration, OffsetDateTime};

const AUTHORITY: &str = "ca.pem";
const AUTHORITY_KEY: &str = "ca-key.pem";
const MAX_BYTES: u64 = 16 << 10;
const AUTHORITY_DAYS: i64 = 3650;
/// Much more than the gap between two renewals.
const DAYS: i64 = 90;

fn params(names: Vec<String>, days: i64) -> Result<CertificateParams, rcgen::Error> {
    let mut params = CertificateParams::new(names)?;
    let now = OffsetDateTime::now_utc();
    // A clock that is a little late on another machine must not refuse it.
    params.not_before = now - Duration::DAY;
    params.not_after = now + Duration::days(days);
    Ok(params)
}

/// It can only certify Veille.
/// Its name must never change: it links the certificates to the authorities that are already installed.
fn authority_params() -> Result<CertificateParams, rcgen::Error> {
    let mut params = params(Vec::new(), AUTHORITY_DAYS)?;
    params.distinguished_name = DistinguishedName::new();
    params.distinguished_name.push(DnType::CommonName, "Veille");
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    params.name_constraints = Some(NameConstraints {
        permitted_subtrees: vec![GeneralSubtree::DnsName(SERVER_NAME.into())],
        excluded_subtrees: Vec::new(),
    });
    Ok(params)
}

/// Created at the first start. The key first: without a certificate, both are made again.
pub fn prepare() -> Result<()> {
    if !Path::new(AUTHORITY).exists() {
        let key = KeyPair::generate()?;
        secret_file::write(Path::new(AUTHORITY_KEY), &key.serialize_pem())?;
        let authority = authority_params()?.self_signed(&key)?;
        secret_file::write(Path::new(AUTHORITY), &authority.pem())?;
    }
    Ok(())
}

pub fn authority() -> Result<String> {
    secret_file::read_text(Path::new(AUTHORITY), MAX_BYTES)
}

/// A new certificate, whose key never leaves the memory.
pub fn issue() -> Result<(CertificateDer<'static>, PrivateKeyDer<'static>)> {
    let key = secret_file::read_text(Path::new(AUTHORITY_KEY), MAX_BYTES)?;
    let authority = Issuer::new(authority_params()?, KeyPair::from_pem(&key)?);
    let mut params = params(vec![SERVER_NAME.into()], DAYS)?;
    params.use_authority_key_identifier_extension = true;
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let key = KeyPair::generate()?;
    let certificate = params.signed_by(&key, &authority)?;
    let key = PrivatePkcs8KeyDer::from(key.serialize_der());
    Ok((certificate.der().clone(), key.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::tls_provider;
    use rustls::{
        CertificateError, Error, RootCertStore,
        client::{WebPkiServerVerifier, danger::ServerCertVerifier},
        pki_types::UnixTime,
    };

    /// An application machine trusts this authority: stolen, its key must not pass for another site.
    #[test]
    fn the_authority_can_only_certify_veille() {
        let key = KeyPair::generate().unwrap();
        let authority = authority_params().unwrap();
        let mut roots = RootCertStore::empty();
        let certificate = authority.self_signed(&key).unwrap();
        roots.add(certificate.der().clone()).unwrap();
        let verifier =
            WebPkiServerVerifier::builder_with_provider(roots.into(), tls_provider()).build();
        let verifier = verifier.unwrap();
        let issuer = Issuer::new(authority, key);
        let verify = |name: &'static str| {
            let certified = params(vec![name.into()], DAYS).unwrap();
            let key = KeyPair::generate().unwrap();
            let certificate = certified.signed_by(&key, &issuer).unwrap();
            let name = name.try_into().unwrap();
            verifier.verify_server_cert(certificate.der(), &[], &name, &[], UnixTime::now())
        };
        verify(SERVER_NAME).unwrap();
        let refused = verify("bank.test").unwrap_err();
        assert!(
            matches!(
                refused,
                Error::InvalidCertificate(CertificateError::Other(_))
            ),
            "{refused}"
        );
    }
}
