use super::running::Running;
use hmac::{Hmac, KeyInit, Mac};
use laravel::{
    auth::{Authenticatable, events::UserAuthenticated},
    event::Event,
};
use serde::Serialize;
use sha2::Sha256;
use std::any::type_name;

pub(crate) async fn authenticated<U: Authenticatable>(event: Event<UserAuthenticated<U>>) {
    let config = laravel::config();
    let (Some(running), Some(key)) = (Running::current(), &config.app.key) else {
        return;
    };
    let user = fingerprint(key, type_name::<U>(), &event.user.auth_id());
    running.update(|entry| entry.trace.user = user.unwrap_or(0));
    running.share_trace();
}

/// Tells users apart without naming them: 64 bits of a HMAC under the key of the application. Without this key,
/// trying every account number gives nothing.
fn fingerprint(key: &str, kind: &str, id: &impl Serialize) -> Option<u64> {
    let mut hmac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).ok()?;
    hmac.update(kind.as_bytes());
    hmac.update(b":");
    hmac.update(&serde_json::to_vec(id).ok()?);
    let hash = hmac.finalize().into_bytes();
    hash.first_chunk().map(|bytes| u64::from_be_bytes(*bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::random;

    #[test]
    fn a_fingerprint_depends_on_the_key_the_type_and_the_account() {
        let [key, other_key] = [(); 2].map(|()| random().to_string());
        let user = fingerprint(&key, "app::User", &42).unwrap();
        assert_eq!(fingerprint(&key, "app::User", &42), Some(user));
        for other in [
            fingerprint(&other_key, "app::User", &42),
            fingerprint(&key, "app::Admin", &42),
            fingerprint(&key, "app::User", &43),
        ] {
            assert_ne!(other, Some(user));
        }
    }
}
