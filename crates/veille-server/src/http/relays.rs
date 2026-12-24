//! What a relay sees: it sends its batches, and asks which ones are stored.
use super::{at_most, auth};
use crate::{
    ingest::{Admission, Intake, Unavailable},
    protocol::{BATCHES_PATH, CLIENT_TIMEOUT, CONTENT_TYPE, MAX_PLAIN, STORED_HEADER, decode_wire},
};
use axum::{
    Router,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, HeaderName, StatusCode, header},
    routing::{get, post},
};
use secrecy::SecretString;
use std::sync::Arc;
use tower_http::{limit::RequestBodyLimitLayer, timeout::TimeoutLayer};

/// Batches received together.
const SLOTS: usize = 8;

impl From<Unavailable> for StatusCode {
    fn from(_: Unavailable) -> Self {
        Self::SERVICE_UNAVAILABLE
    }
}

type Answer = (StatusCode, [(&'static str, String); 1]);

pub fn router(intake: Arc<Intake>, key: &SecretString) -> Router {
    auth::relays(routes(intake, SLOTS), key)
}

pub(super) fn routes(intake: Arc<Intake>, slots: usize) -> Router {
    let batches = Router::new().route(BATCHES_PATH, post(receive));
    at_most(slots, StatusCode::SERVICE_UNAVAILABLE, batches)
        // The announced size is checked first, without taking a slot.
        .layer(RequestBodyLimitLayer::new(MAX_PLAIN))
        .route(&format!("{BATCHES_PATH}/{{sender}}"), get(progress))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            CLIENT_TIMEOUT,
        ))
        .with_state(intake)
}

fn answer(intake: &Intake, status: StatusCode, sender: u64) -> Answer {
    let stored = intake.stored(sender).unwrap_or(0);
    (status, [(STORED_HEADER, stored.to_string())])
}

/// Whether the batch is compressed. An intermediary could read a repeated header in another way.
fn is_compressed(headers: &HeaderMap) -> Result<bool, StatusCode> {
    let values = |name: HeaderName| headers.get_all(name).iter().collect::<Vec<_>>();
    if values(header::CONTENT_TYPE) != [CONTENT_TYPE] {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    match values(header::CONTENT_ENCODING).as_slice() {
        [] => Ok(false),
        [encoding] if *encoding == "zstd" => Ok(true),
        _ => Err(StatusCode::UNSUPPORTED_MEDIA_TYPE),
    }
}

async fn receive(
    State(intake): State<Arc<Intake>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Answer, StatusCode> {
    let zstd = is_compressed(&headers)?;
    let batch = decode_wire(&body, zstd).ok_or(StatusCode::BAD_REQUEST)?;
    let sender = batch.sender;
    match intake.admit(batch)? {
        Admission::Admitted => Ok(answer(&intake, StatusCode::ACCEPTED, sender)),
        Admission::UnknownSender => {
            intake.recognize(sender).await?;
            Ok(answer(&intake, StatusCode::CONFLICT, sender))
        }
    }
}

/// The relay asks whether its admitted batches are stored, without sending anything.
async fn progress(
    State(intake): State<Arc<Intake>>,
    Path(sender): Path<u64>,
) -> Result<Answer, StatusCode> {
    if intake.stored(sender).is_some() {
        return Ok(answer(&intake, StatusCode::ACCEPTED, sender));
    }
    intake.recognize(sender).await?;
    Ok(answer(&intake, StatusCode::CONFLICT, sender))
}
