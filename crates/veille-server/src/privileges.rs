//! Where Veille keeps its files, and under which account it runs. Started as root, it prepares its folders,
//! then becomes an account without any right: a flaw opens neither the machine nor the application.
use crate::agent_socket::{self, AgentSocket};
use anyhow::{Context, Result};
use nix::{
    dir::Dir,
    errno::Errno,
    fcntl::{AtFlags, OFlag},
    libc,
    sys::stat::{Mode, umask},
    unistd::{Gid, Uid, fchdir, fchownat, geteuid, setgid, setuid},
};
use std::{
    env,
    ffi::{CString, OsStr},
    fs::{self, DirBuilder, File, Permissions},
    io, mem,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt, fchown},
    path::Path,
};

const SERVICE_ACCOUNT: u32 = 10001;
const STICKY: u32 = 0o1000;

/// The files of Veille are then named relative to this folder.
pub fn enter_data_folder(folder: &Path) -> Result<()> {
    env::set_current_dir(folder).with_context(|| format!("VEILLE_DATA: {}", folder.display()))
}

/// Only the last folder is private: the account of Veille has to go through the others.
fn create_private(folder: &Path) -> io::Result<()> {
    if let Some(parent) = folder.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut private = DirBuilder::new();
    private.recursive(true).mode(0o700).create(folder)
}

