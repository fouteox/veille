//! The compiled dashboard, inside the program.
use axum::Router;

/// The page and its files, compressed at compile time. The address of a file in `immutable` changes with its
/// content, so a browser never asks for it again. It checks the others each time.
#[cfg(dashboard)]
pub fn router() -> Router {
    use axum::{
        http::{HeaderValue, StatusCode, header::CACHE_CONTROL},
        response::Redirect,
        routing::{any, get},
    };
    use static_serve::{embed_asset, embed_assets};
    use tower_http::set_header::SetResponseHeaderLayer;

    embed_assets!(
        "dashboard/build",
        compress = true,
        ignore_paths = ["index.html"],
        cache_busted_paths = ["_app/immutable"]
    );
    // The page draws every address that is not a file.
    let page = embed_asset!("dashboard/build/index.html", compress = true);
    static_router()
        // The page can do it too, but only once its script has run and has asked for what this address shows.
        .route("/", get(Redirect::temporary("/issues")))
        // An old page must not take the new one for its script.
        .route("/_app/{*path}", any(StatusCode::NOT_FOUND))
        .fallback_service(page)
        .layer(SetResponseHeaderLayer::if_not_present(
            CACHE_CONTROL,
            HeaderValue::from_static("no-cache"),
        ))
}

/// Used by the other version of `router`.
#[cfg(not(dashboard))]
use static_serve as _;

/// The tests do not need the dashboard. A release does, and `build.rs` checks it.
#[cfg(not(dashboard))]
pub fn router() -> Router {
    Router::new().fallback(async || {
        "The dashboard is not in this program: run \"npm run build\" in the folder dashboard, then compile again.\n"
    })
}
