//! The Unix stream to Veille. Nothing is sent twice, unless the kernel refused everything because Veille
//! restarted. What cannot be sent is counted, then dropped.
use crate::{entry::Frames, masking::Text};
#[cfg(not(unix))]
use elsewhere::UnixStream;
#[cfg(unix)]
use std::os::unix::{fs::OpenOptionsExt, net::UnixStream};
use std::{
    fs::File,
    io::{self, Write},
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
use veille_protocol::{MAX_NAME, encode_application};

/// Veille reads at once. One that hangs must not hold the queue.
const WRITE_TIMEOUT: Duration = Duration::from_secs(1);
/// Time left to Veille after it refused a connection.
const RETRY: Duration = Duration::from_millis(100);
/// Veille closes a silent stream after 60 seconds. It is opened again before that.
const IDLE: Duration = Duration::from_secs(30);
/// The report of the losses stops there: beyond, the count is a minimum.
const MAX_REPORT: u64 = 1 << 20;

pub(crate) struct Transport {
    path: PathBuf,
    /// Begins each stream.
    greeting: Frames,
    /// With the date of its last send.
    stream: Option<(UnixStream, Instant)>,
    refused_at: Option<Instant>,
    /// Losses that are not reported yet.
    lost: u32,
}

impl Transport {
    /// The name of the application goes before what it sends. Without one, Veille takes it for its first application.
    pub fn new(path: PathBuf, application: &str) -> Self {
        let name = Text::line(application, MAX_NAME).value;
        let name = Some(name.trim()).filter(|name| !name.is_empty());
        Self {
            path,
            greeting: Frames::one(name.and_then(encode_application)),
            stream: None,
            refused_at: None,
            lost: 0,
        }
    }

    pub fn send(&mut self, frames: &Frames) {
        let sent = self.write(&frames.bytes);
        if sent < frames.bytes.len() {
            self.lose(frames.count - complete_frames(&frames.bytes, sent));
        }
    }

    pub fn lose(&mut self, events: u32) {
        self.lost = self.lost.saturating_add(events);
        if self.lost > 0 && self.report().is_ok() {
            self.lost = 0;
        }
    }

    /// Leaves the count in a file that Veille reads when it is back. Appending four bytes is atomic between
    /// processes.
    fn report(&self) -> io::Result<()> {
        let mut path = self.path.clone().into_os_string();
        path.push(".lost");
        let mut options = File::options();
        options.append(true).create(true);
        // Its folder belongs to another account: a link would lead to a file of the application, and a pipe would
        // block it.
        #[cfg(unix)]
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        let mut file = options.open(path)?;
        // Veille locks the file while it empties it.
        while_locked(|| file.try_lock_shared().map_err(Into::into))?;
        if file.metadata()?.len() < MAX_REPORT {
            file.write_all(&self.lost.to_be_bytes())?;
        }
        Ok(())
    }

    /// How many bytes the kernel took.
    fn write(&mut self, bytes: &[u8]) -> usize {
        let reused = self.stream.take_if(|(_, sent_at)| sent_at.elapsed() < IDLE);
        self.stream = None;
        if let Some((stream, _)) = reused {
            let sent = self.write_to(stream, bytes);
            if sent > 0 {
                return sent;
            }
            // Veille restarted since the last send. The kernel took nothing: trying once more cannot send twice.
        }
        self.connect()
            .map_or(0, |stream| self.write_to(stream, bytes))
    }

    fn write_to(&mut self, mut stream: UnixStream, bytes: &[u8]) -> usize {
        let mut rest = bytes;
        while !rest.is_empty() {
            match stream.write(rest) {
                Ok(sent) if sent > 0 => rest = rest.get(sent..).unwrap_or_default(),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                // Veille is gone or the frame is cut: the next send opens a new stream.
                _ => return bytes.len() - rest.len(),
            }
        }
        self.stream = Some((stream, Instant::now()));
        bytes.len()
    }

    fn connect(&mut self) -> Option<UnixStream> {
        if self.refused_at.is_some_and(|at| at.elapsed() < RETRY) {
            return None;
        }
        let stream = UnixStream::connect(&self.path).and_then(|mut stream| {
            stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
            stream.write_all(&self.greeting.bytes)?;
            Ok(stream)
        });
        self.refused_at = stream.is_err().then(Instant::now);
        stream.ok()
    }
}

/// The stream of Windows is still unstable in the standard library. An application written there must compile: it
/// records nothing.
#[cfg(not(unix))]
mod elsewhere {
    use std::{io, path::Path, time::Duration};

    pub(super) enum UnixStream {}

    impl UnixStream {
        pub fn connect(_: &Path) -> io::Result<Self> {
            Err(io::ErrorKind::Unsupported.into())
        }

        pub fn set_write_timeout(&self, _: Option<Duration>) -> io::Result<()> {
            match *self {}
        }
    }

    impl io::Write for UnixStream {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            match *self {}
        }

        fn flush(&mut self) -> io::Result<()> {
            match *self {}
        }
    }
}

