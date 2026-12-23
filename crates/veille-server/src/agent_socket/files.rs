//! The files of the socket: its lock, the socket itself, and the losses that the agents note next to it.
use nix::libc;
use std::{
    fs::{self, File, Permissions, TryLockError},
    io::{self, Read, Seek, Write},
    os::unix::{
        fs::{FileTypeExt, OpenOptionsExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process,
};

/// Write without reading, for any account of the machine.
const WRITE_ONLY: u32 = 0o622;
/// Largest size of the loss file, the limit of the agent. Any account can write to it.
const MAX_LOSS_BYTES: u64 = 1 << 20;

pub struct AgentSocket {
    pub(super) listener: UnixListener,
    pub(super) losses: File,
    /// Kept for its lock. It holds the process number, for `php artisan reload` to know which one to stop.
    _pid: File,
}

/// The socket answers, so Veille runs.
pub fn check(path: &Path) -> io::Result<()> {
    UnixStream::connect(path).map(drop)
}

fn sibling(socket: &Path, suffix: &str) -> PathBuf {
    let mut path = socket.as_os_str().to_owned();
    path.push(suffix);
    path.into()
}

/// One program at a time, as long as the file stays open: the kernel releases this lock with the process, even
/// killed.
pub fn lock(path: &Path) -> io::Result<File> {
    let file = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            "Veille already runs with it",
        )),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

/// The file where an agent counts the events it could not send. It stays open, because Veille changes its
/// account after that when it starts as root.
fn open_losses(socket: &Path) -> io::Result<File> {
    let path = sibling(socket, ".lost");
    create_losses(&path).or_else(|error| {
        if error.kind() != io::ErrorKind::PermissionDenied {
            return Err(error);
        }
        // In a folder open to all, an agent that came first has created it for its own account.
        fs::remove_file(&path)?;
        create_losses(&path)
    })
}

fn create_losses(path: &Path) -> io::Result<File> {
    let file = File::options()
        .read(true)
        .append(true)
        .create(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    file.set_permissions(Permissions::from_mode(WRITE_ONLY))?;
    Ok(file)
}

/// An agent appends, on four bytes, the number of events it could not send. The file is emptied in place,
/// under a lock that an agent shares while it writes.
pub(super) fn take_losses(mut file: &File) -> io::Result<u64> {
    let mut bytes = Vec::new();
    file.try_lock()?;
    let taken = file
        .rewind()
        .and_then(|()| file.take(MAX_LOSS_BYTES).read_to_end(&mut bytes))
        .and_then(|_| file.set_len(0));
    file.unlock()?;
    taken?;
    let counts = bytes.as_chunks().0.iter();
    Ok(counts.map(|n| u64::from(u32::from_be_bytes(*n))).sum())
}

/// Listens in a folder where only the account of this program can write.
pub fn listen(path: &Path) -> io::Result<AgentSocket> {
    let mut pid = lock(&sibling(path, ".pid"))?;
    pid.set_len(0)?;
    write!(pid, "{}", process::id())?;
    let (listener, losses) = (bind(path)?, open_losses(path)?);
    fs::set_permissions(path, Permissions::from_mode(WRITE_ONLY))?;
    listener.set_nonblocking(true)?;
    Ok(AgentSocket {
        listener,
        losses,
        _pid: pid,
    })
}

/// Removes the socket of an earlier run, and nothing else.
fn bind(path: &Path) -> io::Result<UnixListener> {
    if fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_socket()) {
        fs::remove_file(path)?;
    }
    UnixListener::bind(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[tokio::test]
    async fn listening_replaces_a_leftover_socket_but_no_other_file() {
        let folder = tempfile::tempdir().unwrap();
        let socket = folder.path().join("events.sock");
        for _ in 0..2 {
            let ours = listen(&socket).unwrap();
            let pid = fs::read_to_string(folder.path().join("events.sock.pid")).unwrap();
            assert_eq!(pid, process::id().to_string());
            // A second program does not take its place.
            let refused = listen(&socket).err().map(|error| error.kind());
            assert_eq!(refused, Some(io::ErrorKind::AddrInUse));
            // The socket stays on the disk when nobody listens any more.
            drop(ours);
            // The number of a previous process may be longer.
            fs::write(sibling(&socket, ".pid"), "12345678901").unwrap();
            assert!(socket.exists());
        }
        // The application writes from another account, and cannot read.
        for name in ["events.sock", "events.sock.lost"] {
            let meta = fs::metadata(folder.path().join(name)).unwrap();
            assert_eq!(meta.permissions().mode() & 0o777, 0o622, "{name}");
        }
        // Whoever can open the lock can also hold it.
        let lock = fs::metadata(sibling(&socket, ".pid")).unwrap();
        assert_eq!(lock.permissions().mode() & 0o777, 0o600);
        fs::remove_file(&socket).unwrap();
        fs::write(&socket, "a file").unwrap();
        assert!(listen(&socket).is_err());
        assert_eq!(fs::read(&socket).unwrap(), b"a file");
    }

    #[test]
    fn agent_losses_are_taken_once() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("events.sock.lost");
        let ours = open_losses(&folder.path().join("events.sock")).unwrap();
        assert_eq!(take_losses(&ours).unwrap(), 0);
        // A write in progress only counts when it is complete.
        let bytes = [&3_u32.to_be_bytes()[..], &1001_u32.to_be_bytes(), &[0, 0]].concat();
        fs::write(&path, bytes).unwrap();
        assert_eq!(take_losses(&ours).unwrap(), 1004);
        // An agent that opened the file before writes after this round, then during its lock.
        let mut late = File::options().append(true).open(&path).unwrap();
        assert_eq!(take_losses(&ours).unwrap(), 0);
        late.lock_shared().unwrap();
        late.write_all(&5_u32.to_be_bytes()).unwrap();
        assert!(take_losses(&ours).is_err());
        late.unlock().unwrap();
        assert_eq!(take_losses(&ours).unwrap(), 5);
        // Behind a link, Veille would empty another file.
        fs::remove_file(&path).unwrap();
        symlink(folder.path().join("other"), &path).unwrap();
        assert!(open_losses(&folder.path().join("events.sock")).is_err());
    }
}
