//! Everything that is slow happens on one thread: masking, encoding, and writing to Veille. The threads of the
//! application only leave their entries in its queue.
use crate::{
    entry::{Finished, Frames, Origin},
    transport::Transport,
};
use std::{
    iter,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed},
        mpsc,
    },
    thread::{self, Thread},
    time::Duration,
};
use veille_protocol::Schedule;

/// About the memory that the queue may take. Beyond, the entries are lost, and counted.
const MAX_QUEUED: usize = 8 << 20;
/// Time left to the queue when the application stops. Finding the names of the first stack takes more than one
/// second in a program that is not optimized. Docker kills the program after ten seconds.
const LAST_ENTRIES: Duration = Duration::from_secs(5);

/// The thread lets the entries gather for this long, because waking it up costs more to the application than
/// recording a short request.
const PAUSE: Duration = Duration::from_millis(20);

enum Message {
    Entry(Box<Finished>),
    Schedule(Schedule),
    /// Answered once everything before it is sent.
    Flush(mpsc::Sender<()>),
}

#[derive(Default)]
struct Pressure {
    /// Bytes in the queue.
    queued: AtomicUsize,
    /// Events that entered it and are not sent yet.
    waiting: AtomicU32,
    /// Events that did not enter it.
    lost: AtomicU32,
}

/// Where the application leaves its entries. It never waits.
#[derive(Clone)]
pub(crate) struct Queue {
    messages: mpsc::Sender<Message>,
    pressure: Arc<Pressure>,
    /// Without it, the queue refuses everything.
    thread: Option<Thread>,
}

/// Sends what is left when the application stops.
pub(crate) struct LastEntries {
    queue: Queue,
    socket: PathBuf,
    limit: Duration,
}

/// Starts the thread, which stops with the last copy of its queue.
pub(crate) fn start(transport: Transport, origin: Origin) -> Queue {
    let (messages, received) = mpsc::channel();
    let pressure = Arc::<Pressure>::default();
    let work = {
        let pressure = pressure.clone();
        move || {
            work(&received, &pressure, &origin, transport);
        }
    };
    let started = thread::Builder::new().name("veille".to_owned()).spawn(work);
    Queue {
        messages,
        pressure,
        thread: started.ok().map(|handle| handle.thread().clone()),
    }
}

impl Queue {
    pub fn send(&self, finished: Finished) {
        let Pressure {
            queued,
            waiting,
            lost,
        } = &*self.pressure;
        let (weight, events) = (finished.weight(), finished.event_count());
        waiting.fetch_add(events, Relaxed);
        if queued.fetch_add(weight, Relaxed) + weight <= MAX_QUEUED
            && self.messages.send(Message::Entry(finished.into())).is_ok()
        {
            return;
        }
        queued.fetch_sub(weight, Relaxed);
        waiting.fetch_sub(events, Relaxed);
        lost.fetch_add(events, Relaxed);
    }

    /// One comes each minute at most.
    pub fn announce(&self, schedule: Schedule) {
        let _ = self.messages.send(Message::Schedule(schedule));
    }

    pub fn last_entries(&self, socket: PathBuf) -> LastEntries {
        LastEntries {
            queue: self.clone(),
            socket,
            limit: LAST_ENTRIES,
        }
    }
}

impl Drop for LastEntries {
    fn drop(&mut self) {
        let Queue {
            messages,
            pressure,
            thread,
        } = &self.queue;
        let (done, sent) = mpsc::channel();
        let asked = messages.send(Message::Flush(done)).is_ok();
        // Ends its pause.
        thread.iter().for_each(Thread::unpark);
        if !asked || sent.recv_timeout(self.limit).is_err() {
            let refused = pressure.lost.swap(0, Relaxed);
            let missing = pressure.waiting.load(Relaxed).saturating_add(refused);
            Transport::new(self.socket.clone(), "").lose(missing);
        }
    }
}

fn work(
    messages: &mpsc::Receiver<Message>,
    pressure: &Pressure,
    origin: &Origin,
    mut transport: Transport,
) {
    while let Ok(first) = messages.recv() {
        // The application stops, and waits. The wake-up that ends the pause may be lost with that of this message.
        if !matches!(first, Message::Flush(_)) {
            thread::park_timeout(PAUSE);
        }
        for message in iter::once(first).chain(messages.try_iter()) {
            handle(message, pressure, origin, &mut transport);
        }
    }
}

