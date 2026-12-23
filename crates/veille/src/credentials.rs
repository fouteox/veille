//! Who may enter: the password of the dashboard, and the key of the relays. Both are created at the first start.
use crate::{certificate, secret_file};
use anyhow::{Result, ensure};
use secrecy::{ExposeSecret, SecretString};
use std::path::Path;

const PASSWORD: &str = "password";
const RELAY_KEY: &str = "relay.key";
const MIN_PASSWORD: usize = 16;

pub fn prepare() -> Result<()> {
    for path in [PASSWORD, RELAY_KEY].map(Path::new) {
        if !path.exists() {
            secret_file::write(path, &secret_file::random_key()?)?;
        }
    }
    Ok(())
}

/// Ours, unless the installation has chosen one.
pub fn password(chosen: Option<&SecretString>) -> Result<SecretString> {
    let Some(chosen) = chosen else {
        return Ok(secret_file::read_key(Path::new(PASSWORD))?.into());
    };
    // Nothing limits the attempts: the length alone must be enough.
    ensure!(
        chosen.expose_secret().chars().count() >= MIN_PASSWORD,
        "VEILLE_PASSWORD: expected at least {MIN_PASSWORD} characters"
    );
    Ok(chosen.clone())
}

pub fn relay_key() -> Result<SecretString> {
    Ok(secret_file::read_key(Path::new(RELAY_KEY))?.into())
}

/// What opens Veille to a relay. The certificate authority fits on one line.
pub fn relay_access() -> Result<[(&'static str, SecretString); 2]> {
    let pem = certificate::authority()?;
    let body = pem.lines().filter(|line| !line.starts_with("-----"));
    Ok([
        ("VEILLE_KEY", relay_key()?),
        ("VEILLE_CA", body.collect::<String>().into()),
    ])
}

/// All that a relay needs, as an environment file.
pub fn relay_env(host: &str) -> Result<String> {
    let mut lines = vec![format!("VEILLE_SERVER={host}")];
    for (name, value) in relay_access()? {
        lines.push(format!("{name}={}", value.expose_secret()));
    }
    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chosen_password_is_long_and_never_shown() {
        let password = |text: String| password(Some(&text.into()));
        let long = password("é".repeat(16)).unwrap();
        assert_eq!(long.expose_secret(), "é".repeat(16));
        let error = password("short-password!".into()).unwrap_err();
        assert!(!format!("{error:?}").contains("short"));
    }
}
