//! The password of the dashboard and the key of the relays, in the header `Authorization`.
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

pub const ACCOUNT: &str = "veille";

pub fn dashboard(router: Router, password: &SecretString) -> Router {
    let account = STANDARD.encode(format!("{ACCOUNT}:{}", password.expose_secret()));
    require(router, format!("Basic {account}"), "Basic realm=\"Veille\"")
}

pub fn relays(router: Router, key: &SecretString) -> Router {
    require(router, format!("Bearer {}", key.expose_secret()), "Bearer")
}

/// The time of the comparison tells nothing about the secret.
fn require(router: Router, expected: String, challenge: &'static str) -> Router {
    let expected: Arc<[u8]> = expected.into_bytes().into();
    let check = move |request: &mut Request<Body>| {
        let mut given = request.headers().get_all(header::AUTHORIZATION).iter();
        let first = given.next().filter(|_| given.next().is_none());
        if first.is_some_and(|value| value.as_bytes().ct_eq(&expected).into()) {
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