fn handle(message: Message, pressure: &Pressure, origin: &Origin, transport: &mut Transport) {
    match message {
        Message::Entry(finished) => {
            let (weight, events) = (finished.weight(), finished.event_count());
            // Whatever happens to one entry, the next ones are sent.
            let encode = AssertUnwindSafe(|| origin.encode(*finished));
            match catch_unwind(encode) {
                Ok(sends) => sends.iter().for_each(|frames| transport.send(frames)),
                Err(_) => transport.lose(events),
            }
            pressure.queued.fetch_sub(weight, Relaxed);
            pressure.waiting.fetch_sub(events, Relaxed);
        }
        Message::Schedule(schedule) => transport.send(&Frames::one(schedule.encode())),
        Message::Flush(done) => {
            let _ = done.send(());
        }
    }
    transport.lose(pressure.lost.swap(0, Relaxed));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{entry::Entry, trace::Trace};
    use std::{io::Read, os::unix::net::UnixListener};
    use veille_protocol::Kind;

    fn finished(label: &str) -> Finished {
        let entry = Entry::new(Kind::Request, label.to_owned(), Trace::start(100));
        entry.finish(200).unwrap()
    }

    #[test]
    fn what_is_left_is_sent_when_the_application_stops() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("events.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let queue = start(Transport::new(path.clone(), ""), Origin::default());
        let last_entries = queue.last_entries(path);
        for index in 0..100 {
            queue.send(finished(&format!("GET /{index}")));
        }
        queue.announce(Schedule {
            start_us: 1,
            tasks: vec![("backup".to_owned(), 1)],
        });
        let pressure = queue.pressure.clone();
        drop((queue, last_entries));
        // What is sent leaves its room.
        assert_eq!(pressure.queued.load(Relaxed), 0);
        assert_eq!(pressure.waiting.load(Relaxed), 0);
        let (mut client, _) = listener.accept().unwrap();
        let mut read = Vec::new();
        client.read_to_end(&mut read).unwrap();
        assert!(read.windows(7).any(|bytes| bytes == b"GET /99"));
        assert!(read.windows(6).any(|bytes| bytes == b"backup"));
    }

    #[test]
    fn what_the_application_does_not_wait_for_is_counted() {
        let folder = tempfile::tempdir().unwrap();
        let socket = folder.path().join("events.sock");
        // Nothing leaves this queue.
        let (messages, _received) = mpsc::channel();
        let queue = Queue {
            messages,
            pressure: Arc::default(),
            thread: None,
        };
        queue.send(finished("GET /"));
        queue.send(finished("GET /"));
        // Refused, because the queue is full.
        queue.pressure.lost.store(3, Relaxed);
        let mut last_entries = queue.last_entries(socket.clone());
        last_entries.limit = Duration::ZERO;
        drop(last_entries);
        let lost = std::fs::read(socket.with_added_extension("lost")).unwrap();
        assert_eq!(lost, 5_u32.to_be_bytes());
    }

    #[test]
    fn without_a_thread_everything_is_counted() {
        let folder = tempfile::tempdir().unwrap();
        let socket = folder.path().join("events.sock");
        // As when the system refuses to start one.
        let (messages, _) = mpsc::channel();
        let queue = Queue {
            messages,
            pressure: Arc::default(),
            thread: None,
        };
        queue.send(finished("GET /"));
        drop(queue.last_entries(socket.clone()));
        let lost = std::fs::read(socket.with_added_extension("lost")).unwrap();
        assert_eq!(lost, 1_u32.to_be_bytes());
    }

    #[test]
    fn a_full_queue_refuses_and_counts() {
        let (messages, received) = mpsc::channel();
        let queue = Queue {
            messages,
            pressure: Arc::default(),
            thread: None,
        };
        let weight = finished("GET /").weight();
        for _ in 0..=MAX_QUEUED / weight {
            queue.send(finished("GET /"));
        }
        assert_eq!(received.try_iter().count(), MAX_QUEUED / weight);
        assert_eq!(queue.pressure.lost.load(Relaxed), 1);
        assert!(queue.pressure.queued.load(Relaxed) <= MAX_QUEUED);
    }
}
