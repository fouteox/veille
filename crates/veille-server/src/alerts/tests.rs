use super::*;
use crate::clock::HOUR;
use rustls::CertificateError;
use serde_json::{Value, json};
use std::{future::pending, io, mem, slice, sync::Mutex};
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
    fn next_alert(&self, _: &'static str, after: Place) -> BoxFuture<'_, Result<Option<Message>>> {
        let waiting = self.0.lock().unwrap();
        let next = waiting.iter().filter(|message| message.place() > after);
        let next = next.min_by_key(|message| message.place()).cloned();
        Box::pin(async { Ok(next) })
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
        message(1, now() - 25 * HOUR),
        message(2, now() - 22 * HOUR),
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

/// Its disk is full until then: a message that left cannot be removed.
struct Full {
    waiting: Waiting,
    until: Instant,
}

impl Outbox for Full {
    fn next_alert(
        &self,
        channel: &'static str,
        after: Place,
    ) -> BoxFuture<'_, Result<Option<Message>>> {
        self.waiting.next_alert(channel, after)
    }
    fn alert_sent<'a>(&'a self, sent: &'a Message) -> BoxFuture<'a, Result<()>> {
        if Instant::now() < self.until {
            return Box::pin(async { bail!("the disk is full") });
        }
        self.waiting.alert_sent(sent)
    }
}

#[tokio::test(start_paused = true)]
async fn a_message_that_a_full_disk_keeps_in_the_queue_leaves_once() {
    let outbox = Arc::new(Full {
        waiting: Waiting(Mutex::new(vec![message(1, now()), message(2, now())])),
        until: Instant::now() + Duration::from_hours(1),
    });
    let channel = Arc::new(Frozen {
        until: Instant::now(),
        attempts: Mutex::default(),
        sent: Mutex::default(),
    });
    let task = tokio::spawn(drain(channel.clone(), outbox.clone(), Arc::default()));
    sleep(Duration::from_mins(59)).await;
    assert_eq!(*channel.sent.lock().unwrap(), [1]);
    sleep(Duration::from_mins(12)).await;
    assert_eq!(*channel.sent.lock().unwrap(), [1, 2]);
    assert!(outbox.waiting.0.lock().unwrap().is_empty());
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

/// Refuses the messages of these numbers, and notes when each one was tried, in seconds.
struct Picky {
    start: Instant,
    refused: Mutex<Vec<i64>>,
    tried: Mutex<Vec<(u64, i64)>>,
}

impl Picky {
    fn new(refused: impl IntoIterator<Item = i64>) -> Arc<Self> {
        Arc::new(Self {
            start: Instant::now(),
            refused: Mutex::new(refused.into_iter().collect()),
            tried: Mutex::default(),
        })
    }

    /// What was tried since the last call.
    fn tried(&self) -> Vec<(u64, i64)> {
        mem::take(&mut self.tried.lock().unwrap())
    }
}

impl Channel for Picky {
    fn name(&self) -> &'static str {
        "test"
    }
    fn send<'a>(&'a self, message: &'a Message) -> BoxFuture<'a, Result<()>> {
        Box::pin(async {
            let at = self.start.elapsed().as_secs();
            self.tried.lock().unwrap().push((at, message.id));
            let is_refused = self.refused.lock().unwrap().contains(&message.id);
            ensure!(!is_refused, Refused("HTTP 413".into()));
            Ok(())
        })
    }
}

#[tokio::test(start_paused = true)]
async fn a_refused_message_lets_the_others_pass() {
    let messages = (1..=3).map(|id| message(id, now())).collect();
    let outbox = Arc::new(Waiting(Mutex::new(messages)));
    let channel = Picky::new([1]);
    let news = Arc::new(Notify::new());
    let task = tokio::spawn(drain(channel.clone(), outbox.clone(), news.clone()));
    sleep(Duration::from_secs(9)).await;
    assert_eq!(channel.tried(), [(0, 1), (0, 2), (0, 3)]);
    // It is tried again, later and later.
    sleep(Duration::from_secs(290)).await;
    assert_eq!(channel.tried(), [(10, 1), (30, 1), (70, 1), (150, 1)]);
    // A new message does not wait for it, nor hastens it.
    outbox.0.lock().unwrap().push(message(4, now()));
    news.notify_one();
    sleep(Duration::from_secs(12)).await;
    assert_eq!(channel.tried(), [(299, 4), (310, 1)]);
    // The service takes it in the end.
    channel.refused.lock().unwrap().clear();
    sleep(Duration::from_mins(10)).await;
    assert_eq!(channel.tried().len(), 1);
    assert!(outbox.0.lock().unwrap().is_empty());
    task.abort();
}

#[tokio::test(start_paused = true)]
async fn a_service_that_refuses_everything_is_spared_and_loses_nothing() {
    let messages = (1..=25).map(|id| message(id, now())).collect();
    let outbox = Arc::new(Waiting(Mutex::new(messages)));
    let channel = Picky::new(1..=24);
    let task = tokio::spawn(drain(channel.clone(), outbox.clone(), Arc::default()));
    // Ten at a time, and the last one has its turn.
    sleep(Duration::from_secs(9)).await;
    assert_eq!(channel.tried().len(), 10);
    sleep(Duration::from_secs(20)).await;
    assert_eq!(channel.tried().len(), 10);
    sleep(Duration::from_secs(2)).await;
    // One success, then ten refusals again.
    let next = channel.tried();
    assert!(next.contains(&(30, 25)));
    assert_eq!(next.len(), 15);
    sleep(Duration::from_hours(6)).await;
    let tries = channel.tried().len();
    assert!((200..=400).contains(&tries), "{tries}");
    assert_eq!(outbox.0.lock().unwrap().len(), 24);
    channel.refused.lock().unwrap().clear();
    sleep(Duration::from_mins(10)).await;
    assert!(outbox.0.lock().unwrap().is_empty());
    task.abort();
}

#[tokio::test(start_paused = true)]
async fn only_ten_refusals_in_a_row_of_a_turn_make_a_wait() {
    let messages = (1..=12).map(|id| message(id, now())).collect();
    let channel = Picky::new((1..=9).chain([11, 12]));
    let outbox = Arc::new(Waiting(Mutex::new(messages)));
    let task = tokio::spawn(drain(channel.clone(), outbox, Arc::default()));
    sleep(Duration::from_secs(9)).await;
    assert_eq!(channel.tried().len(), 12);
    channel.refused.lock().unwrap().retain(|id| *id < 10);
    sleep(Duration::from_secs(2)).await;
    assert_eq!(channel.tried().last(), Some(&(10, 12)));
    task.abort();
}

#[tokio::test(start_paused = true)]
async fn new_refused_messages_do_not_put_off_the_turn_of_the_others() {
    let outbox = Arc::new(Waiting(Mutex::new(vec![message(1, now())])));
    let channel = Picky::new(1..=100);
    let news = Arc::new(Notify::new());
    let task = tokio::spawn(drain(channel.clone(), outbox.clone(), news.clone()));
    // Always less than ten minutes between two of them.
    for id in 2..=30 {
        sleep(Duration::from_mins(5)).await;
        outbox.0.lock().unwrap().push(message(id, now()));
        news.notify_one();
        if id == 20 {
            channel.refused.lock().unwrap().retain(|id| *id > 1);
        }
    }
    let waiting = outbox.0.lock().unwrap();
    assert!(waiting.iter().all(|message| message.id != 1));
    task.abort();
}

/// Takes five requests every two seconds, even those that it refuses: the messages up to the fifth.
#[derive(Default)]
struct Quota {
    taken: Mutex<Vec<Instant>>,
    sent: Mutex<Vec<i64>>,
}

impl Channel for Quota {
    fn name(&self) -> &'static str {
        "test"
    }
    fn send<'a>(&'a self, message: &'a Message) -> BoxFuture<'a, Result<()>> {
        Box::pin(async {
            let mut taken = self.taken.lock().unwrap();
            taken.retain(|at| at.elapsed() < Duration::from_secs(2));
            ensure!(taken.len() < 5, "HTTP 429");
            taken.push(Instant::now());
            ensure!(message.id > 5, Refused("HTTP 400".into()));
            self.sent.lock().unwrap().push(message.id);
            Ok(())
        })
    }
}

