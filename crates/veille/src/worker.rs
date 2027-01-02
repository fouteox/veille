//! Everything that is slow happens on one thread: masking, encoding, and writing to Veille. The threads of the
//! application only leave their entries in its queue.
use crate::{
    entry::{Finished, Frames, Origin, TaskNames},
    journal::{Batch, Line},
    transport::Transport,
};
use std::{
    collections::VecDeque,
    iter, mem,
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
    Line(Box<Line>),
    /// `None` when the application could not list its tasks.
    Schedule(Option<(TaskNames, Schedule)>),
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

impl Pressure {
    /// What was sent leaves its room.
    fn release(&self, weight: usize, events: u32) {
        self.queued.fetch_sub(weight, Relaxed);
        self.waiting.fetch_sub(events, Relaxed);
    }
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
    let worker = Worker {
        pressure: pressure.clone(),
        origin,
        transport,
        waiting: VecDeque::new(),
        lines: Batch::default(),
        names: None,
        tasks: Vec::new(),
    };
    let work = move || worker.run(&received);
    let started = thread::Builder::new().name("veille".to_owned()).spawn(work);
    Queue {
        messages,
        pressure,
        thread: started.ok().map(|handle| handle.thread().clone()),
    }
}

impl Queue {
    pub fn send(&self, finished: Finished) {
        let (weight, events) = (finished.weight(), finished.event_count());
        self.push(Message::Entry(finished.into()), weight, events, MAX_QUEUED);
    }

    /// The lines are lost first, when half of the queue is taken: the entries matter more.
    pub fn line(&self, line: Line) {
        if line.is_blank() {
            return;
        }
        let weight = line.weight();
        self.push(Message::Line(line.into()), weight, 1, MAX_QUEUED / 2);
    }

    fn push(&self, message: Message, weight: usize, events: u32, room: usize) {
        let Pressure {
            queued,
            waiting,
            lost,
        } = &*self.pressure;
        waiting.fetch_add(events, Relaxed);
        if queued.fetch_add(weight, Relaxed) + weight <= room && self.messages.send(message).is_ok()
        {
            return;
        }
        self.pressure.release(weight, events);
        lost.fetch_add(events, Relaxed);
    }

    /// One comes each minute at most.
    pub fn announce(&self, listed: Option<(TaskNames, Schedule)>) {
        let _ = self.messages.send(Message::Schedule(listed));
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

/// The thread that sends.
struct Worker {
    pressure: Arc<Pressure>,
    origin: Origin,
    transport: Transport,
    /// They wait here for the entries to leave, which matter more.
    waiting: VecDeque<Box<Line>>,
    /// They gather with those of the other entries.
    lines: Batch,
    /// Those of the last announcement.
    names: Option<TaskNames>,
    /// They wait here for the first announcement of this process, which says whether others have the same name.
    tasks: Vec<Finished>,
}

impl Worker {
    fn run(mut self, messages: &mpsc::Receiver<Message>) {
        while let Ok(first) = messages.recv() {
            // The application stops, and waits. The wake-up that ends the pause may be lost with that of this message.
            if !matches!(first, Message::Flush(_)) {
                thread::park_timeout(PAUSE);
            }
            for message in iter::once(first).chain(messages.try_iter()) {
                self.handle(message);
            }
            while let Some(line) = self.waiting.pop_front() {
                self.mask(&line);
                for message in messages.try_iter() {
                    self.handle(message);
                }
            }
            self.send_lines();
        }
    }

    fn handle(&mut self, message: Message) {
        match message {
            Message::Entry(finished) if finished.is_task() && self.names.is_none() => {
                self.tasks.push(*finished);
            }
            Message::Entry(finished) => self.send(*finished),
            Message::Line(line) => self.waiting.push_back(line),
            Message::Schedule(listed) => {
                if let Some((names, schedule)) = listed {
                    self.names = Some(names);
                    self.transport.send(&Frames::one(schedule.encode()));
                }
                // The tasks must not wait for a list that fails.
                self.names.get_or_insert_default();
                self.send_tasks();
            }
            Message::Flush(done) => {
                self.send_tasks();
                while let Some(line) = self.waiting.pop_front() {
                    self.mask(&line);
                }
                self.send_lines();
                // The process may end as soon as it is answered.
                self.transport.lose(self.pressure.lost.swap(0, Relaxed));
                let _ = done.send(());
            }
        }
        self.transport.lose(self.pressure.lost.swap(0, Relaxed));
    }

    fn send_tasks(&mut self) {
        for finished in mem::take(&mut self.tasks) {
            self.send(finished);
        }
    }

    fn send(&mut self, mut finished: Finished) {
        let (weight, events) = (finished.weight(), finished.event_count());
        if let Some(names) = &self.names {
            finished.name_task(names);
        }
        // Whatever happens to one entry, the next ones are sent.
        let encode = AssertUnwindSafe(|| self.origin.encode(finished));
        match catch_unwind(encode) {
            Ok(sends) => sends.iter().for_each(|frames| self.transport.send(frames)),
            Err(_) => self.transport.lose(events),
        }
        self.pressure.release(weight, events);
    }

    fn mask(&mut self, line: &Line) {
        self.lines.push(line, &self.origin.root);
        if self.lines.is_full() {
            self.send_lines();
        }
    }

    fn send_lines(&mut self) {
        let lines = mem::take(&mut self.lines);
        if lines.count() > 0 {
            self.transport.send(&lines.frames);
            self.transport.lose(lines.lost);
            self.pressure.release(lines.weight, lines.count());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{entry::Entry, trace::Trace};
    use std::{io::Read, os::unix::net::UnixListener};
    use veille_protocol::{Frame, Kind, parse_frame};

    fn finished(label: &str) -> Finished {
        let entry = Entry::new(Kind::Request, label.to_owned(), Trace::start(100));
        entry.finish(200).unwrap()
    }

    fn line(message: &str) -> Line {
        Line::outside(200, message.to_owned(), Vec::new())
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
        let schedule = Schedule {
            start_us: 1,
            tasks: vec![("backup".to_owned(), 1)],
        };
        queue.announce(Some((TaskNames::default(), schedule)));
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
    fn a_task_waits_for_the_list_that_says_whether_others_have_its_name() {
        let schedule = || Schedule {
            start_us: 1,
            tasks: Vec::new(),
        };
        let names = || {
            let mut names = TaskNames::default();
            names.add("backup".to_owned(), "0 2 * * *".to_owned());
            names.add("backup".to_owned(), "0 0 1 * *".to_owned());
            names
        };
        for (list, expected) in [
            (Some(Some(names())), "backup (0 2 * * *)"),
            (Some(None), "backup"),
            // The application stops before.
            (None, "backup"),
        ] {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("events.sock");
            let listener = UnixListener::bind(&path).unwrap();
            let queue = start(Transport::new(path.clone(), ""), Origin::default());
            let last_entries = queue.last_entries(path);
            let mut task = Entry::new(Kind::Task, "backup".to_owned(), Trace::start(100));
            task.schedule = "0 2 * * *".to_owned();
            queue.send(task.finish(200).unwrap());
            let command = Entry::new(Kind::Command, "backup".to_owned(), Trace::start(100));
            if let Some(listed) = list {
                queue.announce(listed.map(|names| (names, schedule())));
            }
            queue.send(command.finish(200).unwrap());
            let pressure = queue.pressure.clone();
            drop((queue, last_entries));
            assert_eq!(pressure.waiting.load(Relaxed), 0);
            let (mut client, _) = listener.accept().unwrap();
            let mut labels = Vec::new();
            let mut length = [0; 2];
            while client.read_exact(&mut length).is_ok() {
                let mut frame = vec![0; u16::from_be_bytes(length).into()];
                client.read_exact(&mut frame).unwrap();
                if let Frame::Event(event) = parse_frame(&frame).unwrap() {
                    labels.push(event.label);
                }
            }
            labels.sort();
            assert_eq!(labels, ["backup", expected]);
        }
    }

    #[test]
    fn the_lines_of_the_log_are_sent_too() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("events.sock");
        let listener = UnixListener::bind(&path).unwrap();
        // The socket holds less than these lines on some systems.
        let reading = thread::spawn(move || {
            let (mut client, _) = listener.accept().unwrap();
            let mut read = Vec::new();
            client.read_to_end(&mut read).unwrap();
            read
        });
        let queue = start(Transport::new(path.clone(), ""), Origin::default());
        let last_entries = queue.last_entries(path);
        // More than one write to Veille.
        for index in 0..3000 {
            queue.line(line(&format!("Order {index}")));
        }
        queue.line(line(" "));
        let pressure = queue.pressure.clone();
        drop((queue, last_entries));
        assert_eq!(pressure.queued.load(Relaxed), 0);
        assert_eq!(pressure.waiting.load(Relaxed), 0);
        let read = reading.join().unwrap();
        let orders = read.windows(6).filter(|bytes| bytes == b"Order ");
        assert_eq!(orders.count(), 3000);
    }

    #[test]
    fn the_entries_leave_before_the_lines_that_precede_them() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("events.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let (messages, received) = mpsc::channel();
        // More than what leaves at once.
        for _ in 0..3000 {
            messages.send(Message::Line(line("Order").into())).unwrap();
        }
        messages
            .send(Message::Entry(finished("GET /").into()))
            .unwrap();
        drop(messages);
        let worker = Worker {
            pressure: Arc::default(),
            origin: Origin::default(),
            transport: Transport::new(path, ""),
            waiting: VecDeque::new(),
            lines: Batch::default(),
            names: None,
            tasks: Vec::new(),
        };
        let sending = thread::spawn(move || worker.run(&received));
        let (mut client, _) = listener.accept().unwrap();
        let mut read = Vec::new();
        client.read_to_end(&mut read).unwrap();
        sending.join().unwrap();
        let place = |text: &[u8]| read.windows(text.len()).position(|bytes| bytes == text);
        assert!(place(b"GET /").unwrap() < place(b"Order").unwrap());
    }

    #[test]
    fn the_lines_of_the_log_leave_half_of_the_queue_to_the_entries() {
        let (messages, received) = mpsc::channel();
        let queue = Queue {
            messages,
            pressure: Arc::default(),
            thread: None,
        };
        let weight = line("Order").weight();
        for _ in 0..=MAX_QUEUED / 2 / weight {
            queue.line(line("Order"));
        }
        assert_eq!(received.try_iter().count(), MAX_QUEUED / 2 / weight);
        assert_eq!(queue.pressure.lost.load(Relaxed), 1);
        queue.send(finished("GET /"));
        assert_eq!(received.try_iter().count(), 1);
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
