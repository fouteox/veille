//! The two addresses of Veille: the dashboard for a browser, and the entry of the relays. The second one can be
//! open to the network without showing the first.
pub mod address;
mod api;
mod assets;
mod assistants;
mod auth;
mod listener;
mod live;
mod relays;
mod repositories;
#[cfg(test)]
mod tests;

use crate::{
    certificate::Authority,
    cli::Settings,
    credentials,
    ingest::{Counters, Intake},
    storage::Applications,
};
use anyhow::Result;
use axum::{
    BoxError, Router,
    error_handling::HandleErrorLayer,
    extract::Request,
    http::{HeaderName, HeaderValue, StatusCode, header},
    middleware::{Next, from_fn, map_response},
    response::{IntoResponse, Response},
    routing::get,
};
use repositories::Repositories;
use secrecy::SecretString;
use serde_json::json;
use std::sync::Arc;
use tokio::sync::watch;
use tower::{ServiceBuilder, limit::GlobalConcurrencyLimitLayer};
use tower_http::{csrf::CsrfLayer, set_header::SetResponseHeaderLayer};

/// The scripts are missing: the page of `SvelteKit` allows its own one by its hash. It also writes one style
/// attribute, on the text it reads aloud after a change of screen.
const CONTENT_SECURITY_POLICY: &str = "connect-src 'self'; img-src 'self'; style-src 'self'; \
    style-src-attr 'unsafe-inline'; font-src 'self'; object-src 'none'; frame-src 'none'; worker-src 'none'; frame-ancestors 'none'; base-uri 'none'; \
    form-action 'none'";

/// The dashboard over HTTP, because it does not leave the machine without a tunnel or a proxy that encrypts.
/// The relays over HTTPS, only when they are given an address. It first reads every
/// setting and opens every port: a wrong one stops the start.
pub async fn open(
    settings: &Settings,
    applications: Arc<Applications>,
    intake: Arc<Intake>,
) -> Result<impl Future<Output = Result<()>>> {
    let password = credentials::password(settings.password.as_ref())?;
    let dashboard = dashboard(
        applications,
        Repositories::new(settings)?,
        intake.counters.subscribe(),
        &password,
        settings.assistant_key.clone(),
    );
    let dashboard = listener::accept(address::open(settings).await?, dashboard, None);
    let mut relays = None;
    if let Some(address) = &settings.relay_listen {
        let router = relays::router(intake, &credentials::relay_key(settings.key.as_ref())?);
        let authority = Authority::open(settings.ca_key.as_ref())?;
        let listener = address::listen("VEILLE_RELAY_LISTEN", address).await?;
        let certificates = listener::certificates(authority)?;
        relays = Some(listener::accept(listener, router, Some(certificates)));
    }
    address::announce(settings).await?;
    Ok(async {
        match relays {
            Some(relays) => tokio::try_join!(dashboard, relays).map(drop),
            None => dashboard.await,
        }
    })
}

/// What a browser sees, and what a coding assistant reads next to it.
fn dashboard(
    applications: Arc<Applications>,
    repositories: Repositories,
    counters: watch::Receiver<Counters>,
    password: &SecretString,
    assistant_key: Option<SecretString>,
) -> Router {
    let live = Router::new()
        .route("/live", get(live::feed))
        .with_state(live::Live::new(counters));
    let api = api::router(applications.clone(), repositories)
        .merge(live)
        .fallback(async || StatusCode::NOT_FOUND)
        .layer(from_fn(refuse_other_sites))
        // Axum would say "no-cache" for the live totals, which allows to keep a copy.
        .layer(overriding(header::CACHE_CONTROL, "no-store"));
    let router = Router::new().nest("/api", api).merge(assets::router());
    auth::dashboard(router, password)
        .layer(CsrfLayer::new())
        .layer(map_response(describe_error))
        .merge(auth::assistants(
            assistants::router(applications),
            assistant_key,
        ))
        .layer(overriding(
            header::CONTENT_SECURITY_POLICY,
            CONTENT_SECURITY_POLICY,
        ))
        .layer(overriding(header::X_CONTENT_TYPE_OPTIONS, "nosniff"))
        .layer(overriding(header::REFERRER_POLICY, "no-referrer"))
        .layer(overriding(
            HeaderName::from_static("cross-origin-resource-policy"),
            "same-origin",
        ))
}

/// Only the pages of the dashboard call these addresses. The browser says which site a request comes from: none for an
/// address that someone types.
async fn refuse_other_sites(request: Request, next: Next) -> Response {
    let site = request.headers().get("sec-fetch-site");
    if site.is_some_and(|site| site != "same-origin" && site != "none") {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(request).await
}

fn overriding(name: HeaderName, value: &'static str) -> SetResponseHeaderLayer<HeaderValue> {
    SetResponseHeaderLayer::overriding(name, HeaderValue::from_static(value))
}

/// Every error, even that of a layer or an extractor, as `application/problem+json`.
async fn describe_error(response: Response) -> Response {
    let status = response.status();
    if !status.is_client_error() && !status.is_server_error() {
        return response;
    }
    let (mut parts, _) = response.into_parts();
    let problem = HeaderValue::from_static("application/problem+json");
    parts.headers.insert(header::CONTENT_TYPE, problem);
    parts.headers.remove(header::CONTENT_LENGTH);
    let body = json!({ "status": status.as_u16(), "title": status.canonical_reason() });
    Response::from_parts(parts, body.to_string().into())
}

/// Refuses at once what exceeds this number of requests together.
fn at_most<S: Clone + Send + Sync + 'static>(
    limit: usize,
    refusal: StatusCode,
    router: Router<S>,
) -> Router<S> {
    let limited = ServiceBuilder::new()
        .layer(HandleErrorLayer::new(async move |_: BoxError| refusal))
        .load_shed()
        .layer(GlobalConcurrencyLimitLayer::new(limit));
    router.layer(limited)
}
