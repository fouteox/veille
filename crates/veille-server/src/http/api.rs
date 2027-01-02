//! What the dashboard reads, and what it does: telling where an issue stands, erasing it, or erasing a user.
use super::{
    at_most,
    repositories::{Repositories, Repository},
};
use crate::{
    protocol::CLIENT_TIMEOUT,
    storage::{
        Application, Applications, Chart, Choice, Curve, IssueList, IssuePage, List, LogPage,
        Order, Period, Rows, RunKind, Search, State as IssueState, Storage, TraceEvent, Traffic,
    },
};
use anyhow::Result;
use axum::{
    Json, Router,
    extract::{FromRequestParts, Path, Query, State},
    http::{StatusCode, request::Parts},
    routing::{delete, get, patch},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tower_http::{
    CompressionLevel,
    compression::{
        CompressionLayer,
        predicate::{DefaultPredicate, Predicate, SizeAbove},
    },
    timeout::TimeoutLayer,
};
use tracing::error;

/// Reads admitted together. A screen asks for three: its list, its chart and the losses.
pub const READERS: usize = 12;
/// Below, an answer already fits in one packet. In bytes.
const MIN_COMPRESSED: u64 = 1024;

type Answer<T> = Result<Json<T>, StatusCode>;

/// The storage of the application that the address asks for, or else that of the first one.
struct Store(Arc<Storage>);

impl FromRequestParts<Arc<Applications>> for Store {
    type Rejection = StatusCode;

    async fn from_request_parts(
        parts: &mut Parts,
        applications: &Arc<Applications>,
    ) -> Result<Self, StatusCode> {
        let asked = Query::<Asked>::from_request_parts(parts, applications).await;
        let Query(Asked { app }) = asked.map_err(|_| StatusCode::BAD_REQUEST)?;
        let storage = match app {
            Some(id) => applications.get(id),
            None => Some(applications.first().clone()),
        };
        storage.map(Self).ok_or(StatusCode::NOT_FOUND)
    }
}

pub fn router(applications: Arc<Applications>, repositories: Repositories) -> Router {
    // The only body that a browser sends.
    let choice = patch(choose).layer(TimeoutLayer::with_status_code(
        StatusCode::REQUEST_TIMEOUT,
        CLIENT_TIMEOUT,
    ));
    let applications_list = Router::new()
        .route("/applications", get(list_applications))
        .with_state((applications.clone(), Arc::new(repositories)));
    let reads = Router::new()
        .route("/issues", get(issues))
        .route("/issues/{id}", get(issue).delete(erase_issue).merge(choice))
        .route("/users/{fingerprint}", delete(erase_user))
        .route("/log", get(log))
        .route("/runs/{kind}/{key}", get(runs))
        .route("/charts/{curve}", get(chart))
        .route("/traces/{id}", get(trace))
        .route("/traffic", get(traffic))
        .route("/{list}", get(list))
        .merge(applications_list);
    let compression = CompressionLayer::new()
        .quality(CompressionLevel::Fastest)
        .compress_when(DefaultPredicate::new().and(SizeAbove::new(MIN_COMPRESSED)));
    at_most(READERS, StatusCode::TOO_MANY_REQUESTS, reads)
        .layer(compression)
        .with_state(applications)
}

pub(super) fn stored<T>(result: Result<T>) -> Result<T, StatusCode> {
    result.map_err(|error| {
        error!("the storage did not answer: {error:#}");
        StatusCode::INTERNAL_SERVER_ERROR
    })
}

#[derive(Deserialize)]
struct Asked {
    app: Option<u32>,
}

#[derive(Deserialize)]
struct Span {
    #[serde(default)]
    period: Period,
}

#[derive(Deserialize)]
struct Filter {
    #[serde(default)]
    state: IssueState,
}

#[derive(Deserialize)]
struct Chosen {
    state: Choice,
}

#[derive(Deserialize)]
struct Sorted {
    #[serde(default)]
    period: Period,
    #[serde(default)]
    order: Order,
}

#[derive(Deserialize)]
struct Subject {
    #[serde(default)]
    period: Period,
    key: Option<u64>,
}

#[derive(Serialize)]
struct Followed {
    #[serde(flatten)]
    application: Application,
    /// None when nobody told where its code is.
    repository: Option<Repository>,
}

async fn list_applications(
    State((applications, repositories)): State<(Arc<Applications>, Arc<Repositories>)>,
) -> Json<Vec<Followed>> {
    let list = applications.list().await.into_iter();
    let list = list.map(|application| Followed {
        repository: repositories.of(&application).cloned(),
        application,
    });
    Json(list.collect())
}

async fn issues(Store(storage): Store, Query(filter): Query<Filter>) -> Answer<IssueList> {
    stored(storage.issues(filter.state).await).map(Json)
}

async fn issue(
    Store(storage): Store,
    Path(id): Path<u32>,
    Query(span): Query<Span>,
) -> Answer<IssuePage> {
    let page = stored(storage.issue(id, span.period).await)?;
    page.map(Json).ok_or(StatusCode::NOT_FOUND)
}

async fn choose(
    Store(storage): Store,
    Path(id): Path<u32>,
    Json(chosen): Json<Chosen>,
) -> StatusCode {
    changed(storage.choose(id, chosen.state).await)
}

async fn erase_issue(Store(storage): Store, Path(id): Path<u32>) -> StatusCode {
    changed(storage.erase_issue(id).await)
}

/// The fingerprint is written as a trace shows it. Zero is that of everyone who is not signed in.
async fn erase_user(Store(storage): Store, Path(fingerprint): Path<String>) -> StatusCode {
    match u64::from_str_radix(&fingerprint, 16) {
        Ok(user) if user != 0 => changed(storage.erase_user(user).await),
        _ => StatusCode::BAD_REQUEST,
    }
}

/// `found`: whether what to change exists.
fn changed(found: Result<bool>) -> StatusCode {
    match stored(found) {
        Ok(true) => StatusCode::NO_CONTENT,
        Ok(false) => StatusCode::NOT_FOUND,
        Err(status) => status,
    }
}

async fn list(
    State(applications): State<Arc<Applications>>,
    Store(storage): Store,
    Path(list): Path<List>,
    Query(span): Query<Span>,
) -> Answer<Rows> {
    // A loss is counted before anyone knows which application it comes from.
    let storage = match list {
        List::Losses => applications.first(),
        _ => &storage,
    };
    stored(storage.list(list, span.period).await).map(Json)
}

async fn runs(
    Store(storage): Store,
    Path((kind, key)): Path<(RunKind, u64)>,
    Query(sorted): Query<Sorted>,
) -> Answer<Rows> {
    let runs = storage.runs(kind, key, sorted.order, sorted.period).await;
    stored(runs).map(Json)
}

async fn chart(
    Store(storage): Store,
    Path(curve): Path<Curve>,
    Query(subject): Query<Subject>,
) -> Answer<Chart> {
    if !curve.accepts(subject.key) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let chart = storage.chart(curve, subject.key, subject.period).await;
    stored(chart).map(Json)
}

async fn trace(Store(storage): Store, Path(id): Path<u64>) -> Answer<Vec<TraceEvent>> {
    stored(storage.trace(id, true).await).map(Json)
}

async fn log(Store(storage): Store, Query(search): Query<Search>) -> Answer<LogPage> {
    stored(storage.log(search).await).map(Json)
}

async fn traffic(Store(storage): Store) -> Answer<Traffic> {
    stored(storage.traffic().await).map(Json)
}
