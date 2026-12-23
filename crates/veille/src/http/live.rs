//! The totals, live.
use crate::ingest::Counters;
use axum::{
    extract::State,
    http::StatusCode,
    response::{
        IntoResponse,
        sse::{Event, KeepAlive, Sse},
    },
};
use futures_util::stream;
use std::{convert::Infallible, sync::Arc, time::Duration};
use tokio::{
    sync::{Semaphore, watch},
    time::{Instant, sleep_until},
};

const VIEWERS: usize = 8;
/// Shortest time between two messages.
const INTERVAL: Duration = Duration::from_millis(100);
/// Silence after which the feed shows that it is alive.
const PULSE: Duration = Duration::from_secs(2);

#[derive(Clone)]
pub struct Live {
    counters: watch::Receiver<Counters>,
    seats: Arc<Semaphore>,
}

impl Live {
    pub fn new(counters: watch::Receiver<Counters>) -> Self {
        Self::with_seats(counters, VIEWERS)
    }

    fn with_seats(counters: watch::Receiver<Counters>, seats: usize) -> Self {
        Self {
            counters,
            seats: Arc::new(Semaphore::new(seats)),
        }
    }
}

/// The last totals at once, then at each change, ten times per second at most.
pub async fn feed(State(live): State<Live>) -> Result<impl IntoResponse, StatusCode> {
    let seat = live.seats.try_acquire_owned();
    let seat = seat.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let mut counters = live.counters;
    counters.mark_changed();
    // The seat is given back with the stream.
    let totals = stream::unfold(
        (counters, seat, Instant::now()),
        async |(mut counters, seat, next)| {
            sleep_until(next).await;
            counters.changed().await.ok()?;
            let event = Event::default().json_data(*counters.borrow_and_update());
            let next = Instant::now() + INTERVAL;
            Some((Ok::<_, Infallible>(event.ok()?), (counters, seat, next)))
        },
    );
    // An event, because the page does not see the comments of the protocol.
    let pulse = Event::default().event("pulse").data("null");
    Ok(Sse::new(totals).keep_alive(KeepAlive::new().interval(PULSE).event(pulse)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{Body, HttpBody};
    use std::{future::poll_fn, pin::pin};

    fn live() -> (watch::Sender<Counters>, Live) {
        let (counters, updates) = watch::channel(Counters::default());
        (counters, Live::with_seats(updates, 1))
    }

    async fn open(live: &Live) -> Body {
        let response = feed(State(live.clone())).await.unwrap();
        response.into_response().into_body()
    }

    async fn read(body: &mut Body) -> String {
        let frame = poll_fn(|cx| pin!(&mut *body).poll_frame(cx)).await;
        let bytes = frame.unwrap().unwrap().into_data().unwrap();
        String::from_utf8(bytes.into()).unwrap()
    }

    fn total(accepted: u64) -> String {
        format!("data: {{\"accepted\":{accepted},\"stored\":0,\"failed\":0,\"lost\":0}}\n\n")
    }

    #[tokio::test(start_paused = true)]
    async fn totals_arrive_at_once_then_at_most_ten_times_per_second() {
        let (counters, live) = live();
        let accept = |events| counters.send_modify(|totals| totals.accepted += events);
        let mut body = open(&live).await;
        accept(2);
        let start = Instant::now();
        assert_eq!(read(&mut body).await, total(2));
        assert_eq!(start.elapsed(), Duration::ZERO);
        // Two changes in the same interval make one message, with the last totals.
        accept(2);
        accept(2);
        assert_eq!(read(&mut body).await, total(6));
        assert!((100..=101).contains(&start.elapsed().as_millis()));
        // After some rest, a change leaves at once.
        tokio::time::advance(Duration::from_secs(1)).await;
        accept(2);
        let resumed = Instant::now();
        assert_eq!(read(&mut body).await, total(8));
        assert_eq!(resumed.elapsed(), Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn silence_is_broken_every_two_seconds() {
        let (_counters, live) = live();
        let mut body = open(&live).await;
        assert_eq!(read(&mut body).await, total(0));
        for _ in 0..2 {
            let quiet = Instant::now();
            assert_eq!(read(&mut body).await, "event: pulse\ndata: null\n\n");
            assert!((2000..=2001).contains(&quiet.elapsed().as_millis()));
        }
    }

    #[tokio::test]
    async fn a_closed_page_frees_its_seat() {
        let (_counters, live) = live();
        let mut body = open(&live).await;
        let refused = feed(State(live.clone())).await.err();
        assert_eq!(refused, Some(StatusCode::SERVICE_UNAVAILABLE));
        read(&mut body).await;
        drop(body);
        assert_eq!(live.seats.available_permits(), 1);
        // The answer to HEAD is dropped without being read.
        drop(open(&live).await);
        assert_eq!(live.seats.available_permits(), 1);
    }
}
