//! The connections of the agents.
use super::RawFrame;
use crate::protocol::{MAX_EVENT, parse_application};
use axum::serve::Listener;
use socket2::SockRef;
use std::{io, net::Shutdown, os::fd::AsFd, pin::pin, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader},
    net::{UnixListener, UnixStream},
    sync::{Notify, Semaphore, mpsc, watch},
    time::timeout,
};

/// A persistent PHP worker holds a place. Beyond, the oldest stream gives its own: the agent opens another one.
const CLIENTS: usize = 256;
const READ_BUFFER: usize = 4096;
/// An agent connects to send at once.
const FIRST_FRAME: Duration = Duration::from_secs(5);
/// Only a stream that was already used may rest between two requests.
const NEXT_FRAME: Duration = Duration::from_secs(60);
/// From the first byte of a frame to its last one.
const WHOLE_FRAME: Duration = Duration::from_secs(1);
/// Time left to read what was delivered, after a limit or where the system cannot refuse new writes.
const LAST_FRAMES: Duration = Duration::from_millis(100);

/// Whether a socket closed for reading keeps what it already received. macOS throws it away.
const KEEPS_DELIVERED: bool = cfg!(target_os = "linux");

/// Makes any later write or connection fail: the agent then counts it as lost. What the kernel already
/// holds can still be read.
fn refuse_more(socket: &impl AsFd) {
    let _ = SockRef::from(socket).shutdown(Shutdown::Read);
}

pub(super) async fn accept(
    mut listener: UnixListener,
    frames: mpsc::Sender<RawFrame>,
    mut stopped: watch::Receiver<()>,
) {
    // One more, for the stream that arrives: the oldest one leaves for it, not before it.
    let clients = Arc::new(Semaphore::new(CLIENTS + 1));
    let crowded = Arc::new(Notify::new());
    let place = async || {
        if clients.available_permits() == 0 {
            crowded.notify_one();
        }
        clients.clone().acquire_owned().await
    };
    let task = stopped.clone();
    let serve = |client, place| {
        let (frames, stopped, crowded) = (frames.clone(), task.clone(), crowded.clone());
        tokio::spawn(async move {
            let _place = place;
            serve_client(client, frames, stopped, &crowded).await;
        });
    };
    let open = async {
        while let Ok(place) = place().await {
            // The listener of axum waits when file descriptors run out.
            let (client, _) = Listener::accept(&mut listener).await;
            serve(client, place);
        }
    };
    tokio::select! {
        () = open => {}
        _ = stopped.changed() => {}
    }
    if KEEPS_DELIVERED {
        refuse_more(&listener);
    }
    // Some agents may have connected and written without being accepted yet.
    let Ok(listener) = listener.into_std() else {
        return;
    };
    while let Ok((client, _)) = listener.accept() {
        if client.set_nonblocking(true).is_ok()
            && let Ok(client) = UnixStream::from_std(client)
            && let Ok(place) = place().await
        {
            serve(client, place);
        }
    }
}

async fn serve_client(
    mut client: UnixStream,
    frames: mpsc::Sender<RawFrame>,
    mut stopped: watch::Receiver<()>,
    crowded: &Notify,
) {
    let (read, write) = client.split();
    let mut read = pin!(read_client(read, frames));
    tokio::select! {
        () = &mut read => return,
        _ = stopped.changed() => {}
        () = crowded.notified() => {}
    }
    if KEEPS_DELIVERED {
        refuse_more(write.as_ref());
        read.await;
    } else {
        let _ = timeout(LAST_FRAMES, read).await;
    }
}

/// After a pause of the whole program, every limit is over before anything says what arrived meanwhile.
async fn within<T>(limit: Duration, work: impl Future<Output = T>) -> Option<T> {
    let mut work = pin!(work);
    if let Ok(done) = timeout(limit, &mut work).await {
        return Some(done);
    }
    timeout(LAST_FRAMES, work).await.ok()
}

async fn read_client(client: impl AsyncRead + Unpin, frames: mpsc::Sender<RawFrame>) {
    let mut client = BufReader::with_capacity(READ_BUFFER, client);
    let mut application = Arc::<str>::default();
    let mut rest = FIRST_FRAME;
    // The rest between two frames has its own limit, so wait for a first byte before the frame.
    while matches!(within(rest, client.fill_buf()).await, Some(Ok(_))) {
        let Some(Ok(data)) = within(WHOLE_FRAME, read_frame(&mut client)).await else {
            return;
        };
        rest = NEXT_FRAME;
        if let Some(name) = parse_application(&data) {
            // Said again before each entry, it is almost always the same.
            if *application != *name {
                application = name.into();
            }
            continue;
        }
        let broken = data.is_empty();
        let application = application.clone();
        let frame = RawFrame { application, data };
        if frames.send(frame).await.is_err() || broken {
            return;
        }
    }
}

