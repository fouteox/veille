use super::*;
use rustls::CertificateError;
use serde_json::{Value, json};
use std::{future::pending, io, slice, sync::Mutex};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    sync::watch,
    task::JoinHandle,
    time::{Instant, pause, resume, sleep},
};

fn message(id: i64, created_at: u64) -> Message {
    Message {
        application: 2,
        id,
        created_at,
        subject: format!("subject {id} é"),
        body:
            "Refused <!channel>\n@everyone [here](https://a.test) [there][a]\n[a]: https://a.test"
                .into(),
    }
}

struct Waiting(Mutex<Vec<Message>>);

impl Outbox for Waiting {
    fn next_alert(&self, _: &'static str) -> BoxFuture<'_, Result<Option<Message>>> {
        Box::pin(async { Ok(self.0.lock().unwrap().first().cloned()) })
    }
    fn alert_sent<'a>(&'a self, sent: &'a Message) -> BoxFuture<'a, Result<()>> {
        self.0.lock().unwrap().retain(|message| message != sent);
        Box::pin(async { Ok(()) })
    }
}

/// Never answers during its outage, then notes what it sends.
struct Frozen {
    until: Instant,
    attempts: Mutex<usize>,
    sent: Mutex<Vec<i64>>,
}

impl Channel for Frozen {
    fn name(&self) -> &'static str {
        "test"
    }
    fn send<'a>(&'a self, message: &'a Message) -> BoxFuture<'a, Result<()>> {
        Box::pin(async {
            *self.attempts.lock().unwrap() += 1;
            if Instant::now() < self.until {
                pending::<()>().await;
            }
            self.sent.lock().unwrap().push(message.id);
            Ok(())
        })
    }
}

#[tokio::test(start_paused = true)]
async fn a_frozen_channel_keeps_its_messages_in_order_and_drops_stale_ones() {
    let outbox = Arc::new(Waiting(Mutex::new(vec![
        message(1, now() - TOO_OLD - 60),
        message(2, now()),
        message(3, now()),
    ])));
    let channel = Arc::new(Frozen {
        until: Instant::now() + Duration::from_hours(1),
        attempts: Mutex::default(),
        sent: Mutex::default(),
    });
    let news = Arc::new(Notify::new());
    let task = tokio::spawn(drain(channel.clone(), outbox.clone(), news.clone()));
    sleep(Duration::from_secs(3500)).await;
    assert_eq!(outbox.0.lock().unwrap().len(), 2);
    // Each wait is twice as long as the one before, up to ten minutes.
    assert_eq!(*channel.attempts.lock().unwrap(), 11);
    // One attempt every ten minutes at least: the channel recovers soon after the end of the outage.
    sleep(Duration::from_secs(800)).await;
    assert_eq!(*channel.sent.lock().unwrap(), [2, 3]);
    assert!(outbox.0.lock().unwrap().is_empty());
    // A new message leaves without waiting.
    outbox.0.lock().unwrap().push(message(4, now()));
    news.notify_one();
    sleep(Duration::from_millis(1)).await;
    assert_eq!(*channel.sent.lock().unwrap(), [2, 3, 4]);
    task.abort();
}

/// Takes one message every eleven seconds, and refuses the others.
struct Limited {
    ready: Mutex<Instant>,
    sent: Mutex<usize>,
}

impl Channel for Limited {
    fn name(&self) -> &'static str {
        "test"
    }
    fn send<'a>(&'a self, _: &'a Message) -> BoxFuture<'a, Result<()>> {
        Box::pin(async {
            let mut ready = self.ready.lock().unwrap();
            anyhow::ensure!(Instant::now() >= *ready, "HTTP 429");
            *ready = Instant::now() + Duration::from_secs(11);
            *self.sent.lock().unwrap() += 1;
            Ok(())
        })
    }
}

#[tokio::test(start_paused = true)]
async fn a_service_that_limits_the_rate_gets_every_message() {
    let messages = (0..100).map(|id| message(id, now())).collect();
    let channel = Arc::new(Limited {
        ready: Mutex::new(Instant::now()),
        sent: Mutex::default(),
    });
    let outbox = Arc::new(Waiting(Mutex::new(messages)));
    let task = tokio::spawn(drain(channel.clone(), outbox, Arc::default()));
    // Ten seconds, then twenty: the second attempt succeeds.
    sleep(Duration::from_secs(99 * 30 + 1)).await;
    assert_eq!(*channel.sent.lock().unwrap(), 100);
    task.abort();
}

