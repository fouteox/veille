//! Who may enter: the password of the dashboard and the key of the relays, created at the first start, and the token
//! of the coding assistants, created when someone asks for it.
use crate::{
    certificate::{self, Authority},
    cli::Settings,
    secret_file,
};
use anyhow::{Context, Result, ensure};
use secrecy::{ExposeSecret, SecretString};
use std::{fs, io, path::Path};

const PASSWORD: &str = "password";
const RELAY_KEY: &str = "relay.key";
const ASSISTANT_KEY: &str = "assistant.key";
const ASSISTANT_SETTING: &str = "VEILLE_ASSISTANT_KEY";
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

/// Ours, unless the installation has chosen one.
pub fn relay_key(chosen: Option<&SecretString>) -> Result<SecretString> {
    let key = match chosen {
        Some(chosen) => secret_file::parse_key(chosen.expose_secret()).context("VEILLE_KEY")?,
        None => secret_file::read_key(Path::new(RELAY_KEY))?,
    };
    Ok(key.into())
}

/// None while nobody asked for it, or once it is revoked. The one that the installation has chosen comes first.
pub fn assistant_key(chosen: Option<&SecretString>) -> Result<Option<SecretString>> {
    if let Some(chosen) = chosen {
        let key = secret_file::parse_key(chosen.expose_secret()).context(ASSISTANT_SETTING)?;
        return Ok(Some(key.into()));
    }
    let path = Path::new(ASSISTANT_KEY);
    if !path.try_exists()? {
        return Ok(None);
    }
    Ok(Some(secret_file::read_key(path)?.into()))
}

/// The same one each time: the assistants that already have it keep working.
pub fn admit_assistants(chosen: Option<&SecretString>) -> Result<SecretString> {
    if let Some(key) = assistant_key(chosen)? {
        return Ok(key);
    }
    let key = secret_file::random_key()?;
    secret_file::write(Path::new(ASSISTANT_KEY), &key)?;
    Ok(key.into())
}

/// False when nobody had asked for it: this may be the folder of another Veille.
pub fn revoke_assistants(chosen: Option<&SecretString>) -> Result<bool> {
    let revoked = match fs::remove_file(ASSISTANT_KEY) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        removed => removed.map(|()| true).context(ASSISTANT_KEY)?,
    };
    // Our own key is gone first: without the setting, it would open the access again.
    ensure!(
        chosen.is_none(),
        "{ASSISTANT_SETTING} still gives access: remove or change it, then restart Veille"
    );
    Ok(revoked)
}

/// What opens Veille to a relay.
pub fn relay_access(settings: &Settings) -> Result<[(&'static str, SecretString); 2]> {
    let authority = Authority::open(settings.ca_key.as_ref())?;
    Ok([
        ("VEILLE_KEY", relay_key(settings.key.as_ref())?),
        ("VEILLE_CA", certificate::body(authority.pem()).into()),
    ])
}

/// All that a relay needs, as an environment file.
pub fn relay_env(settings: &Settings, host: &str) -> Result<String> {
    let mut lines = vec![format!("VEILLE_SERVER={host}")];
    for (name, value) in relay_access(settings)? {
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
