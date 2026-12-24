//! The socket of a Veille that only listens.
use std::{
    io::Read,
    os::unix::net::{UnixListener, UnixStream},
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};
use veille_protocol::{Event, Frame, parse_frame};

/// What Veille received.
#[derive(Clone, Default)]
pub struct Received(pub Arc<(Mutex<Vec<Frame>>, Condvar)>);

impl Received {
    pub fn listen(&self, listener: UnixListener) {
        let received = self.clone();
        std::thread::spawn(move || {
            for client in listener.incoming().map(Result::unwrap) {
                // A scheduler and its commands write at the same time.
                let received = received.clone();
                std::thread::spawn(move || received.read(client));
            }
        });
    }

    fn read(&self, mut client: UnixStream) {
        let mut length = [0; 2];
        while client.read_exact(&mut length).is_ok() {
            let mut frame = vec![0; u16::from_be_bytes(length).into()];
            client.read_exact(&mut frame).unwrap();
            let (frames, arrived) = &*self.0;
            frames.lock().unwrap().push(parse_frame(&frame).unwrap());
            arrived.notify_all();
        }
    }

    /// Waits for the first frame that has an answer.
    pub fn find<T>(&self, answer: impl Fn(&Frame) -> Option<T>) -> T {
        let (frames, arrived) = &*self.0;
        let mut found = None;
        let missing = |frames: &mut Vec<Frame>| {
            found = frames.iter().find_map(&answer);
            found.is_none()
        };
        let wait = Duration::from_secs(5);
        let (frames, _) = arrived
            .wait_timeout_while(frames.lock().unwrap(), wait, missing)
            .unwrap();
        found.unwrap_or_else(|| panic!("nothing among {frames:#?}"))
    }

    pub fn event(&self, is_expected: impl Fn(&Event) -> bool) -> Event {
        self.find(|frame| match frame {
            Frame::Event(event) if is_expected(event) => Some(*event.clone()),
            _ => None,
        })
    }
}