/// Answers once with this status, and gives the received request.
async fn http(status: &'static str) -> (String, JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}/secret", listener.local_addr().unwrap());
    let request = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut seen = Vec::new();
        while !seen.ends_with(b"}") {
            stream.read_buf(&mut seen).await.unwrap();
        }
        let answer = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\n\r\n");
        stream.write_all(answer.as_bytes()).await.unwrap();
        String::from_utf8(seen).unwrap()
    });
    (address, request)
}

#[tokio::test]
async fn a_webhook_gets_plain_text_that_cannot_ping_a_whole_room() {
    let (address, request) = http("200 OK").await;
    let channel = Webhook::new(&address.into()).unwrap();
    channel.send(&message(5, now())).await.unwrap();
    let request = request.await.unwrap();
    let (head, body) = request.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("POST /secret HTTP/1.1"));
    assert!(head.contains("content-type: application/json"));
    let body: Value = serde_json::from_str(body).unwrap();
    assert_eq!(
        body,
        json!({"text": "Veille: subject 5 é\nRefused ‹!channel›\n＠everyone [here]（https://a.test) [there][a]\n[a]： https://a.test"})
    );
}

#[test]
fn a_wrong_certificate_is_told_without_its_names() {
    let error = CertificateError::NotValidForNameContext {
        expected: "smtp.client.test".try_into().unwrap(),
        presented: vec!["*.provider.test".into()],
    };
    let error = io::Error::other(rustls::Error::InvalidCertificate(error));
    assert_eq!(origin(&error), format!("{WRONG_NAME} of this server"));
}

fn mail(server: &str, to: &str, from: Option<&str>) -> Result<Mail> {
    Mail::new(&server.to_owned().into(), to, from)
}

fn webhook(address: &str) -> Result<Webhook> {
    Webhook::new(&address.to_owned().into())
}

#[tokio::test]
async fn no_error_shows_the_secret_of_a_channel() {
    // A redirect is not followed: it would take the message elsewhere.
    for (status, code) in [("404 Not Found", 404), ("302 Found", 302)] {
        let (address, _request) = http(status).await;
        let error = webhook(&address).unwrap().send(&message(1, now())).await;
        assert_eq!(error.unwrap_err().to_string(), format!("HTTP {code}"));
    }
    let closed = webhook("http://127.0.0.1:1/secret").unwrap();
    let mailer = mail("smtp://me:secret@127.0.0.1:1", "a@b.test", None).unwrap();
    for channel in [&closed as &dyn Channel, &mailer] {
        let error = channel.send(&message(1, now())).await.unwrap_err();
        assert!(!format!("{error:#} {error:?}").contains("secret"));
    }
    let garbled = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("smtp://{}", garbled.local_addr().unwrap());
    let mailer = mail(&address, "a@b.test", None).unwrap();
    let answer = async {
        let (mut stream, _) = garbled.accept().await.unwrap();
        stream.write_all(b"secret\r\n").await.unwrap();
    };
    let message = message(1, now());
    let (error, ()) = tokio::join!(mailer.send(&message), answer);
    assert_eq!(error.unwrap_err().to_string(), "unreadable answer");
    let heartbeat =
        |address: &str| Heartbeat::new(&Settings::from_args(&["--heartbeat-url", address]));
    let closed = heartbeat("http://127.0.0.1:1/secret").unwrap().unwrap();
    let error = closed.beat().await.unwrap_err();
    assert!(!format!("{error:#} {error:?}").contains("secret"));
    let error = format!("{:?}", heartbeat("secret").err().unwrap());
    assert!(!error.contains("secret"), "{error}");
    let refused = [
        webhook("secret").err(),
        webhook("ftp://a/secret").err(),
        mail("smtp://me:se#cret@b", "a@b.test", None).err(),
        mail("secret", "a@b.test", None).err(),
        mail("https://me:secret@b", "a@b.test", None).err(),
        mail("smtp://b", "secret", None).err(),
        mail("smtp://b", "a@b.test", Some("secret")).err(),
    ];
    for error in refused {
        let error = format!("{:?}", error.unwrap());
        assert!(
            error.starts_with("VEILLE_ALERT_") && !error.contains("secret"),
            "{error}"
        );
    }
}

/// An SMTP server without TLS. Gives the received lines, up to the end of the exchange.
async fn smtp() -> (u16, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let lines = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut stream = BufReader::new(stream);
        stream.write_all(b"220 test\r\n").await.unwrap();
        let (mut lines, mut data) = (Vec::new(), false);
        loop {
            let mut line = String::new();
            if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
                return lines;
            }
            let line = line.trim_end().to_owned();
            let answer = match &*line {
                "." => "250 received",
                _ if data => "",
                "DATA" => "354 go on",
                _ => "250 yes",
            };
            data = line != "." && (data || line == "DATA");
            if !answer.is_empty() {
                let answer = format!("{answer}\r\n");
                stream.write_all(answer.as_bytes()).await.unwrap();
            }
            lines.push(line);
        }
    });
    (port, lines)
}