/// Enters it too. A new volume belongs to root, and a copied backup to anyone.
pub fn own_data_folder(path: &Path) -> Result<()> {
    let setting = || format!("VEILLE_DATA: {}", path.display());
    create_private(path).with_context(setting)?;
    enter_data_folder(path)?;
    // Never closed: the lock lasts as long as the process, even while a last write ends.
    mem::forget(claim_data().with_context(setting)?);
    let folder = open_folder(Path::new("."))?;
    if geteuid().is_root() {
        let mut content = Dir::open(".", OFlag::O_DIRECTORY, Mode::empty())?;
        own_content(&mut content)?;
        give(&folder, SERVICE_ACCOUNT, 0o700)?;
    } else if folder.metadata()?.uid() == geteuid().as_raw() {
        // A `chmod -R` on `storage` may have opened it to other accounts.
        folder.set_permissions(Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Before any change: the folder may belong to something else, or to another server. The lock is also the mark
/// of a start that stopped before the database, and the key alone that of someone who removed the events.
fn claim_data() -> io::Result<File> {
    let lock = Path::new("veille.lock");
    let marks = [lock, Path::new("veille.db"), Path::new("relay.key")];
    if !marks.iter().any(|mark| mark.exists()) {
        // A new disk has the first one, and a folder kept in Git or seen by macOS the others.
        let empty = ["lost+found", ".gitignore", ".gitkeep", ".DS_Store"];
        for entry in fs::read_dir(".")? {
            let name = entry?.file_name();
            if !empty.iter().any(|known| name == *known) {
                return Err(io::Error::other(
                    "this folder is not empty and has no veille.db: expected a folder of its own",
                ));
            }
        }
    }
    agent_socket::lock(lock)
}

/// From each open folder, without following a link: the account of Veille can write here, and must not
/// obtain a file of root that way.
fn own_content(folder: &mut Dir) -> nix::Result<()> {
    let names = folder
        .iter()
        .map(|entry| Ok(entry?.file_name().to_owned()))
        .collect::<nix::Result<Vec<CString>>>()?;
    let owner = Some(Uid::from_raw(SERVICE_ACCOUNT));
    let group = Some(Gid::from_raw(SERVICE_ACCOUNT));
    let own_names = |name: &&CString| !matches!(name.to_bytes(), b"." | b"..");
    for name in names.iter().filter(own_names) {
        let name = name.as_c_str();
        fchownat(&*folder, name, owner, group, AtFlags::AT_SYMLINK_NOFOLLOW)?;
        let flags = OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW;
        match Dir::openat(&*folder, name, flags, Mode::empty()) {
            Ok(mut inside) => own_content(&mut inside)?,
            Err(Errno::ENOTDIR | Errno::ELOOP) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Opens the socket of the applications, then gives up every right of root.
pub fn open_socket(path: &Path) -> Result<AgentSocket> {
    let socket = share(path).with_context(|| format!("VEILLE_SOCKET: {}", path.display()));
    if geteuid().is_root() {
        become_service_account()?;
    }
    socket
}

/// SQLite opens its files from the root of the disk: the present account has to go through each folder.
pub fn reach_data_folder() -> Result<()> {
    let data = env::current_dir()?;
    fs::metadata(&data).with_context(|| {
        let (account, data) = (geteuid(), data.display());
        format!("VEILLE_DATA: the account {account} must go through the folders of {data}")
    })?;
    Ok(())
}

/// Any account of the machine can write to the socket and to its loss file, as to `/dev/log`, and read
/// neither. None can write to their folder, nor slip a link to the data of Veille into it.
fn share(path: &Path) -> io::Result<AgentSocket> {
    let (Some(folder), Some(name), true) = (path.parent(), path.file_name(), path.is_absolute())
    else {
        return Err(io::ErrorKind::InvalidFilename.into());
    };
    // Before the mask: the accounts of the applications have to go through the folders created on the way.
    fs::create_dir_all(folder)?;
    umask(Mode::S_IRWXG | Mode::S_IRWXO);
    let (data, folder) = (open_folder(Path::new("."))?, open_folder(folder)?);
    // From the open folder: another account may have moved the one that has this name.
    fchdir(&folder)?;
    let socket = take(&folder, name).and_then(|()| agent_socket::listen(Path::new(name)));
    fchdir(&data)?;
    socket
}

/// The current folder, that of the socket, when nothing else uses it: any account can then go through it, and
/// only that of this program can write to it. Without the rights of root, the one that root opened for this program,
/// such as a volume of Kubernetes, stays as it is: whoever can write to it can also replace the socket. Another one,
/// such as `/run`, stays as it is too, and must already be closed.
fn take(folder: &File, socket: &OsStr) -> io::Result<()> {
    let meta = folder.metadata()?;
    let mut alone = meta.mode() & STICKY == 0;
    for entry in fs::read_dir(".")? {
        let name = entry?.file_name();
        alone &= is_beside(socket, &name);
    }
    let (account, owner) = (geteuid(), Uid::from_raw(meta.uid()));
    if alone && owner.is_root() && !account.is_root() {
        return Ok(());
    }
    if alone && (owner == account || account.is_root()) {
        return give(folder, account.as_raw(), 0o711);
    }
    if owner != account || meta.mode() & 0o022 != 0 {
        return Err(io::Error::other(
            "this folder has another use, and belongs to another account or can be written by one: expected a folder of \
             its own",
        ));
    }
    Ok(())
}

/// The socket and its two files, then what "php artisan veille" and macOS keep in the same folder.
fn is_beside(socket: &OsStr, name: &OsStr) -> bool {
    let known = [
        socket.as_encoded_bytes(),
        b"data",
        b".gitignore",
        b"veille-",
        b".DS_Store",
    ];
    let name = name.as_encoded_bytes();
    known.iter().any(|start| name.starts_with(start))
}

fn open_folder(path: &Path) -> io::Result<File> {
    File::options()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)
}

fn give(folder: &File, owner: u32, mode: u32) -> io::Result<()> {
    // Root first: `chmod` is refused on the folder of another account.
    fchown(folder, Some(geteuid().as_raw()), None)?;
    folder.set_permissions(Permissions::from_mode(mode))?;
    fchown(folder, Some(owner), None)
}

/// The user changes last: it takes the rights away.
fn become_service_account() -> nix::Result<()> {
    // macOS, where Veille has no reason to run as root, cannot empty this list.
    #[cfg(not(target_os = "macos"))]
    nix::unistd::setgroups(&[])?;
    // No program that it could start gives them back, as those of root with the setuid bit would.
    #[cfg(target_os = "linux")]
    nix::sys::prctl::set_no_new_privs()?;
    setgid(Gid::from_raw(SERVICE_ACCOUNT))?;
    setuid(Uid::from_raw(SERVICE_ACCOUNT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_package_only_puts_known_names_beside_the_socket() {
        let package = [
            include_str!("../../../src/Installation/Binary.php"),
            include_str!("../../../src/Installation/Installation.php"),
        ]
        .concat();
        let names = package.split("directory.'/").skip(1);
        let names = names.map(|name| name.split('\'').next().unwrap());
        let names = names.collect::<Vec<_>>();
        for expected in ["veille-", "data", "events.sock"] {
            assert!(names.contains(&expected), "{names:?}");
        }
        for name in names {
            assert!(is_beside("events.sock".as_ref(), name.as_ref()), "{name}");
        }
    }
}
