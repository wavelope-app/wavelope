//! The archiver: what the database's log gets, copied into the archive (`archive.rs`) as it's
//! committed, each commit with when it was seen, and the log checkpointed into the database once
//! it's safe there. Nothing else checkpoints a database Waterway archives (`Store::open`), and
//! between passes it holds a read transaction, which keeps anyone else's checkpoint from emptying
//! the log before it's been read (a checkpoint needs `READ_LOCK(0)` to itself to write anything,
//! and goes no further than the oldest reader).
//!
//! A generation goes on only while the archive can tell that the log is the one it was reading
//! (`continues`); in doubt, a new one starts, with a base of its own: never a gap that a restore
//! would cross.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::os::unix::fs::FileExt as _;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use rusqlite::{Connection, OpenFlags};

use super::archive::{
    Archive, BaseHeader, Checkpoint, CommitHeader, FileId, Generation, SegmentHeader, Writer,
};
use super::wal::{Position, Wal};
use super::{Clock, Thresholds};

/// The log as it was when the app started, before it wrote anything: what's in it was committed
/// before, and is timed by when the file was last written.
#[derive(Clone, Copy, Debug)]
pub struct LeftOver {
    pub salts: (u32, u32),
    pub frames: u32,
    pub time: i64,
}

/// The generation being archived, and where in it.
struct Current {
    generation: Generation,
    page_size: u32,
    /// The next commit's number.
    next: u64,
    /// Where in the log the last commit archived ends.
    position: Position,
    /// When the last commit archived was made.
    time: i64,
    /// The last full checkpoint (`Checkpoint`).
    checkpoint: Option<Checkpoint>,
}

/// A commit read from the log, not yet in the archive: its pages are in the log still.
#[derive(Clone, Copy, Debug)]
struct Seen {
    /// Its first frame and the place after its last.
    first: u32,
    end: Position,
    pages: u32,
    time: i64,
}

pub struct Archiver {
    database: PathBuf,
    archive: Archive,
    _lock: File,
    /// Holds a read transaction between passes, and the write lock while the log is checkpointed.
    reader: Connection,
    checkpointer: Connection,
    clock: Clock,
    thresholds: Thresholds,
    current: Option<Current>,
    pending: Vec<Seen>,
    /// When the last segment was written.
    written_at: i64,
    left_over: Option<LeftOver>,
    /// The reader holds the write lock.
    locked: bool,
    /// Where the log was last checkpointed from, and when.
    tried: Option<(Position, i64)>,
}

impl Archiver {
    /// The archiver of `database`, which holds the archive's `lock`, going on from where its
    /// archive ends (or starting a generation at its first pass).
    pub fn open(
        database: &Path,
        lock: File,
        clock: Clock,
        thresholds: Thresholds,
        left_over: Option<LeftOver>,
    ) -> Result<Self> {
        let archive = Archive::of(database);
        let mut archiver = Self {
            database: database.to_path_buf(),
            reader: connect(database)?,
            checkpointer: connect(database)?,
            archive,
            _lock: lock,
            clock,
            thresholds,
            current: None,
            pending: Vec::new(),
            written_at: 0,
            left_over,
            locked: false,
            tried: None,
        };
        archiver.resume()?;
        archiver.begin_read()?;
        Ok(archiver)
    }

    fn now(&self) -> i64 {
        (self.clock)().timestamp_millis()
    }

    /// The newest generation, as its files leave it.
    fn resume(&mut self) -> Result<()> {
        let Some(generation) = self.archive.generations()?.pop() else {
            return Ok(());
        };
        let Some(end) = generation.end()? else {
            return Ok(());
        };
        let Some(position) = end.position else {
            return Ok(());
        };
        let page_size = match generation.segments()?.last() {
            Some(segment) => super::archive::read_segment_header(&segment.path)?.page_size,
            None => match generation.bases()?.last() {
                Some(base) => super::archive::read_base_header(&base.path)?.page_size,
                None => return Ok(()),
            },
        };
        let checkpoint = generation.checkpoint()?;
        self.current = Some(Current {
            generation,
            page_size,
            next: end.commit + 1,
            position,
            time: end.time,
            checkpoint,
        });
        Ok(())
    }

