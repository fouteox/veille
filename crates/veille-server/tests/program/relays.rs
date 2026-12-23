//! What a relay sees, over HTTPS.
use crate::{
    agent::vector,
    installation::{Installation, PASSWORD, client, wait},
};
use reqwest::{
    Certificate, StatusCode,
    blocking::{Body, Client, RequestBuilder},
    header::{AUTHORIZATION, CONTENT_ENCODING, CONTENT_TYPE, WWW_AUTHENTICATE},
};
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, StreamOwned,
    crypto::aws_lc_rs,
    pki_types::{CertificateDer, pem::PemObject},
};
use std::{
    io::{Read, Write},
    net::TcpStream,
    sync::Arc,
    time::Duration,
};

const BATCHES: &str = "/v1/batches";
const MAX_BATCH: usize = 256 << 10;

struct Relays {
    client: Client,
    address: String,
    key: String,
}

impl Relays {
    /// Any address suits: the certificate always holds the name "veille".
    fn new(veille: &Installation) -> Self {
        let address = veille.setting("VEILLE_RELAY_LISTEN").to_owned();
        let authority = Certificate::from_pem(veille.read("data/ca.pem").as_bytes()).unwrap();
        let client = client().resolve("veille", address.parse().unwrap());
        Self {
            client: client.tls_certs_only([authority]).build().unwrap(),
            address,
            key: veille.read("data/relay.key").trim().into(),
        }
    }

    fn url(&self, path: &str) -> String {
        let port = self.address.rsplit_once(':').unwrap().1;
        format!("https://veille:{port}{path}")
    }

    fn post(&self, body: impl Into<Body>) -> RequestBuilder {
        let request = self.client.post(self.url(BATCHES)).body(body);
        request.header(CONTENT_TYPE, "application/msgpack")
    }

    /// Status, and number of the last stored batch.
    fn ask(&self, request: RequestBuilder) -> (u16, Option<u64>) {
        let response = request.bearer_auth(&self.key).send().unwrap();
        let stored = response.headers().get("veille-stored");
        let stored = stored.map(|stored| stored.to_str().unwrap().parse().unwrap());
        (response.status().as_u16(), stored)
    }
}

#[test]
fn a_batch_is_admitted_once_and_its_storage_is_confirmed() {
    let veille = Installation::new();
    let _running = veille.start();
    let relays = Relays::new(&veille);
    // Nine is the sequence number of this batch: the sender is new after a restart of the server.
    let batch = vector("batch_vectors", "events");
    let sender = |id: u64| relays.client.get(relays.url(&format!("{BATCHES}/{id}")));
    assert_eq!(relays.ask(relays.post(batch.clone())), (409, Some(0)));
    let (status, _) = relays.ask(relays.post(batch.clone()));
    assert_eq!(status, 202);
    wait("the batch is not stored", 15, || {
        relays.ask(sender(8)) == (202, Some(9))
    });
    assert_eq!(relays.ask(relays.post(batch)), (202, Some(9)));
    assert_eq!(relays.ask(sender(7)), (409, Some(0)));
    let live = veille.get("/api/live");
    let mut first = [0; 64];
    let size = std::io::Read::read(&mut { live }, &mut first).unwrap();
    let first = String::from_utf8_lossy(&first[..size]);
    assert!(first.contains(r#""accepted":1,"stored":1"#), "{first}");
}

#[test]
fn a_relay_needs_its_key_and_a_valid_batch() {
    let veille = Installation::new();
    let _running = veille.start();
    let relays = Relays::new(&veille);
    let refused = |request: RequestBuilder| {
        let response = request.send().unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
    };
    let post = || relays.post("invalid");
    refused(post());
    refused(post().basic_auth("veille", Some(PASSWORD)));
    refused(post().bearer_auth("0".repeat(64)));
    refused(
        post()
            .bearer_auth(&relays.key)
            .header(AUTHORIZATION, "Bearer x"),
    );
    refused(relays.client.get(relays.url(&format!("{BATCHES}/5"))));
    refused(relays.client.get(relays.url("/")));

    let status = |request| relays.ask(request).0;
    assert_eq!(status(relays.client.get(relays.url(BATCHES))), 405);
    assert_eq!(status(relays.client.get(relays.url("/api/routes"))), 404);
    assert_eq!(status(post().header(CONTENT_ENCODING, "gzip")), 415);
    assert_eq!(status(post().header(CONTENT_ENCODING, "zstd")), 400);
    assert_eq!(status(post().header(CONTENT_TYPE, "text/plain")), 415);
    let losses = vector("batch_vectors", "losses");
    let other_version = [&[losses[0], 2], &losses[2..]].concat();
    for body in [
        vec![0x90],
        other_version,
        [&losses[..], b"extra"].concat(),
        vec![0; MAX_BATCH],
    ] {
        assert_eq!(status(relays.post(body)), 400);
    }
    // The size is not announced.
    let chunks = Body::new(std::io::repeat(0).take(MAX_BATCH as u64));
    assert_eq!(status(relays.post(chunks)), 400);
}

#[test]
fn a_relay_that_never_encrypts_is_dropped() {
    let veille = Installation::new();
    let _running = veille.start();
    let mut silent = TcpStream::connect(veille.setting("VEILLE_RELAY_LISTEN")).unwrap();
    // Longer than the limit, shorter than that of the headers.
    let limit = Some(Duration::from_secs(8));
    silent.set_read_timeout(limit).unwrap();
    assert_eq!(silent.read(&mut [0]).unwrap(), 0);
}

#[test]
fn a_size_that_is_too_large_is_refused_before_the_body() {
    let veille = Installation::new();
    let _running = veille.start();
    let relays = Relays::new(&veille);
    let mut roots = RootCertStore::empty();
    let authority = veille.read("data/ca.pem");
    roots
        .add(CertificateDer::from_pem_slice(authority.as_bytes()).unwrap())
        .unwrap();
    let config = ClientConfig::builder_with_provider(aws_lc_rs::default_provider().into())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let config = Arc::new(config);
    let answer = |key: &str| {
        let session = ClientConnection::new(config.clone(), "veille".try_into().unwrap()).unwrap();
        let socket = TcpStream::connect(&relays.address).unwrap();
        let mut stream = StreamOwned::new(session, socket);
        let size = MAX_BATCH + 1;
        write!(
            stream,
            "POST {BATCHES} HTTP/1.1\r\nHost: veille\r\nAuthorization: Bearer {key}\r\n\
             Content-Type: application/msgpack\r\nContent-Length: {size}\r\nExpect: 100-continue\r\n\r\n"
        )
        .unwrap();
        let mut start = [0; 12];
        stream.read_exact(&mut start).unwrap();
        String::from_utf8(start.into()).unwrap()
    };
    assert_eq!(answer("x"), "HTTP/1.1 401");
    assert_eq!(answer(&relays.key), "HTTP/1.1 413");
}
