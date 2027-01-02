//! One file for each day of reception, and a durable file for what must outlive them.
//!
//! A write only touches the file of the day: a single transaction holds the events, their minutes and the
//! number of the batch. An interruption leaves everything or nothing.
use super::functions;
use crate::clock::DAY;
use anyhow::{Context, Result, bail, ensure};
use nix::sys::statvfs::statvfs;
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension};
use rusqlite_migration::{Error, M, MigrationDefinitionError, Migrations};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};
use tracing::error;

const EVENTS: M = M::up(include_str!("../../migrations/day/001_events.sql"));
const FAILED_COMMAND: M = M::up(include_str!("../../migrations/day/002_failed_command.sql"));
const LINES: M = M::up(include_str!("../../migrations/day/003_lines.sql"));
const ISSUES: M = M::up(include_str!("../../migrations/durable/001_issues.sql"));
const APPLICATION: M = M::up(include_str!("../../migrations/durable/002_application.sql"));
const DEPLOYMENTS: M = M::up(include_str!("../../migrations/durable/003_deployments.sql"));

static DAY_FILE: Migrations = Migrations::from_slice(const { &[EVENTS, FAILED_COMMAND, LINES] });
/// The durable file has the tables of a day too, so that one query reads them all.
static DURABLE_FILE: Migrations =
    Migrations::from_slice(const { &[EVENTS, ISSUES, APPLICATION, DEPLOYMENTS] });

const DAYS: &str = "days";
/// How long a file in use is waited for.
const PATIENCE: Duration = Duration::from_secs(5);

pub struct Files {
    pub folder: PathBuf,
    /// Room that the events leave to the rest of the machine. In bytes.
    pub kept_free: u128,
    /// The last time without this room. In seconds.
    full_at: AtomicU64,
    /// A read found the file of today at fault. Only the writer may set it aside.
    pub today_damaged: AtomicBool,
}

impl Files {
    pub fn open(folder: PathBuf) -> Result<Self> {
        fs::create_dir_all(folder.join(DAYS))?;
        let (size, _) = volume(&folder)?;
        let files = Self {
            folder,
            kept_free: reserve(size),
            full_at: AtomicU64::default(),
            today_damaged: AtomicBool::default(),
        };
        create(&files.durable(), &DURABLE_FILE)?;
        migrate(&files.durable(), &DURABLE_FILE, &mut files.write_durable()?)?;
        Ok(files)
    }

    /// The machine also hosts the application: an error once the volume is almost full.
    pub fn ensure_room(&self, now: u64) -> Result<()> {
        let (_, free) = volume(&self.folder)?;
        if free < self.kept_free {
            self.full_at.store(now, Ordering::Relaxed);
            bail!(
                "{} MiB left on the volume, and Veille always leaves {} free",
                free >> 20,
                self.kept_free >> 20
            );
        }
        Ok(())
    }

    /// The log stops first, a quarter before the end of a small volume: only the removal of a day gives room back, and
    /// until then, the errors need theirs. An unreadable volume is for the write to tell.
    pub fn has_room_for_lines(&self) -> bool {
        volume(&self.folder).map_or(true, |(_, free)| free / 5 >= self.kept_free)
    }

    /// Since when a missing entry says something about the application. Before its start, or on a full disk, Veille
    /// was the silent one. A date to come is that of a clock that was ahead.
    pub fn attentive_since(&self, now: u64, started: u64) -> u64 {
        let full_at = self.full_at.load(Ordering::Relaxed);
        if full_at <= now {
            started.max(full_at)
        } else {
            started
        }
    }

    /// The name of the application, once it has given one.
    pub fn name(&self) -> Result<Option<String>> {
        let db = self.read_durable()?;
        let name = db.query_row("SELECT name FROM application", [], |row| row.get(0));
        Ok(name.optional()?)
    }

    pub fn rename(&self, name: &str) -> Result<()> {
        let mut db = self.write_durable()?;
        let tx = db.transaction()?;
        tx.execute("DELETE FROM application", [])?;
        tx.execute("INSERT INTO application VALUES (?1)", [name])?;
        Ok(tx.commit()?)
    }