    /// The generation archived into, and its last commit's number and time.
    pub fn last(&self) -> Option<(&Generation, u64, i64)> {
        self.current
            .as_ref()
            .map(|current| (&current.generation, current.next - 1, current.time))
    }

    /// What's new in the log read, a segment written if it's time (or `now`), and the log
    /// checkpointed once it's long.
    pub fn pass(&mut self, now: bool) -> Result<()> {
        self.read_new()?;
        let due = self.now() - self.written_at >= self.thresholds.segment_ms;
        if !self.pending.is_empty() && (now || due) {
            self.write_segment()?;
        }
        let now = self.now();
        let Some(current) = &self.current else {
            return Ok(());
        };
        let position = current.position;
        // Long, not checkpointed since, and not tried at this place in the last 5 seconds (a
        // reader of the app's held it back).
        let due = position.frame >= self.thresholds.checkpoint_frames
            && current
                .checkpoint
                .is_none_or(|done| done.position != position)
            && self
                .tried
                .is_none_or(|(at, when)| at != position || now - when >= 5000);
        if due {
            self.tried = Some((position, now));
            self.checkpoint()?;
        }
        Ok(())
    }

    /// Everything in the log archived, and the log checkpointed: what a restore, a vacuum and
    /// quitting wait for.
    pub fn flush(&mut self) -> Result<()> {
        self.read_new()?;
        if !self.pending.is_empty() {
            self.write_segment()?;
        }
        self.checkpoint()
    }

    /// The commits after where the archive is, read from the log and timed. A log that isn't
    /// the one being archived starts a new generation.
    fn read_new(&mut self) -> Result<()> {
        let wal = Wal::open(&self.database)?;
        let Some(current) = &self.current else {
            return self.start_generation();
        };
        let Some(wal) = wal else {
            return Ok(());
        };
        let from = self
            .pending
            .last()
            .map_or(current.position, |seen| seen.end);
        let start = if wal.header.page_size != current.page_size {
            None
        } else if wal.has(&from)? {
            Some(from)
        } else if self.pending.is_empty() && self.restarted_after_checkpoint()? {
            Some(wal.header.start())
        } else {
            None
        };
        let Some(start) = start else {
            log::warn!(
                "recovery: the log of {} isn't the one archived: starting a new generation",
                self.database.display()
            );
            return self.start_generation();
        };
        let now = self.now();
        let mut first = start.frame + 1;
        let mut time = self.pending.last().map_or(current.time, |seen| seen.time);
        for commit in wal.commits_after(&start)? {
            let left = self
                .left_over
                .filter(|left| left.salts == commit.end.salts && commit.end.frame <= left.frames);
            time = time.max(left.map_or(now, |left| left.time));
            self.pending.push(Seen {
                first,
                end: commit.end,
                pages: commit.pages,
                time,
            });
            first = commit.end.frame + 1;
        }
        self.left_over = None;
        Ok(())
    }

    /// Whether the log started over after the archive's last full checkpoint, with nothing
    /// archived since and the database's file as the checkpoint left it: then the new log holds
    /// only what was written after.
    fn restarted_after_checkpoint(&self) -> Result<bool> {
        let Some(current) = &self.current else {
            return Ok(false);
        };
        let Some(checkpoint) = &current.checkpoint else {
            return Ok(false);
        };
        Ok(checkpoint.position == current.position
            && checkpoint.commit == current.next - 1
            && checkpoint.file == FileId::of(&self.database)?)
    }

    /// The commits read, into a segment of their own.
    fn write_segment(&mut self) -> Result<()> {
        let Some(current) = &mut self.current else {
            return Ok(());
        };
        let (Some(first_seen), Some(last_seen)) = (self.pending.first(), self.pending.last())
        else {
            return Ok(());
        };
        let wal = Wal::open(&self.database)?.context("the log went away")?;
        if !wal.has(&last_seen.end)? {
            bail!("the log changed before it was archived");
        }
        let first = current.next;
        let last = first + self.pending.len() as u64 - 1;
        let header = SegmentHeader {
            first,
            last,
            first_time: first_seen.time,
            last_time: last_seen.time,
            page_size: current.page_size,
            position: last_seen.end,
        };
        let mut writer = Writer::segment(current.generation.segment_path(first, last), &header)?;
        let mut page = vec![0; current.page_size as usize];
        for (number, seen) in (first..).zip(&self.pending) {
            // A page written twice in a transaction: its last frame.
            let mut latest = BTreeMap::new();
            for frame in seen.first..=seen.end.frame {
                latest.insert(wal.page_number(frame)?, frame);
            }
            writer.commit(&CommitHeader {
                number,
                time: seen.time,
                size: seen.pages,
                count: u32::try_from(latest.len())?,
            })?;
            for (number, frame) in latest {
                wal.page(frame, &mut page)?;
                writer.page(number, &page)?;
            }
        }
        writer.finish()?;
        log::debug!(
            "recovery: archived commits {first} to {last} in {}",
            current.generation.name
        );
        current.next = last + 1;
        current.position = last_seen.end;
        current.time = last_seen.time;
        self.pending.clear();
        self.written_at = self.now();
        Ok(())
    }