/// An empty frame counts as invalid. It also stands for one that is too long: the rest of its stream can no
/// longer be read.
async fn read_frame(client: &mut (impl AsyncRead + Unpin)) -> io::Result<Vec<u8>> {
    let length = usize::from(client.read_u16().await?);
    let mut frame = vec![0; if length > MAX_EVENT { 0 } else { length }];
    client.read_exact(&mut frame).await?;
    Ok(frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::encode_application;
    use std::{io::Write, os::unix::net};
    use tokio::{
        io::AsyncWriteExt,
        time::{Instant, sleep},
    };

    fn framed(data: &[u8]) -> Vec<u8> {
        let length = u16::try_from(data.len()).unwrap();
        [&length.to_be_bytes(), data].concat()
    }

    #[tokio::test]
    async fn frames_are_read_split_together_or_truncated() {
        let (mut client, server) = UnixStream::pair().unwrap();
        let (sender, mut frames) = mpsc::channel(2);
        let task = tokio::spawn(read_client(server, sender));
        for part in [&[0][..], &[3, 1]] {
            client.write_all(part).await.unwrap();
            tokio::task::yield_now().await;
            assert!(frames.try_recv().is_err());
        }
        let rest = [&[2, 3][..], &framed(&[7, 8]), &[0, 3, 9]].concat();
        client.write_all(&rest).await.unwrap();
        client.shutdown().await.unwrap();
        assert_eq!(frames.recv().await.unwrap().data, [1, 2, 3]);
        assert_eq!(frames.recv().await.unwrap().data, [7, 8]);
        task.await.unwrap();
        assert!(frames.recv().await.is_none());
    }

    #[tokio::test]
    async fn a_name_applies_to_the_next_frames_of_its_stream() {
        let (mut client, server) = UnixStream::pair().unwrap();
        let (sender, mut frames) = mpsc::channel(8);
        let named = |name| framed(&encode_application(name).unwrap());
        let unreadable = framed(&[0x93, 1, 4, 0xa0]);
        let parts = [
            framed(&[1]),
            named("Shop"),
            framed(&[2]),
            named("Shop"),
            unreadable.clone(),
            named("Blog"),
            framed(&[3]),
        ];
        client.write_all(&parts.concat()).await.unwrap();
        client.shutdown().await.unwrap();
        read_client(server, sender).await;
        for (name, data) in [
            ("", &[1][..]),
            ("Shop", &[2]),
            ("Shop", &unreadable[2..]),
            ("Blog", &[3]),
        ] {
            let frame = frames.recv().await.unwrap();
            assert_eq!((&*frame.application, &*frame.data), (name, data));
        }
        assert!(frames.recv().await.is_none());
    }

    #[tokio::test]
    async fn an_invalid_length_closes_only_this_client() {
        for length in [0, u16::try_from(MAX_EVENT).unwrap() + 1, u16::MAX] {
            let (mut client, server) = UnixStream::pair().unwrap();
            let (sender, mut frames) = mpsc::channel(2);
            client.write_all(&length.to_be_bytes()).await.unwrap();
            client.write_all(&[1, 1]).await.unwrap();
            timeout(WHOLE_FRAME / 2, read_client(server, sender))
                .await
                .unwrap();
            assert!(frames.recv().await.unwrap().data.is_empty());
            assert!(frames.recv().await.is_none());
        }
    }

    #[tokio::test]
    async fn stopping_reads_what_was_delivered_and_refuses_the_rest() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("events.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let (stop, stopped) = watch::channel(());
        let (sender, mut frames) = mpsc::channel(1);
        tokio::spawn(accept(listener, sender, stopped));

        let mut known = net::UnixStream::connect(&path).unwrap();
        known.write_all(&framed(&[1])).unwrap();
        assert_eq!(frames.recv().await.unwrap().data, [1]);
        let mut idle = net::UnixStream::connect(&path).unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
        // Without yielding: the queue is full, and the last stream is not accepted yet.
        for n in 2..=4 {
            known.write_all(&framed(&[n])).unwrap();
        }
        let mut waiting = net::UnixStream::connect(&path).unwrap();
        waiting.write_all(&framed(&[5])).unwrap();
        drop(stop);
        tokio::time::sleep(Duration::from_millis(10)).await;

        if KEEPS_DELIVERED {
            for stream in [&mut known, &mut idle, &mut waiting] {
                let refused = stream.write_all(&framed(&[9])).unwrap_err();
                assert_eq!(refused.kind(), io::ErrorKind::BrokenPipe);
            }
        }
        let refused = net::UnixStream::connect(&path).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::ConnectionRefused);
        let mut seen = Vec::new();
        while let Some(frame) = timeout(Duration::from_secs(1), frames.recv())
            .await
            .unwrap()
        {
            seen.extend(frame.data);
        }
        seen.sort_unstable();
        assert_eq!(seen, [2, 3, 4, 5]);
    }

    #[tokio::test]
    async fn the_oldest_stream_leaves_only_when_another_one_needs_its_place() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("events.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let (_running, stopped) = watch::channel(());
        let (sender, mut frames) = mpsc::channel(1);
        tokio::spawn(accept(listener, sender, stopped));
        let mut open = async || {
            let mut stream = UnixStream::connect(&path).await.unwrap();
            stream.write_all(&framed(&[1])).await.unwrap();
            frames.recv().await.unwrap();
            stream
        };
        let mut streams = Vec::new();
        for _ in 0..CLIENTS {
            streams.push(open().await);
        }
        let mut oldest = streams.remove(0);
        // On macOS, a stream that leaves is still read for a while.
        let mut closed = async |limit| timeout(limit, oldest.read_u8()).await.is_ok();
        assert!(!closed(LAST_FRAMES * 2).await);
        let _another = open().await;
        assert!(closed(LAST_FRAMES * 20).await);
    }

    #[tokio::test]
    async fn frames_stay_in_order_when_the_reader_is_slow() {
        let (mut client, server) = UnixStream::pair().unwrap();
        let (sender, mut frames) = mpsc::channel(1);
        let task = tokio::spawn(read_client(server, sender));
        // Smaller and larger than the read buffer.
        let sizes = [1, 40, 255, 256, 4093, 4094, 4096, 9000, MAX_EVENT];
        let sent = (0..=u8::MAX)
            .cycle()
            .zip(sizes.into_iter().cycle())
            .take(40 * sizes.len())
            .map(|(byte, size)| vec![byte; size])
            .collect::<Vec<_>>();
        let bytes = sent.iter().flat_map(|f| framed(f)).collect::<Vec<_>>();
        let writer = tokio::spawn(async move {
            client.write_all(&bytes).await.unwrap();
            client.shutdown().await.unwrap();
        });
        for frame in sent {
            assert_eq!(frames.recv().await.unwrap().data, frame);
        }
        writer.await.unwrap();
        task.await.unwrap();
        assert!(frames.recv().await.is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_first_frame_has_less_time_than_the_next_ones() {
        let cases: &[(&[u8], u128)] = &[
            (&[], 5),                 // never used
            (&[0], 1),                // incomplete prefix
            (&[0, 2, 8], 1),          // incomplete first body
            (&[0, 1, 7], 60),         // rest after a frame
            (&[0, 1, 7, 0, 2, 8], 1), // incomplete next body
        ];
        for &(data, seconds) in cases {
            let (mut client, server) = UnixStream::pair().unwrap();
            let (sender, mut frames) = mpsc::channel(2);
            let start = Instant::now();
            client.write_all(data).await.unwrap();
            read_client(server, sender).await;
            let elapsed = start.elapsed().as_millis();
            let limit = seconds * 1000 + LAST_FRAMES.as_millis();
            let expected = limit..=limit + 1;
            assert!(expected.contains(&elapsed), "{elapsed}");
            if data.starts_with(&[0, 1, 7]) {
                assert_eq!(frames.recv().await.unwrap().data, [7]);
            }
            assert!(frames.recv().await.is_none());
        }
    }

    /// As after a pause of the whole program: the limit is over, and the frames were there before it.
    #[tokio::test(start_paused = true)]
    async fn frames_delivered_during_a_pause_are_read() {
        let (mut client, server) = UnixStream::pair().unwrap();
        let (sender, mut frames) = mpsc::channel(8);
        tokio::spawn(read_client(server, sender));
        let late = LAST_FRAMES / 2;
        for (pause, part) in [
            (FIRST_FRAME + late, &framed(&[1])[..]),
            (NEXT_FRAME + late, &[0, 2, 7]),
            (WHOLE_FRAME + late, &[8]),
        ] {
            sleep(pause).await;
            client.write_all(part).await.unwrap();
        }
        assert_eq!(frames.recv().await.unwrap().data, [1]);
        assert_eq!(frames.recv().await.unwrap().data, [7, 8]);
    }
}