#[tokio::test]
async fn a_local_relay_gets_a_readable_mail() {
    let (port, lines) = smtp().await;
    let server = format!("smtp://127.0.0.1:{port}");
    let mail = mail(&server, "a@b.test", Some("v@b.test")).unwrap();
    mail.send(&message(5, 1_766_000_000)).await.unwrap();
    drop(mail);
    let lines = lines.await.unwrap();
    for expected in [
        "MAIL FROM:<v@b.test>",
        "RCPT TO:<a@b.test>",
        "Message-ID: <1766000000.2.5@veille>",
    ] {
        assert!(
            lines.iter().any(|line| line.starts_with(expected)),
            "{lines:?}"
        );
    }
}

#[tokio::test]
async fn a_password_never_leaves_without_encryption() {
    let (port, lines) = smtp().await;
    let server = format!("smtp://me:secret@127.0.0.1:{port}");
    let mail = mail(&server, "a@b.test", None).unwrap();
    assert!(mail.send(&message(5, now())).await.is_err());
    let lines = lines.await.unwrap();
    let authenticates = lines.iter().any(|line| line.starts_with("AUTH"));
    assert!(!authenticates, "{lines:?}");
}

#[test]
fn the_address_of_the_dashboard_is_kept_without_its_password() {
    let read = |address: &str| dashboard(&Settings::from_args(&["--public-url", address]));
    let kept = read("https://veille:hidden-value@veille.test:8443/issues?app=2").unwrap();
    assert_eq!(kept.unwrap(), "https://veille.test:8443");
    let host = "a".repeat(LONGEST_ADDRESS - "https://".len());
    assert!(read(&format!("https://{host}/")).is_ok());
    for wrong in [
        &format!("https://{host}a/"),
        "veille.test",
        "ftp://veille.test",
    ] {
        assert!(read(wrong).is_err(), "{wrong}");
    }
}

#[tokio::test]
async fn a_test_message_tells_how_each_channel_went() {
    assert!(test(&[], None).await.is_err());
    let (address, request) = http("200 OK").await;
    let working: Arc<dyn Channel> = Arc::new(webhook(&address).unwrap());
    let dashboard = Some("https://veille.test".into());
    let told = test(slice::from_ref(&working), dashboard).await.unwrap();
    assert_eq!(told, "webhook: sent");
    let request = request.await.unwrap();
    assert!(request.ends_with(r#"\nhttps://veille.test"}"#), "{request}");
    let broken = Arc::new(webhook("http://127.0.0.1:1/secret").unwrap());
    let working = Arc::new(Frozen {
        until: Instant::now(),
        attempts: Mutex::default(),
        sent: Mutex::default(),
    });
    let error = test(&[working, broken], None)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with("test: sent\nwebhook: failed, "),
        "{error}"
    );
    assert!(!error.contains("secret"), "{error}");
}

#[tokio::test]
async fn a_heartbeat_follows_the_work_of_veille() {
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!(
        "http://{}/hidden-value?status=up",
        server.local_addr().unwrap()
    );
    let settings = Settings::from_args(&["--heartbeat-url", &address]);
    let heartbeat = Heartbeat::new(&settings).unwrap().unwrap();
    let rounds = watch::Sender::default();
    tokio::spawn(heartbeat.follow(rounds.subscribe()));
    let beat = async |limit| {
        let accepted = timeout(Duration::from_secs(limit), server.accept()).await;
        let (mut stream, _) = accepted.ok()?.unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            stream.read_buf(&mut request).await.unwrap();
        }
        // The next signal leaves all the same.
        let answer = b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n";
        stream.write_all(answer).await.unwrap();
        String::from_utf8(request).ok()
    };
    // The clock of a silence is paused, not that of an exchange.
    pause();
    assert_eq!(beat(3600).await, None);
    resume();
    rounds.send_replace(());
    let request = beat(10).await.unwrap();
    assert!(
        request.starts_with("GET /hidden-value?status=up HTTP/1.1"),
        "{request}"
    );
    // Not at each round: the next one that ends after 50 seconds.
    pause();
    sleep(Duration::from_secs(40)).await;
    rounds.send_replace(());
    assert_eq!(beat(3600).await, None);
    resume();
    rounds.send_replace(());
    assert!(beat(10).await.is_some());
}