    /// The log checkpointed into the database, with writers held back for the last of it to be
    /// archived first. A full checkpoint is noted (`Checkpoint`): the log may start over after it.
    fn checkpoint(&mut self) -> Result<()> {
        if !self.pending.is_empty() {
            // The bulk of it (a vacuum's whole database) outside the lock.
            self.write_segment()?;
        }
        let checkpointed = self.with_write_lock(|archiver| {
            archiver.read_new()?;
            if !archiver.pending.is_empty() {
                archiver.write_segment()?;
            }
            let (busy, log, done): (i64, i64, i64) =
                archiver
                    .checkpointer
                    .query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |row| {
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                    })?;
            let Some(current) = &mut archiver.current else {
                return Ok(None);
            };
            if busy != 0 || log < 0 || log != done {
                return Ok(None);
            }
            let checkpoint = Checkpoint {
                position: current.position,
                commit: current.next - 1,
                file: FileId::of(&archiver.database)?,
            };
            current.generation.write_checkpoint(&checkpoint)?;
            current.checkpoint = Some(checkpoint);
            Ok(Some(log))
        })?;
        if let Some(frames) = checkpointed {
            log::debug!("recovery: checkpointed {frames} frames");
        }
        Ok(())
    }

    /// A new generation: its base, the database as the log has it now, taken with writers held
    /// back (the file cloned, the log's frames laid over it), then compressed.
    fn start_generation(&mut self) -> Result<()> {
        self.pending.clear();
        let now = self.now();
        let generation = self.archive.new_generation((self.clock)())?;
        let raw = super::archive::tmp_of(&generation.dir.join("base.raw"));
        let taken = self.with_write_lock(|archiver| archiver.take_base(&raw));
        let taken = match taken {
            Ok(taken) => taken,
            Err(error) => {
                fs::remove_dir_all(&generation.dir).ok();
                return Err(error);
            }
        };
        let header = BaseHeader {
            commit: 0,
            time: now,
            page_size: taken.page_size,
            pages: taken.pages,
            position: Some(taken.position),
        };
        let written = write_base(&raw, generation.base_path(0), &header);
        fs::remove_file(&raw).ok();
        if let Err(error) = written {
            fs::remove_dir_all(&generation.dir).ok();
            return Err(error);
        }
        if let Some(checkpoint) = taken.checkpoint {
            generation.write_checkpoint(&checkpoint)?;
        }
        log::info!(
            "recovery: started generation {} ({} pages)",
            generation.name,
            taken.pages
        );
        self.current = Some(Current {
            generation,
            page_size: taken.page_size,
            next: 1,
            position: taken.position,
            time: now,
            checkpoint: taken.checkpoint,
        });
        self.left_over = None;
        self.written_at = now;
        Ok(())
    }

    /// The database's file cloned to `raw` and the log's committed frames laid over it, with
    /// the write lock held; then the log checkpointed, noted if it was in full.
    fn take_base(&mut self, raw: &Path) -> Result<Taken> {
        let wal = Wal::open(&self.database)?;
        let (page_size, position, pages, frames) = match &wal {
            Some(wal) => {
                let start = wal.header.start();
                let commits = wal.commits_after(&start)?;
                let mut latest = BTreeMap::new();
                for frame in 1..=commits.last().map_or(0, |commit| commit.end.frame) {
                    latest.insert(wal.page_number(frame)?, frame);
                }
                let pages = match commits.last() {
                    Some(commit) => commit.pages,
                    None => file_pages(&self.database, wal.header.page_size)?,
                };
                let end = commits.last().map_or(start, |commit| commit.end);
                (wal.header.page_size, end, pages, latest)
            }
            None => {
                let page_size = page_size_of(&self.database)?;
                let pages = file_pages(&self.database, page_size)?;
                let position = Position {
                    salts: (0, 0),
                    frame: 0,
                    checksum: (0, 0),
                };
                (page_size, position, pages, BTreeMap::new())
            }
        };
        fs::remove_file(raw).ok();
        // A clone on APFS: at once, and nothing written until it's changed.
        fs::copy(&self.database, raw)
            .with_context(|| format!("copying {}", self.database.display()))?;
        let file = File::options().write(true).open(raw)?;
        if let Some(wal) = &wal {
            let mut page = vec![0; page_size as usize];
            for (number, frame) in frames {
                wal.page(frame, &mut page)?;
                file.write_all_at(&page, u64::from(number - 1) * u64::from(page_size))?;
            }
        }
        file.set_len(u64::from(pages) * u64::from(page_size))?;
        file.sync_all()?;
        let (busy, log, done): (i64, i64, i64) =
            self.checkpointer
                .query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                })?;
        let full = busy == 0 && log >= 0 && log == done;
        let checkpoint = match full {
            true => Some(Checkpoint {
                position,
                commit: 0,
                file: FileId::of(&self.database)?,
            }),
            false => None,
        };
        Ok(Taken {
            page_size,
            pages,
            position,
            checkpoint,
        })
    }

    /// `f` with the write lock held: no commit comes in meanwhile.
    fn with_write_lock<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.locked {
            return f(self);
        }
        self.end_read()?;
        if let Err(error) = self.reader.execute_batch("BEGIN IMMEDIATE") {
            self.begin_read()?;
            return Err(error.into());
        }
        self.locked = true;
        let result = f(self);
        self.locked = false;
        let ended = self.reader.execute_batch("ROLLBACK");
        self.begin_read()?;
        ended?;
        result
    }

    /// A read transaction, held till the next pass needs the lock.
    fn begin_read(&mut self) -> Result<()> {
        self.reader.execute_batch("BEGIN DEFERRED")?;
        self.reader
            .query_row("SELECT count(*) FROM sqlite_schema", [], |_| Ok(()))?;
        Ok(())
    }

    fn end_read(&mut self) -> Result<()> {
        if !self.reader.is_autocommit() {
            self.reader.execute_batch("ROLLBACK")?;
        }
        Ok(())
    }
}