#[tokio::test(start_paused = true)]
async fn refused_messages_do_not_use_up_the_limit_of_the_service() {
    let messages = (1..=6).map(|id| message(id, now())).collect();
    let channel = Arc::new(Quota::default());
    let outbox = Arc::new(Waiting(Mutex::new(messages)));
    let task = tokio::spawn(drain(channel.clone(), outbox, Arc::default()));
    sleep(Duration::from_secs(11)).await;
    assert_eq!(*channel.sent.lock().unwrap(), [6]);
    task.abort();
}

/// Two messages, and an application that can no longer be read.
struct Unreadable(Waiting);

impl Outbox for Unreadable {
    fn next_alert(
        &self,
        channel: &'static str,
        after: Place,
    ) -> BoxFuture<'_, Result<Option<Message>>> {
        Box::pin(async move {
            let next = self.0.next_alert(channel, after).await?;
            next.map(Some).context("unreadable")
        })
    }
    fn alert_sent<'a>(&'a self, message: &'a Message) -> BoxFuture<'a, Result<()>> {
        self.0.alert_sent(message)
    }
}

#[tokio::test(start_paused = true)]
async fn a_refused_message_has_its_turn_despite_an_unreadable_application() {
    let messages = vec![message(1, now()), message(2, now())];
    let outbox = Arc::new(Unreadable(Waiting(Mutex::new(messages))));
    let channel = Picky::new([1]);
    let task = tokio::spawn(drain(channel.clone(), outbox, Arc::default()));
    sleep(Duration::from_secs(9)).await;
    assert_eq!(channel.tried(), [(0, 1), (0, 2)]);
    sleep(Duration::from_secs(2)).await;
    assert_eq!(channel.tried(), [(10, 1)]);
    task.abort();
}

