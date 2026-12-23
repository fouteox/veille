//! The password of the dashboard, the key of the relays and the token of the assistants, in the header `Authorization`.
use crate::credentials;
use axum::{
    Router,
    body::Body,
    http::{HeaderValue, Request, Response, StatusCode, header},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use secrecy::{ExposeSecret, SecretString};
use std::sync::Arc;
use subtle::ConstantTimeEq;
use tower_http::validate_request::ValidateRequestHeaderLayer;
use tracing::error;

pub const ACCOUNT: &str = "veille";

pub fn dashboard(router: Router, password: &SecretString) -> Router {
    let account = STANDARD.encode(format!("{ACCOUNT}:{}", password.expose_secret()));
    let expected = format!("Basic {account}");
    require(
        router,
        move |given| same(given, &expected),
        "Basic realm=\"Veille\"",
    )
}

pub fn relays(router: Router, key: &SecretString) -> Router {
    let expected = bearer(key);
    require(router, move |given| same(given, &expected), "Bearer")
}

/// Their token is read each time: a command creates or revokes it while Veille runs.
pub fn assistants(router: Router, chosen: Option<SecretString>) -> Router {
    let admits = move |given: &[u8]| {
        let key = credentials::assistant_key(chosen.as_ref()).unwrap_or_else(|error| {
            error!("the assistants cannot enter: {error:#}");
            None
        });
        key.is_some_and(|key| same(given, &bearer(&key)))
    };
    require(router, admits, "Bearer")
}

fn bearer(key: &SecretString) -> String {
    format!("Bearer {}", key.expose_secret())
}

/// The time of the comparison tells nothing about the secret.
fn same(given: &[u8], expected: &str) -> bool {
    given.ct_eq(expected.as_bytes()).into()
}

fn require(
    router: Router,
    admits: impl Fn(&[u8]) -> bool + Send + Sync + 'static,
    challenge: &'static str,
) -> Router {
    let admits = Arc::new(admits);
    let check = move |request: &mut Request<Body>| {
        let mut given = request.headers().get_all(header::AUTHORIZATION).iter();
        let first = given.next().filter(|_| given.next().is_none());
        if first.is_some_and(|value| admits(value.as_bytes())) {
            return Ok(());
        }
        let mut refusal = Response::new(Body::empty());
        *refusal.status_mut() = StatusCode::UNAUTHORIZED;
        let challenge = HeaderValue::from_static(challenge);
        refusal
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, challenge);
        Err(refusal)
    };
    router.layer(ValidateRequestHeaderLayer::custom(check))
}
