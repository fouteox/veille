//! What the dashboard reads, and its only action: telling where an issue stands.
use super::at_most;
use crate::{
    protocol::CLIENT_TIMEOUT,
    storage::{
        Chart, Curve, IssuePage, List, Order, Period, Rows, RunKind, State as IssueState, Storage,
        TraceEvent, Traffic,
    },
};
use anyhow::Result;
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, patch},
};
use serde::Deserialize;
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

type Store = State<Arc<Storage>>;
type Answer<T> = Result<Json<T>, StatusCode>;

pub fn router(storage: Arc<Storage>) -> Router {
    // The only body that a browser sends.
    let choice = patch(choose).layer(TimeoutLayer::with_status_code(
        StatusCode::REQUEST_TIMEOUT,
        CLIENT_TIMEOUT,
    ));
    let reads = Router::new()
        .route("/issues", get(issues))
        .route("/issues/{id}", get(issue).merge(choice))
        .route("/runs/{kind}/{key}", get(runs))
        .route("/charts/{curve}", get(chart))
        .route("/traces/{id}", get(trace))
        .route("/traffic", get(traffic))
        .route("/{list}", get(list));
    let compression = CompressionLayer::new()
        .quality(CompressionLevel::Fastest)
        .compress_when(DefaultPredicate::new().and(SizeAbove::new(MIN_COMPRESSED)));
    at_most(READERS, StatusCode::TOO_MANY_REQUESTS, reads)
        .layer(compression)
        .with_state(storage)
}

/// The storage failed, and not the server: the browser can try again.
fn stored<T>(result: Result<T>) -> Result<T, StatusCode> {
    result.map_err(|error| {
        error!("the storage did not answer: {error:#}");
        StatusCode::BAD_GATEWAY
    })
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
struct Choice {
    state: IssueState,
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

async fn issues(State(storage): Store, Query(filter): Query<Filter>) -> Answer<Rows> {
    stored(storage.issues(filter.state).await).map(Json)
}

async fn issue(
    State(storage): Store,
    Path(id): Path<u32>,
    Query(span): Query<Span>,
) -> Answer<IssuePage> {
    let page = stored(storage.issue(id, span.period).await)?;
    page.map(Json).ok_or(StatusCode::NOT_FOUND)
}

async fn choose(
    State(storage): Store,
    Path(id): Path<u32>,
    Json(choice): Json<Choice>,
) -> StatusCode {
    match stored(storage.choose(id, choice.state).await) {
        Ok(true) => StatusCode::NO_CONTENT,
        Ok(false) => StatusCode::NOT_FOUND,
        Err(status) => status,
    }
}

async fn list(
    State(storage): Store,
    Path(list): Path<List>,
    Query(span): Query<Span>,
) -> Answer<Rows> {
    stored(storage.list(list, span.period).await).map(Json)
}

async fn runs(
    State(storage): Store,
    Path((kind, key)): Path<(RunKind, u64)>,
    Query(sorted): Query<Sorted>,
) -> Answer<Rows> {
    let runs = storage.runs(kind, key, sorted.order, sorted.period).await;
    stored(runs).map(Json)
}

async fn chart(
    State(storage): Store,
    Path(curve): Path<Curve>,
    Query(subject): Query<Subject>,
) -> Answer<Chart> {
    if !curve.accepts(subject.key) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let chart = storage.chart(curve, subject.key, subject.period).await;
    stored(chart).map(Json)
}

async fn trace(State(storage): Store, Path(id): Path<u64>) -> Answer<Vec<TraceEvent>> {
    stored(storage.trace(id).await).map(Json)
}

async fn traffic(State(storage): Store) -> Answer<Traffic> {
    stored(storage.traffic().await).map(Json)
}
