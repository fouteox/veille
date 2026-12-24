//! Short files that only the account of Veille can read. Their names are relative to the data folder.
use anyhow::{Context, Result, anyhow, ensure};
use nix::{libc, unistd::geteuid};
use std::{
    fs::{self, OpenOptions, Permissions},
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, fchown},
    path::Path,
};
use tempfile::NamedTempFile;

const KEY_LENGTH: usize = 64;

/// A `chmod -R 775 storage`, common in a deployment, opens the file to other accounts: it is closed again.
pub fn read(path: &Path, max: u64) -> Result<Vec<u8>> {
    read_private(path, max).with_context(|| path.display().to_string())
}

fn read_private(path: &Path, max: u64) -> Result<Vec<u8>> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)?;
    let meta = file.metadata()?;
    ensure!(meta.is_file(), "expected a file");
    if meta.permissions().mode() & 0o077 != 0 {
        ensure!(
            meta.uid() == geteuid().as_raw(),
            "expected a file that only its owner can read"
        );
        file.set_permissions(Permissions::from_mode(0o600))?;
    }
    let mut bytes = Vec::new();
    file.take(max + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= max, "expected a short file");
    Ok(bytes)
}

/// Writes next to the file, then renames: an interruption leaves no partial file. Written by root, from a command, it
/// belongs to the account that runs Veille, as its folder.
pub fn write(path: &Path, text: &str) -> Result<()> {
    let folder = path.parent().filter(|parent| *parent != Path::new(""));
    let folder = folder.unwrap_or(Path::new("."));
    let mut draft = NamedTempFile::new_in(folder)?;
    if geteuid().is_root() {
        fchown(draft.as_file(), Some(fs::metadata(folder)?.uid()), None)?;
    }
    draft.write_all(text.as_bytes())?;
    draft.as_file().sync_all()?;
    draft.persist(path)?;
    Ok(())
}

pub fn read_text(path: &Path, max: u64) -> Result<String> {
    // The error of `from_utf8` owns the bytes, and could show them.
    String::from_utf8(read(path, max)?).map_err(|_| anyhow!("{}: expected text", path.display()))
}

pub fn read_key(path: &Path) -> Result<String> {
    // The key, and the line break that an editor adds.
    let text = read_text(path, KEY_LENGTH as u64 + 2)?;
    parse_key(&text).with_context(|| path.display().to_string())
}

pub fn parse_key(text: &str) -> Result<String> {
    let key = text.trim();
    ensure!(
        key.len() == KEY_LENGTH && key.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "invalid key"
    );
    Ok(key.to_owned())
}

pub fn random_key() -> Result<String> {
    let parts = (0..4).map(|_| Ok(format!("{:016x}", getrandom::u64()?)));
    parts.collect()
}

/// Random identity of a process, never zero.
pub fn random_id() -> Result<u64> {
    Ok(getrandom::u64()?.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nix::{sys::stat::Mode, unistd::mkfifo};
    use std::os::unix::fs::symlink;

    #[test]
    fn a_key_is_read_only_from_a_short_private_regular_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = |name: &str| folder.path().join(name);
        let create = |name: &str, content: &str, mode: u32| {
            fs::write(path(name), content).unwrap();
            fs::set_permissions(path(name), Permissions::from_mode(mode)).unwrap();
            path(name)
        };
        let key = "0123456789abcdef".repeat(2) + &"0123456789ABCDEF".repeat(2);
        assert_eq!(read_key(&create("key", &key, 0o600)).unwrap(), key);
        let line = create("line", &format!("{key}\n"), 0o400);
        assert_eq!(read_key(&line).unwrap(), key);
        for (name, content) in [
            ("empty", String::new()),
            ("short", key.replacen('0', "", 1)),
            ("long", format!("{key}00")),
            ("longer", format!("{key}\n\n\n")),
            ("letters", key.replace('0', "g")),
        ] {
            let error = read_key(&create(name, &content, 0o600)).expect_err(name);
            // Neither the key nor a part of it in a message.
            assert!(!format!("{error:?}").contains("23456789"), "{name}");
        }
        fs::write(path("binary"), [0xff; 64]).unwrap();
        assert!(read_key(&path("binary")).is_err());
        let opened = create("opened", &key, 0o775);
        assert_eq!(read_key(&opened).unwrap(), key);
        let mode = fs::metadata(&opened).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        symlink(path("key"), path("link")).unwrap();
        // Opened as a file, it would wait for a writer.
        mkfifo(&path("pipe"), Mode::S_IRUSR).unwrap();
        for name in ["link", "pipe", ".", "absent"] {
            assert!(read_key(&path(name)).is_err(), "{name}");
        }
        assert_eq!(read(&path("key"), 64).unwrap(), key.as_bytes());
        assert!(read(&path("key"), 63).is_err());
    }

    #[test]
    fn a_written_file_replaces_the_old_one_and_stays_private() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("password");
        for _ in 0..2 {
            let key = random_key().unwrap();
            write(&path, &key).unwrap();
            assert_eq!(read_key(&path).unwrap(), key);
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn processes_do_not_share_an_identity() {
        let ids = [(); 4].map(|()| random_id().unwrap());
        assert!(ids.iter().all(|id| *id > 1));
        assert_ne!(ids[0], ids[1]);
    }
}
