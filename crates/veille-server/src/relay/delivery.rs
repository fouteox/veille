//! Sends the batches one by one, in the order of their numbers. The server recognizes one it already has.
use super::{
    outbox::{Job, Outbox},
    requests::Requests,
};
use crate::protocol::STORED_HEADER;
use anyhow::{Chain, Result};
use reqwest::{Client, Response, StatusCode};
use rustls::CertificateError;
use std::{io, iter::successors, time::Duration};
use tokio::time::{Instant, sleep};
use tracing::warn;

/// Wait between two attempts, doubled at each failure.
const RETRY: Duration = Duration::from_millis(100);
const MAX_RETRY: Duration = Duration::from_secs(5);

enum Reply {
    /// The batch is admitted, or this answers a probe.
    Known {
        stored: u64,
    },
    /// The server does not know this sender: it has restarted, or this is the first batch.
    Unknown {
        stored: u64,
    },
    /// Refused for good. Another attempt would get the same answer.
    Refused(StatusCode),
    /// To send again.
    Failed(StatusCode),
    NoAnswer(&'static str),
}

/// All the installations give the same name to their authority: only the signature tells them apart.
fn is_other_authority(error: &reqwest::Error) -> bool {
    use CertificateError::{BadSignature, UnknownIssuer};
    let outer = Chain::new(error).find_map(|cause| cause.downcast_ref::<io::Error>());
    // Each layer of the connection wraps the error of the one below, and its `source` skips it.
    let origin = successors(outer, |error| error.get_ref()?.downcast_ref()).last();
    let refusal = origin.and_then(|error| error.get_ref()?.downcast_ref());
    matches!(
        refusal,
        Some(rustls::Error::InvalidCertificate(
            BadSignature | UnknownIssuer
        ))
    )
}

// Never show the raw error, the URL, the headers or the text of the answer.
fn read_reply(response: reqwest::Result<Response>) -> Reply {
    let response = match response {
        Ok(response) => response,
        Err(error) if error.is_timeout() => return Reply::NoAnswer("timeout"),
        Err(error) if is_other_authority(&error) => return Reply::NoAnswer("wrong VEILLE_CA"),
        Err(error) if error.is_connect() => return Reply::NoAnswer("connection"),
        Err(_) => return Reply::NoAnswer("transport"),
    };
    let stored = response.headers().get(STORED_HEADER);
    let stored = stored.and_then(|value| value.to_str().ok()?.parse().ok());
    match (response.status(), stored) {
        (StatusCode::ACCEPTED, Some(stored)) => Reply::Known { stored },
        (StatusCode::CONFLICT, Some(stored)) => Reply::Unknown { stored },
        (
            status @ (StatusCode::BAD_REQUEST
            | StatusCode::PAYLOAD_TOO_LARGE
            | StatusCode::UNSUPPORTED_MEDIA_TYPE),
            _,
        ) => Reply::Refused(status),
        (status, _) => Reply::Failed(status),
    }
}

/// `server`: its address, for the log.
pub(super) async fn deliver(
    client: &Client,
    requests: &Requests,
    outbox: &Outbox,
    server: &str,
) -> Result<()> {
    let mut wait = RETRY;
    let mut failures = 0_u64;
    loop {
        let (request, sequence) = match outbox.next().await? {
            Job::Send { sequence, wire } => (requests.batch(wire)?, Some(sequence)),
            Job::Probe => (requests.probe()?, None),
        };
        let start = Instant::now();
        let (reason, status) = match read_reply(client.execute(request).await) {
            Reply::Known { stored } => {
                if let Some(sequence) = sequence {
                    outbox.admitted(sequence);
                }
                outbox.stored(stored);
                (wait, failures) = (RETRY, 0);
                continue;
            }
            Reply::Unknown { stored } => {
                outbox.stored(stored);
                outbox.rewind();
                // The first time without waiting, then like a failure.
                if wait == RETRY {
                    wait *= 2;
                    continue;
                }
                ("unknown sender", StatusCode::CONFLICT.as_u16())
            }
            Reply::Refused(status) => {
                if let Some(sequence) = sequence {
                    outbox.refused(sequence);
                }
                ("refused", status.as_u16())
            }
            Reply::Failed(StatusCode::UNAUTHORIZED) => ("wrong VEILLE_KEY", 401),
            Reply::Failed(status) => ("answer", status.as_u16()),
            Reply::NoAnswer(reason) => {
                // A server that restarted may have said in vain that it forgot everything.
                outbox.rewind();
                (reason, 0)
            }
        };
        failures += 1;
        // A long outage must not fill the log.
        if failures.is_power_of_two() {
            let elapsed_ms = start.elapsed().as_millis();
            warn!(
                server,
                failures, reason, status, elapsed_ms, "delivery failed"
            );
        }
        sleep(wait).await;
        wait = (wait * 2).min(MAX_RETRY);
    }
}

/// The loop in front of a server that follows a script, answer by answer.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        agent_socket::Sink,
        network::direct_client,
        protocol::{BATCHES_PATH, Batch, Loss, Losses, MAX_EVENTS, decode_wire},
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{TcpListener, TcpStream},
        time::timeout,
    };

    /// Number of the batch, or zero for a probe, and reported losses.
    type Seen = (u64, Losses);

    async fn request(socket: &mut TcpStream) -> Seen {
        let mut bytes = Vec::new();
        let head = loop {
            assert_ne!(socket.read_buf(&mut bytes).await.unwrap(), 0);
            if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                break end + 4;
            }
        };
        let text = String::from_utf8(bytes[..head].to_vec()).unwrap();
        if text.starts_with("GET /v1/batches/9 ") {
            return (0, vec![]);
        }
        let header = |name: &str| text.lines().find_map(|line| line.strip_prefix(name));
        let length: usize = header("content-length: ").unwrap().parse().unwrap();
        while bytes.len() < head + length {
            assert_ne!(socket.read_buf(&mut bytes).await.unwrap(), 0);
        }
        let zstd = header("content-encoding: ").is_some();
        let envelope = decode_wire(&bytes[head..], zstd).unwrap();
        assert_eq!(envelope.sender, 9);
        (envelope.sequence, envelope.losses)
    }

    /// Plays each answer, then gives what the server received. Zero closes without an answer.
    async fn play(batches: usize, script: &[(u16, u64)]) -> Vec<Seen> {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}{BATCHES_PATH}", server.local_addr().unwrap());
        let client = direct_client().build().unwrap();
        let requests = Requests::new(&client, &endpoint, "key", 9).unwrap();
        let outbox = Outbox::new(9);
        // Full batches: two small ones would merge.
        for _ in 0..batches {
            outbox.offer(Batch::of(MAX_EVENTS, 1));
        }
        let answers = async {
            let mut seen = Vec::new();
            for (status, stored) in script {
                let (mut socket, _) = server.accept().await.unwrap();
                seen.push(request(&mut socket).await);
                if *status != 0 {
                    let answer = format!(
                        "HTTP/1.1 {status} X\r\n{STORED_HEADER}: {stored}\r\n\
                         Content-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    socket.write_all(answer.as_bytes()).await.unwrap();
                }
            }
            seen
        };
        let whole = async {
            tokio::select! {
                result = deliver(&client, &requests, &outbox, "test") => panic!("{result:?}"),
                seen = answers => seen,
            }
        };
        let seen = timeout(Duration::from_mins(1), whole).await;
        seen.expect("an expected request did not leave")
    }

    fn numbers(seen: Vec<Seen>) -> Vec<u64> {
        seen.into_iter().map(|(sequence, _)| sequence).collect()
    }

    #[tokio::test(start_paused = true)]
    async fn batches_leave_in_order_and_are_kept_until_they_are_stored() {
        // Everything is admitted and one batch is stored: the relay asks about the other one, and sends it again.
        let script = [(202, 0), (202, 1), (409, 1), (202, 2)];
        assert_eq!(numbers(play(2, &script).await), [1, 2, 0, 2]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_sender_replays_everything_that_is_not_stored() {
        let script = [(202, 0), (409, 0), (202, 0), (202, 0)];
        assert_eq!(numbers(play(2, &script).await), [1, 2, 1, 2]);
        let script = [(202, 0), (409, 1), (202, 1)];
        assert_eq!(numbers(play(2, &script).await), [1, 2, 2]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_answer_also_replays_admitted_batches() {
        // The server may have restarted and recognized the sender, and its 409 answer got lost.
        let script = [(202, 0), (0, 0), (202, 0), (202, 0)];
        assert_eq!(numbers(play(2, &script).await), [1, 2, 1, 2]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_temporary_error_only_replays_the_current_batch() {
        let script = [(202, 0), (503, 0), (408, 0), (202, 0)];
        assert_eq!(numbers(play(2, &script).await), [1, 2, 2, 2]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_final_refusal_drops_the_batch_and_reports_it() {
        for status in [400, 413, 415] {
            let seen = play(2, &[(status, 0), (202, 0)]).await;
            let lost = vec![(Loss::Refused, MAX_EVENTS as u64)];
            assert_eq!(seen, [(1, vec![]), (2, lost)], "{status}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn repeated_failures_space_out_the_attempts() {
        // The waits double from 100 ms to 5 s: a server in trouble gets some rest.
        let waits = [1, 2, 4, 8, 16, 32, 50, 50];
        let recovered = [(503, 0), (503, 0), (202, 1), (503, 1), (202, 2)];
        for (script, waits) in [
            (&[(503, 0); 9][..], &waits[..]),
            // An unknown sender first tries again at once.
            (&[(409, 0); 9], &waits[1..]),
            (&recovered, &[1, 2, 1]),
        ] {
            let start = Instant::now();
            play(2, script).await;
            let expected = RETRY * waits.iter().sum();
            let expected = expected..expected + RETRY;
            let elapsed = start.elapsed();
            assert!(expected.contains(&elapsed), "{elapsed:?} {script:?}");
        }
    }
}