#[tokio::test(start_paused = true)]
async fn a_message_too_old_does_not_hasten_the_next_attempt() {
    let outbox = Arc::new(Waiting(Mutex::new(vec![message(1, now())])));
    let channel = Picky::new([1]);
    let task = tokio::spawn(drain(channel.clone(), outbox.clone(), Arc::default()));
    sleep(Duration::from_secs(29)).await;
    let too_old = message(2, now() - 25 * HOUR);
    outbox.0.lock().unwrap().push(too_old);
    sleep(Duration::from_secs(100)).await;
    assert_eq!(channel.tried(), [(0, 1), (10, 1), (30, 1), (70, 1)]);
    assert_eq!(outbox.0.lock().unwrap().len(), 1);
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
        let shown = format!("{error:#} {error:?}");
        assert!(
            shown.contains("refused") && !shown.contains("secret"),
            "{shown}"
        );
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

/// An SMTP server without TLS, which answers this to a mail. Gives the received lines, up to the end of the exchange.
async fn smtp(answer: &'static str) -> (u16, JoinHandle<Vec<String>>) {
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
            let reply = match &*line {
                "." => answer,
                _ if data => "",
                "DATA" => "354 go on",
                _ => "250 yes",
            };
            data = line != "." && (data || line == "DATA");
            if !reply.is_empty() {
                let reply = format!("{reply}\r\n");
                stream.write_all(reply.as_bytes()).await.unwrap();
            }
            lines.push(line);
        }
    });
    (port, lines)
}

#[tokio::test]
async fn a_local_relay_gets_a_readable_mail() {
    let (port, lines) = smtp("250 received").await;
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

/// A wrong setting, a limit or an outage would stop the next messages too.
#[tokio::test]
async fn a_service_refuses_a_message_or_is_unavailable() {
    for (status, refuses) in [
        ("400 Bad Request", true),
        ("401 Unauthorized", false),
        ("403 Forbidden", true),
        ("408 Request Timeout", false),
        ("413 Content Too Large", true),
        ("429 Too Many Requests", false),
        ("503 Service Unavailable", false),
    ] {
        let (address, _request) = http(status).await;
        let error = webhook(&address).unwrap().send(&message(1, now())).await;
        assert_eq!(error.unwrap_err().is::<Refused>(), refuses, "{status}");
    }
    for (answer, code, refuses) in [
        ("451 try again", 451, false),
        ("525 account disabled", 525, false),
        ("535 wrong password", 535, false),
        ("552 too big", 552, true),
        ("554 not wanted", 554, true),
    ] {
        let (port, _lines) = smtp(answer).await;
        let mail = mail(&format!("smtp://127.0.0.1:{port}"), "a@b.test", None).unwrap();
        let error = mail.send(&message(1, now())).await.unwrap_err();
        assert_eq!(error.is::<Refused>(), refuses, "{answer}");
        assert_eq!(error.to_string(), format!("SMTP {code}"));
    }
}

#[tokio::test]
async fn a_password_never_leaves_without_encryption() {
    let (port, lines) = smtp("250 received").await;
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
