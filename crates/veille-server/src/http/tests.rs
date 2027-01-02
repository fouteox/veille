//! What needs a single slot, or a paused clock. The folder `tests` checks the rest with the real program.
use super::*;
use crate::{
    ingest::testing,
    protocol::{BATCHES_PATH, Batch, CONTENT_TYPE, MAX_PLAIN, STORED_HEADER},
};
use axum::{
    body::{Body, Bytes},
    http::Request,
};
use futures_util::{FutureExt, stream};
use std::{convert::Infallible, io, pin::pin, slice, time::Duration};
use tokio::time::{Instant, timeout};
use tower::ServiceExt;

/// The only slot of these relays, and a sender already known.
async fn single_slot() -> (Arc<Intake>, Router) {
    let intake = Arc::new(testing::start(&testing::FragileStore::new(0)));
    intake.recognize(3).await.unwrap();
    (intake.clone(), relays::routes(intake, 1))
}

fn request(body: Body, encoding: Option<&str>) -> Request<Body> {
    let request = Request::post(BATCHES_PATH).header(header::CONTENT_TYPE, CONTENT_TYPE);
    let request = encoding.into_iter().fold(request, |request, encoding| {
        request.header(header::CONTENT_ENCODING, encoding)
    });
    request.body(body).unwrap()
}

/// Its status, and the number of the last batch that is stored.
async fn send(router: &Router, request: Request<Body>) -> (StatusCode, Option<String>) {
    let response = router.clone().oneshot(request).await.unwrap();
    let stored = response.headers().get(STORED_HEADER);
    let stored = stored.map(|stored| stored.to_str().unwrap().to_owned());
    (response.status(), stored)
}

#[tokio::test]
async fn the_format_of_a_batch_is_given_once() {
    let (_, router) = single_slot().await;
    let status = async |headers: &[(HeaderName, &'static str)]| {
        let mut request = Request::post(BATCHES_PATH).body(Body::from("x")).unwrap();
        for (name, value) in headers {
            let value = HeaderValue::from_static(value);
            request.headers_mut().append(name.clone(), value);
        }
        send(&router, request).await.0
    };
    let format = (header::CONTENT_TYPE, CONTENT_TYPE);
    let zstd = (header::CONTENT_ENCODING, "zstd");
    let unsupported = StatusCode::UNSUPPORTED_MEDIA_TYPE;
    assert_eq!(
        status(slice::from_ref(&format)).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        status(&[format.clone(), zstd.clone()]).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(status(&[]).await, unsupported);
    assert_eq!(status(&[format.clone(), format.clone()]).await, unsupported);
    assert_eq!(
        status(&[format.clone(), zstd.clone(), zstd]).await,
        unsupported
    );
    let several = (header::CONTENT_ENCODING, "zstd, gzip");
    assert_eq!(status(&[format, several]).await, unsupported);
}

#[tokio::test(start_paused = true)]
async fn an_announced_size_is_checked_before_a_slot_is_taken() {
    let (_, router) = single_slot().await;
    let pending = || Body::from_stream(stream::pending::<Result<Bytes, Infallible>>());
    let mut slow = pin!(send(&router, request(pending(), None)));
    assert!(slow.as_mut().now_or_never().is_none());
    for encoding in [None, Some("zstd")] {
        let status = async |size: usize| {
            let mut request = request(Body::from(vec![0; size]), encoding);
            request
                .headers_mut()
                .insert(header::CONTENT_LENGTH, size.into());
            send(&router, request).await.0
        };
        assert_eq!(status(MAX_PLAIN).await, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(status(MAX_PLAIN + 1).await, StatusCode::PAYLOAD_TOO_LARGE);
    }
}

#[tokio::test]
async fn an_interrupted_body_is_not_a_size_error() {
    let (intake, router) = single_slot().await;
    let broken = Body::from_stream(stream::iter([
        Ok(Bytes::from_static(&[0x91])),
        Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
    ]));
    let (status, _) = send(&router, request(broken, None)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(intake.counters.borrow().accepted, 0);
}

#[tokio::test(start_paused = true)]
async fn a_slow_body_gives_its_slot_back_and_a_batch_is_counted_once() {
    let (intake, router) = single_slot().await;
    let valid = || {
        let wire = Batch::of(1, 1).into_wire(3, 41, &[]).unwrap();
        request(Body::from(wire.body), None)
    };
    let pending = Body::from_stream(stream::pending::<Result<Bytes, Infallible>>());
    let mut slow = Box::pin(send(&router, request(pending, None)));
    assert!(slow.as_mut().now_or_never().is_none());
    let (status, _) = send(&router, valid()).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let start = Instant::now();
    assert_eq!(slow.await.0, StatusCode::REQUEST_TIMEOUT);
    assert_eq!(start.elapsed(), Duration::from_secs(2));
    assert_eq!(intake.counters.borrow().accepted, 0);
    let admitted = (StatusCode::ACCEPTED, Some("40".into()));
    // The same batch is recognized, not counted twice.
    for _ in 0..2 {
        assert_eq!(send(&router, valid()).await, admitted);
    }
    assert_eq!(intake.counters.borrow().accepted, 1);
}

#[tokio::test]
async fn a_batch_that_cannot_wait_for_the_storage_stays_with_its_relay() {
    let store = testing::FragileStore::new(0);
    // Without its writer, the queue accepts nothing.
    let (intake, _) = Intake::with_writer(store, testing::INSTANCE);
    intake.recognize(3).await.unwrap();
    let router = relays::routes(Arc::new(intake), 1);
    let wire = Batch::of(1, 1).into_wire(3, 41, &[]).unwrap();
    let answer = send(&router, request(Body::from(wire.body), None)).await;
    assert_eq!(answer, (StatusCode::SERVICE_UNAVAILABLE, None));
}

#[tokio::test(start_paused = true)]
async fn a_choice_that_never_ends_gives_its_slot_back() {
    let folder = tempfile::tempdir().unwrap();
    let applications = Applications::open(folder.path().into(), 7).unwrap();
    let pending = Body::from_stream(stream::pending::<Result<Bytes, Infallible>>());
    let request = Request::patch("/issues/1").header(header::CONTENT_TYPE, "application/json");
    let request = request.body(pending).unwrap();
    let start = Instant::now();
    let answer = api::router(Arc::new(applications), Repositories::default()).oneshot(request);
    let answer = timeout(Duration::from_mins(1), answer).await.unwrap();
    assert_eq!(answer.unwrap().status(), StatusCode::REQUEST_TIMEOUT);
    assert_eq!(start.elapsed(), Duration::from_secs(2));
}

#[tokio::test]
async fn too_many_readers_are_refused_before_reading() {
    let status = async |router: Router| {
        let request = Request::get("/").body(Body::empty()).unwrap();
        router.oneshot(request).await.unwrap().status()
    };
    let busy = Router::new().route("/", get(std::future::pending::<()>));
    let router = at_most(2, StatusCode::TOO_MANY_REQUESTS, busy);
    let mut readers = [0; 2].map(|_| Box::pin(status(router.clone())));
    for reader in &mut readers {
        assert!(reader.as_mut().now_or_never().is_none());
    }
    assert_eq!(status(router.clone()).await, StatusCode::TOO_MANY_REQUESTS);
    // A reader that leaves gives its place back.
    drop(readers);
    assert!(status(router).now_or_never().is_none());
}