    /// Without anything left of what an application sent. Each batch leaves its number in the file of its day, even
    /// when it only holds a run of the scheduler.
    pub fn is_unused(&self) -> Result<bool> {
        let has_none = |db: Connection, table: &str| {
            let any = format!("SELECT NOT EXISTS (SELECT 1 FROM {table})");
            db.query_row(&any, [], |row| row.get::<_, bool>(0))
        };
        for table in ["hour", "issue"] {
            if !has_none(self.read_durable()?, table)? {
                return Ok(false);
            }
        }
        for day in self.days()? {
            if !has_none(self.read_day(day)?, "sender")? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn durable(&self) -> PathBuf {
        self.folder.join("veille.db")
    }

    fn day(&self, day: u64) -> PathBuf {
        self.folder.join(DAYS).join(format!("{day}.db"))
    }

    pub fn write_day(&self, day: u64) -> Result<Connection> {
        create(&self.day(day), &DAY_FILE)?;
        let mut db = write(&self.day(day))?;
        // Without its tables, a file is damaged. The migration would make an empty day of it.
        db.prepare("SELECT 1 FROM entry")?;
        // An older Veille may have begun this day. The other days stay as they are.
        migrate(&self.day(day), &DAY_FILE, &mut db)?;
        Ok(db)
    }

    pub fn write_durable(&self) -> Result<Connection> {
        let db = write(&self.durable())?;
        // Unlike that of a day, this file is never removed: what is deleted from it is overwritten.
        db.pragma_update(None, "secure_delete", true)?;
        Ok(db)
    }

    /// The file of an existing day, as the Veille that began it left it.
    pub fn change_day(&self, day: u64) -> Result<Connection> {
        write(&self.day(day))
    }

    /// Writes again, without what was erased from them, the files that wait for it. One that fails waits for the next
    /// call, and leaves the others their turn. Never twice at the same time: see `to_clean`.
    pub fn clean(&self) -> Result<()> {
        let days = self.days()?.into_iter().map(|day| self.day(day));
        let mut cleaned = Ok(());
        for path in days.chain([self.durable()]) {
            cleaned = cleaned.and(self.clean_file(&path));
        }
        cleaned
    }

    fn clean_file(&self, path: &Path) -> Result<()> {
        let waits = "SELECT application_id <> 0 FROM pragma_application_id";
        if !read_only(path)?.query_row(waits, [], |row| row.get(0))? {
            return Ok(());
        }
        // A temporary copy, then the journal. SQLite alone would take the room that the rest of the machine needs.
        let needed = self.kept_free + 2 * u128::from(fs::metadata(path)?.len());
        let (_, free) = volume(&self.folder)?;
        ensure!(
            free >= needed,
            "{}: what was erased leaves this file once the volume has {} MiB free",
            path.display(),
            needed.div_ceil(1 << 20)
        );
        let db = write(path)?;
        db.execute_batch("VACUUM")?;
        // The journal keeps what was written before, until something takes its place.
        let checkpoint = "PRAGMA wal_checkpoint(TRUNCATE)";
        let until = Instant::now() + PATIENCE;
        // SQLite waits for a read, but not for the checkpoint of a write.
        while db.query_row(checkpoint, [], |row| row.get(0))? {
            ensure!(
                Instant::now() < until,
                "{}: its journal is in use",
                path.display()
            );
            thread::sleep(Duration::from_millis(50));
        }
        Ok(db.pragma_update(None, "application_id", 0)?)
    }

    pub fn read_day(&self, day: u64) -> Result<Connection> {
        read_only(&self.day(day))
    }

    pub fn read_durable(&self) -> Result<Connection> {
        read_only(&self.durable())
    }

    /// The durable file and those of the requested days that exist, named `main` and `d<day>`.
    pub fn read(&self, days: &[u64]) -> Result<(Connection, Vec<String>)> {
        let db = self.read_durable()?;
        let mut names = vec!["main".to_owned()];
        for day in self.days()?.into_iter().filter(|day| days.contains(day)) {
            let name = format!("d{day}");
            self.attach(&db, day, &name)?;
            names.push(name);
        }
        Ok((db, names))
    }

    /// Adds the file of an existing day to an open connection.
    pub fn attach(&self, db: &Connection, day: u64, name: &str) -> Result<()> {
        attach(db, &self.day(day), name)
    }

    /// Adds the durable file to the open file of a day, as `durable`.
    pub fn attach_durable(&self, db: &Connection) -> Result<()> {
        attach(db, &self.durable(), "durable")
    }

    /// The existing days, oldest first.
    pub fn days(&self) -> Result<Vec<u64>> {
        let mut days = Vec::new();
        for file in fs::read_dir(self.folder.join(DAYS))? {
            let name = file?.file_name();
            let day = name.to_str().and_then(|name| name.strip_suffix(".db"));
            days.extend(day.and_then(|day| day.parse::<u64>().ok()));
        }
        days.sort_unstable();
        Ok(days)
    }

    pub fn has(&self, day: u64) -> bool {
        self.day(day).exists()
    }

    pub fn remove(&self, day: u64) -> Result<()> {
        self.each_file(day, |path| fs::remove_file(path))
    }

    /// Renames a day that SQLite can no longer read. Left in place, it would fail every read of a period that
    /// contains it.
    pub fn set_aside(&self, day: u64) -> Result<()> {
        self.each_file(day, |path| {
            fs::rename(path, path.with_added_extension("damaged"))
        })?;
        error!("damaged database file set aside: {DAYS}/{day}.db.damaged");
        Ok(())
    }

    /// Does this work again without the finished days that SQLite can no longer read. When the file of today is at
    /// fault, or the durable file, checking all the others would not help.
    pub fn without_damage<T>(&self, now: u64, work: impl Fn() -> Result<T>) -> Result<T> {
        let today = now / DAY;
        let done = work();
        if !done.as_ref().is_err_and(damaged) || is_damaged(self.read_durable()) {
            return done;
        }
        if is_damaged(self.read_day(today)) {
            self.today_damaged.store(true, Ordering::Relaxed);
            return done;
        }
        for day in self.days()?.into_iter().filter(|day| *day < today) {
            if is_damaged(self.read_day(day)) {
                self.set_aside(day)?;
            }
        }
        work()
    }

    /// For the writer alone: a file set aside during a write would take it away. Checked again, because two reads
    /// can report the same damage, one of them after the repair.
    pub fn repair_today(&self, today: u64) -> Result<()> {
        if self.today_damaged.swap(false, Ordering::Relaxed) && is_damaged(self.read_day(today)) {
            self.set_aside(today)?;
        }
        Ok(())
    }

    /// The journal first: it must never stay alone next to a new file of the same name.
    fn each_file(&self, day: u64, change: impl Fn(&Path) -> io::Result<()>) -> Result<()> {
        for suffix in ["-wal", "-shm", ""] {
            let mut path = self.day(day).into_os_string();
            path.push(suffix);
            match change(Path::new(&path)) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                changed => changed?,
            }
        }
        Ok(())
    }
}

/// Tells `Files::clean`, in the file itself, that something was erased from it. SQLite leaves pieces of a deleted text in
/// the free room of a file, and it makes other ones whenever it moves rows.
pub fn to_clean(db: &Connection) -> Result<()> {
    Ok(db.pragma_update(None, "application_id", 1)?)
}

/// Its size, and the room left to a program that is not root. In bytes.
pub fn volume(folder: &Path) -> Result<(u128, u128)> {
    let volume = statvfs(folder)?;
    // The type of these numbers depends on the system.
    let bytes = |blocks| u128::from(blocks) * u128::from(volume.fragment_size());
    Ok((bytes(volume.blocks()), bytes(volume.blocks_available())))
}

/// A twentieth of a small volume, which may be for Veille alone, and never more than 1 GiB.
pub fn reserve(size: u128) -> u128 {
    (size / 20).min(1 << 30)
}

/// Reads the whole file. An empty one passes the check of SQLite, but has no table.
fn is_damaged(file: Result<Connection>) -> bool {
    let sound = file.and_then(|db| {
        db.prepare("SELECT 1 FROM entry")?;
        let check = "PRAGMA quick_check(1)";
        Ok(db.query_row(check, [], |row| row.get::<_, String>(0))? == "ok")
    });
    sound.map_or_else(|error| damaged(&error), |sound| !sound)
}

/// The content of the file is at fault, not the disk nor a lock. A missing table is a case of it: an empty
/// file is a valid database.
pub fn damaged(error: &anyhow::Error) -> bool {
    let Some(error) = error.downcast_ref::<rusqlite::Error>() else {
        return false;
    };
    let code = error.sqlite_error_code();
    matches!(
        code,
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
    ) || error.to_string().starts_with("no such table")
}

/// A file only appears under its name once it is complete.
fn create(path: &Path, migrations: &Migrations) -> Result<()> {
    if path.exists() {
        return Ok(());
    }
    let draft = path.with_extension("tmp");
    let _ = fs::remove_file(&draft);
    let mut db = Connection::open(&draft)?;
    db.pragma_update(None, "journal_mode", "WAL")?;
    migrations.to_latest(&mut db)?;
    db.close().map_err(|(_, error)| error)?;
    fs::rename(draft, path)?;
    Ok(())
}

fn migrate(path: &Path, migrations: &Migrations, db: &mut Connection) -> Result<()> {
    match migrations.to_latest(db) {
        Err(Error::MigrationDefinition(MigrationDefinitionError::DatabaseTooFarAhead)) => bail!(
            "{}: a newer Veille wrote this file. Start that version again, or restore a backup",
            path.display()
        ),
        migrated => Ok(migrated?),
    }
}

/// The temporary files of SQLite stay in the current folder, that of the data, whose room is watched. For the whole
/// program, before its first thread.
pub fn keep_temporary_files_here() -> Result<()> {
    let db = Connection::open_in_memory()?;
    Ok(db.pragma_update(None, "temp_store_directory", ".")?)
}

fn write(path: &Path) -> Result<Connection> {
    let db = open(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    // A batch confirmed to a relay must survive a power cut.
    db.pragma_update(None, "synchronous", "FULL")
        .with_context(|| path.display().to_string())?;
    Ok(db)
}

fn attach(db: &Connection, path: &Path, name: &str) -> Result<()> {
    db.execute(&format!("ATTACH ?1 AS {name}"), [path.to_string_lossy()])?;
    Ok(())
}

fn read_only(path: &Path) -> Result<Connection> {
    open(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
}

fn open(path: &Path, flags: OpenFlags) -> Result<Connection> {
    let db =
        Connection::open_with_flags(path, flags).with_context(|| path.display().to_string())?;
    db.busy_timeout(PATIENCE)?;
    functions::register(&db)?;
    Ok(db)
}
