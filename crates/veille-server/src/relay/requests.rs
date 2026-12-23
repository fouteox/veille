//! The two requests of a relay, built once.
use crate::protocol::{self, Wire};
use anyhow::{Context, Result};
use reqwest::{
    Client, Request,
    header::{CONTENT_ENCODING, CONTENT_TYPE, HeaderValue},
};

/// Private templates, without a body or an encoding.
pub(super) struct Requests {
    batch: Request,
    probe: Request,
}

impl Requests {
    pub fn new(client: &Client, endpoint: &str, key: &str, sender: u64) -> Result<Self> {
        let batch = client.post(endpoint).bearer_auth(key);
        let probe = client.get(format!("{endpoint}/{sender}")).bearer_auth(key);
        Ok(Self {
            batch: batch.header(CONTENT_TYPE, protocol::CONTENT_TYPE).build()?,
            probe: probe.build()?,
        })
    }

    /// Which batches of this sender are stored?
    pub fn probe(&self) -> Result<Request> {
        self.probe.try_clone().context("invalid GET template")
    }

    pub fn batch(&self, wire: Wire) -> Result<Request> {
        let mut request = self.batch.try_clone().context("invalid POST template")?;
        if wire.zstd {
            let headers = request.headers_mut();
            headers.insert(CONTENT_ENCODING, HeaderValue::from_static("zstd"));
        }
        *request.body_mut() = Some(wire.body.into());
        Ok(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        network::direct_client,
        protocol::{BATCHES_PATH, Batch, MAX_EVENTS, Push, decode_wire, testing::sample_event},
    };
    use reqwest::header::AUTHORIZATION;
    use std::sync::Arc;

    fn payload(events: usize) -> Wire {
        let mut batch = Batch::default();
        for _ in 0..events {
            assert_eq!(
                batch.push(&Arc::default(), &sample_event(200, 1).encode().unwrap()),
                Push::Added
            );
        }
        batch.into_wire(1, 1, &[]).unwrap()
    }

    #[tokio::test]
    async fn requests_share_their_headers_and_keep_the_key_out_of_the_logs() {
        let endpoint = format!("https://127.0.0.1:12345{BATCHES_PATH}");
        let client = direct_client().https_only(true).build().unwrap();
        let key = "a".repeat(64);
        let requests = Requests::new(&client, &endpoint, &key, 5).unwrap();
        for events in [MAX_EVENTS, 2, MAX_EVENTS, 1] {
            let post = requests.batch(payload(events)).unwrap();
            assert_eq!(post.method(), reqwest::Method::POST);
            assert_eq!(post.url().as_str(), endpoint);
            let headers = post.headers();
            let compressed = events == MAX_EVENTS;
            assert_eq!(headers.len(), 2 + usize::from(compressed));
            assert_eq!(headers[CONTENT_TYPE], "application/msgpack");
            let encoding = headers.get(CONTENT_ENCODING).map(HeaderValue::as_bytes);
            assert_eq!(encoding, compressed.then_some(&b"zstd"[..]));
            assert_eq!(headers[AUTHORIZATION], format!("Bearer {key}"));
            assert!(headers[AUTHORIZATION].is_sensitive());
            assert!(!format!("{post:?}").contains(&key));
            let bytes = post.body().unwrap().as_bytes().unwrap();
            let envelope = decode_wire(bytes, compressed).unwrap();
            assert_eq!(envelope.event_count(), events);
        }
    }
}