/// A base taken.
struct Taken {
    page_size: u32,
    pages: u32,
    position: Position,
    checkpoint: Option<Checkpoint>,
}

/// The raw database at `raw`, compressed into a base at `path`.
pub fn write_base(raw: &Path, path: PathBuf, header: &BaseHeader) -> Result<()> {
    let mut writer = Writer::base(path, header)?;
    let mut file = File::open(raw)?;
    let mut buffer = vec![0; 1 << 20];
    let mut left = u64::from(header.pages) * u64::from(header.page_size);
    while left > 0 {
        let n = buffer.len().min(usize::try_from(left)?);
        std::io::Read::read_exact(&mut file, &mut buffer[..n])?;
        writer.write(&buffer[..n])?;
        left -= n as u64;
    }
    writer.finish()?;
    Ok(())
}

/// A connection of the archiver's: never one that creates the database, checkpoints on its own,
/// or checkpoints as it closes.
fn connect(database: &Path) -> Result<Connection> {
    let connection = Connection::open_with_flags(
        database,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("opening {}", database.display()))?;
    connection.pragma_update(None, "wal_autocheckpoint", 0)?;
    connection.set_db_config(
        rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE,
        true,
    )?;
    Ok(connection)
}

/// The page size the database's header says (bytes 16–17; 1 for 65536).
pub fn page_size_of(database: &Path) -> Result<u32> {
    let file = File::open(database)?;
    let mut bytes = [0; 2];
    file.read_exact_at(&mut bytes, 16)?;
    Ok(match u16::from_be_bytes(bytes) {
        1 => 65536,
        size => u32::from(size),
    })
}

/// How many pages the database's file holds.
fn file_pages(database: &Path, page_size: u32) -> Result<u32> {
    let len = fs::metadata(database)?.len();
    Ok(u32::try_from(len / u64::from(page_size))?)
}