/// Waits one millisecond at most.
fn while_locked(mut lock: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    for _ in 0..5 {
        match lock() {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            result => return result,
        }
        thread::sleep(Duration::from_micros(200));
    }
    Err(io::ErrorKind::WouldBlock.into())
}

/// Veille reads the frames that are complete, at the start of a send that was cut.
fn complete_frames(bytes: &[u8], sent: usize) -> u32 {
    let mut rest = bytes.get(..sent).unwrap_or_default();
    let mut frames = 0;
    while let Some((length, after)) = rest.split_first_chunk()
        && let Some(after) = after.get(u16::from_be_bytes(*length).into()..)
    {
        rest = after;
        frames += 1;
    }
    frames
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Read, os::unix::net::UnixListener};
    use tempfile::TempDir;

    fn socket() -> (TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("events.sock");
        (folder, path)
    }

    fn frame(byte: u8) -> Frames {
        Frames {
            bytes: vec![0, 1, byte],
            count: 1,
        }
    }

    fn lost(path: &std::path::Path) -> u32 {
        let bytes = fs::read(path.with_added_extension("lost")).unwrap_or_default();
        let counts = bytes.as_chunks().0.iter();
        counts.map(|count| u32::from_be_bytes(*count)).sum()
    }

    #[test]
    fn a_restart_between_two_sends_loses_nothing() {
        let (_folder, path) = socket();
        let mut transport = Transport::new(path.clone(), "");
        for byte in 1..=2 {
            let listener = UnixListener::bind(&path).unwrap();
            transport.send(&frame(byte));
            transport.send(&frame(byte));
            let (mut client, _) = listener.accept().unwrap();
            let mut read = [0; 6];
            client.read_exact(&mut read).unwrap();
            assert_eq!(read, [0, 1, byte, 0, 1, byte]);
            fs::remove_file(&path).unwrap();
        }
        assert_eq!(lost(&path), 0);
    }

    #[test]
    fn each_stream_begins_with_the_name_of_the_application() {
        let (_folder, path) = socket();
        let shop = Frames::one(encode_application("Shop")).bytes;
        for (name, greeting) in [("Shop", &shop), (" Shop\n", &shop), ("\n", &vec![])] {
            let mut transport = Transport::new(path.clone(), name);
            for byte in 1..=2 {
                let listener = UnixListener::bind(&path).unwrap();
                transport.send(&frame(byte));
                transport.send(&frame(byte));
                let (mut client, _) = listener.accept().unwrap();
                let mut read = vec![0; greeting.len() + 6];
                client.read_exact(&mut read).unwrap();
                assert_eq!(read, [greeting, &[0, 1, byte, 0, 1, byte][..]].concat());
                fs::remove_file(&path).unwrap();
            }
        }
        assert_eq!(lost(&path), 0);
    }

    #[test]
    fn a_silent_stream_is_opened_again() {
        let (_folder, path) = socket();
        let listener = UnixListener::bind(&path).unwrap();
        let mut transport = Transport::new(path, "");
        transport.send(&frame(1));
        let (mut first, _) = listener.accept().unwrap();
        if let Some((_, sent_at)) = &mut transport.stream {
            *sent_at = Instant::now().checked_sub(IDLE).unwrap();
        }
        transport.send(&frame(2));
        let mut read = Vec::new();
        first.read_to_end(&mut read).unwrap();
        assert_eq!(read, [0, 1, 1]);
        assert!(listener.accept().is_ok());
    }

    #[test]
    fn without_veille_the_losses_wait_for_it() {
        let (_folder, path) = socket();
        let mut transport = Transport::new(path.clone(), "");
        transport.send(&frame(1));
        transport.send(&frame(2));
        assert_eq!(lost(&path), 2);
        // Then it answers, once the delay is over.
        let _listener = UnixListener::bind(&path).unwrap();
        thread::sleep(RETRY);
        transport.send(&frame(3));
        assert_eq!(lost(&path), 2);
    }

    #[test]
    fn losses_that_cannot_be_reported_are_kept_for_the_next_time() {
        let (_folder, path) = socket();
        let mut transport = Transport::new(path.clone(), "");
        let report = path.with_added_extension("lost");
        let locked = File::create(&report).unwrap();
        locked.lock().unwrap();
        transport.send(&frame(1));
        assert_eq!(lost(&path), 0);
        locked.unlock().unwrap();
        transport.send(&frame(2));
        assert_eq!(lost(&path), 2);
        // Its size has a limit.
        locked.set_len(MAX_REPORT).unwrap();
        transport.send(&frame(3));
        assert_eq!(locked.metadata().unwrap().len(), MAX_REPORT);
    }

    #[test]
    fn a_report_of_losses_neither_follows_a_link_nor_waits_for_a_pipe() {
        let (folder, path) = socket();
        let (report, file) = (
            path.with_added_extension("lost"),
            folder.path().join("file"),
        );
        fs::write(&file, "ours").unwrap();
        std::os::unix::fs::symlink(&file, &report).unwrap();
        let mut transport = Transport::new(path, "");
        transport.send(&frame(1));
        assert_eq!(fs::read(&file).unwrap(), b"ours");
        fs::remove_file(&report).unwrap();
        let made = std::process::Command::new("mkfifo").arg(&report).status();
        assert!(made.unwrap().success());
        // Opened without the flag, this never returns.
        transport.send(&frame(2));
        assert_eq!(transport.lost, 2);
    }

    #[test]
    fn a_folder_that_is_missing_is_never_created() {
        let folder = tempfile::tempdir().unwrap();
        let missing = folder.path().join("missing");
        Transport::new(missing.join("events.sock"), "").send(&frame(1));
        assert!(!missing.exists());
    }

    #[test]
    fn a_send_that_is_cut_only_counts_what_is_missing() {
        let (_folder, path) = socket();
        let listener = UnixListener::bind(&path).unwrap();
        let mut transport = Transport::new(path.clone(), "");
        transport.send(&frame(1));
        let (mut client, _) = listener.accept().unwrap();
        client.read_exact(&mut [0; 3]).unwrap();
        // Nobody reads: the buffer is full before the end.
        let one = [&[4, 0][..], &[7; 1024]].concat();
        let frames = Frames {
            bytes: one.repeat(4096),
            count: 4096,
        };
        transport.send(&frames);
        let mut read = Vec::new();
        client.read_to_end(&mut read).unwrap();
        let complete = u32::try_from(read.len() / one.len()).unwrap();
        assert!(complete > 0);
        assert_eq!(lost(&path), 4096 - complete);
        // Nothing is sent again on another stream.
        listener.set_nonblocking(true).unwrap();
        let again = listener.accept().unwrap_err();
        assert_eq!(again.kind(), io::ErrorKind::WouldBlock);
    }
}
