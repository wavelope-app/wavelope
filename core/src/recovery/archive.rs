//! The archive's files, in a folder beside the database (`Archive::of`). A generation is one
//! unbroken run of the database's log, in a folder named for when it started: a base (the whole
//! database as of a commit, the first as of the generation's start) and segments (each a run of
//! commits: for each, when it was made, how long it left the database, and the pages it wrote).
//! From a base and the segments after it, the database can be built again as of any commit
//! (`restore.rs`).
//!
//! Every file is gzipped, written beside its name first and renamed once it's on the disk, so a
//! file in the archive is always whole. A base and a segment start with a header in JSON: what
//! listing the archive needs, without reading the pages.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, ErrorKind, Read, Write};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use chrono::{DateTime, NaiveDateTime, Utc};
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use serde::{Deserialize, Serialize};

use super::wal::Position;

const BASE_MAGIC: &[u8; 8] = b"WWBASE01";
const SEGMENT_MAGIC: &[u8; 8] = b"WWSEGM01";

/// The folder beside a database that has what it was (`of`).
#[derive(Clone, Debug)]
pub struct Archive {
    pub dir: PathBuf,
}

impl Archive {
    /// `mail.sqlite`'s is `Recovery/`; another's is named for it, `copy.sqlite.Recovery/`, so
    /// two in one folder don't share one.
    pub fn of(database: &Path) -> Self {
        let mut folder = OsString::new();
        if let Some(name) = database.file_name().filter(|name| *name != "mail.sqlite") {
            folder.push(name);
            folder.push(".");
        }
        folder.push("Recovery");
        Self {
            dir: database.with_file_name(folder),
        }
    }

    /// Where a restore in place builds the database first.
    pub fn restoring(&self) -> PathBuf {
        self.dir.join("restoring.sqlite")
    }

    /// The lock a Wavelope holds while it archives the database, or a restore while it works:
    /// none if another has it.
    pub fn lock(&self) -> Result<Option<File>> {
        fs::create_dir_all(&self.dir)
            .with_context(|| format!("creating {}", self.dir.display()))?;
        let path = self.dir.join("lock");
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .with_context(|| format!("opening {}", path.display()))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(error)) => {
                Err(error).with_context(|| format!("locking {}", path.display()))
            }
        }
    }

    /// The lock, waited for as long as `quitting` while another has it.
    pub fn lock_within(&self, quitting: Duration) -> Result<Option<File>> {
        const AGAIN: Duration = Duration::from_millis(50);
        let mut waited = Duration::ZERO;
        loop {
            let lock = self.lock()?;
            if lock.is_some() || waited >= quitting {
                return Ok(lock);
            }
            std::thread::sleep(AGAIN);
            waited += AGAIN;
        }
    }

    /// Its generations, oldest first.
    pub fn generations(&self) -> Result<Vec<Generation>> {
        let mut generations = Vec::new();
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(generations),
            Err(error) => return Err(error).context(format!("reading {}", self.dir.display())),
        };
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.file_type()?.is_dir() && Generation::named(&name) {
                generations.push(Generation {
                    dir: entry.path(),
                    name,
                });
            }
        }
        generations.sort_by(|a, b| a.order().cmp(&b.order()));
        Ok(generations)
    }

    /// A new generation's folder, named for `at` (UTC, to the second; a second one in the same
    /// second has `-2`), or for when the newest there started, if the clock was set back since:
    /// by their names it's the newest.
    pub fn new_generation(&self, at: DateTime<Utc>) -> Result<Generation> {
        fs::create_dir_all(&self.dir)?;
        let mut stem = at.format("%Y-%m-%dT%H%M%S").to_string();
        let mut first = 1;
        if let Some(newest) = self.generations()?.last() {
            let (its, n) = newest.order();
            if its >= stem.as_str() {
                (stem, first) = (its.to_string(), n + 1);
            }
        }
        for n in first.. {
            let name = if n == 1 {
                format!("{stem}Z")
            } else {
                format!("{stem}Z-{n}")
            };
            let dir = self.dir.join(&name);
            match fs::create_dir(&dir) {
                Ok(()) => {
                    sync_dir(&self.dir)?;
                    return Ok(Generation { dir, name });
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error).context(format!("creating {}", dir.display())),
            }
        }
        unreachable!()
    }

    /// How many bytes its files take.
    pub fn size(&self) -> Result<u64> {
        fn walk(dir: &Path) -> std::io::Result<u64> {
            let mut size = 0;
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let meta = entry.metadata()?;
                size += if meta.is_dir() {
                    walk(&entry.path())?
                } else {
                    meta.len()
                };
            }
            Ok(size)
        }
        match walk(&self.dir) {
            Ok(size) => Ok(size),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(0),
            Err(error) => Err(error.into()),
        }
    }
}

/// One unbroken run of the database's log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Generation {
    pub dir: PathBuf,
    pub name: String,
}

/// A base: the whole database as of a commit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaseHeader {
    /// The commit it's as of (0: the generation's start).
    pub commit: u64,
    /// When that commit was made, in milliseconds since 1970 (UTC).
    pub time: i64,
    pub page_size: u32,
    pub pages: u32,
    /// Where in the log the generation was when it was taken (its first base only: a base
    /// rolled forward has the place of no log).
    pub position: Option<Position>,
}

/// A segment: a run of commits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentHeader {
    pub first: u64,
    pub last: u64,
    /// When its first and last commits were made (ms since 1970, UTC).
    pub first_time: i64,
    pub last_time: i64,
    pub page_size: u32,
    /// Where in the log its last commit ends: the archive goes on from there.
    pub position: Position,
}

/// A commit in a segment, before its pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommitHeader {
    pub number: u64,
    pub time: i64,
    /// How long it left the database, in pages.
    pub size: u32,
    /// How many pages it wrote.
    pub count: u32,
}

/// The last full checkpoint the archive made of the database: the log was all in the database
/// file then, and the file was as `file` says. While the file stays so and nothing has been
/// archived since, a log that started over holds only what was written after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub position: Position,
    pub commit: u64,
    pub file: FileId,
}

/// Which file a database is, and as of which change: its inode, size and time modified. A
/// checkpoint by anyone, or a file put in its place, changes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileId {
    pub inode: u64,
    pub size: u64,
    pub modified_ns: i128,
}

impl FileId {
    pub fn of(path: &Path) -> Result<Self> {
        let meta = fs::metadata(path).with_context(|| format!("reading {}", path.display()))?;
        Ok(Self {
            inode: meta.ino(),
            size: meta.size(),
            modified_ns: i128::from(meta.mtime()) * 1_000_000_000 + i128::from(meta.mtime_nsec()),
        })
    }
}

/// A file of the generation: a base or a segment, by what its name says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub path: PathBuf,
    /// A base's commit, or a segment's first.
    pub first: u64,
    /// A segment's last commit (a base's own).
    pub last: u64,
}

impl Generation {
    /// Whether `name` is a generation's: `2026-12-18T091203Z`, or `…Z-2`.
    fn named(name: &str) -> bool {
        let stem = name.split('-').take(3).collect::<Vec<_>>().join("-");
        name.len() >= 18 && stem.ends_with('Z') && name.as_bytes()[10] == b'T'
    }

    /// What its name says of its place among the others: when it started, then which of those
    /// that did in the same second.
    pub fn order(&self) -> (&str, u32) {
        let (stem, n) = self.name.split_once('Z').unwrap_or((&self.name, ""));
        (stem, n.trim_start_matches('-').parse().unwrap_or(1))
    }

    /// When its name says it started, to the second, in ms since 1970.
    pub fn started(&self) -> Option<i64> {
        let at = NaiveDateTime::parse_from_str(self.order().0, "%Y-%m-%dT%H%M%S").ok()?;
        Some(at.and_utc().timestamp_millis())
    }

    /// Whether its start was cut short, before it had a base: nothing can be restored from it.
    pub fn unstarted(&self) -> bool {
        self.bases().is_ok_and(|bases| bases.is_empty())
    }

    /// Its bases, by commit.
    pub fn bases(&self) -> Result<Vec<Named>> {
        let mut bases = self.files(|name| {
            let commit = name
                .strip_prefix("base-")?
                .strip_suffix(".db.gz")?
                .parse()
                .ok()?;
            Some((commit, commit))
        })?;
        bases.sort_by_key(|base| base.first);
        Ok(bases)
    }

    /// Its segments in order, each commit in one of them: where a merged one and those it was
    /// made from are both there (a merge cut short), the merged one.
    pub fn segments(&self) -> Result<Vec<Named>> {
        Ok(self.all_segments()?.0)
    }

    /// The segments whose every commit is in a merged one too: left by a merge cut short.
    pub fn superseded(&self) -> Result<Vec<Named>> {
        Ok(self.all_segments()?.1)
    }

    /// `segments`, and `superseded`.
    fn all_segments(&self) -> Result<(Vec<Named>, Vec<Named>)> {
        let mut all = self.files(|name| {
            let (first, last) = name.strip_suffix(".wal.gz")?.split_once('-')?;
            Some((first.parse().ok()?, last.parse().ok()?))
        })?;
        all.sort_by(|a, b| a.first.cmp(&b.first).then(b.last.cmp(&a.last)));
        let mut segments: Vec<Named> = Vec::new();
        let mut superseded = Vec::new();
        for segment in all {
            match segments.last() {
                Some(before) if segment.last <= before.last => superseded.push(segment),
                Some(before) if segment.first <= before.last => {}
                _ => segments.push(segment),
            }
        }
        Ok((segments, superseded))
    }

    fn files(&self, parse: impl Fn(&str) -> Option<(u64, u64)>) -> Result<Vec<Named>> {
        let mut files = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some((first, last)) = parse(&name) {
                files.push(Named {
                    path: entry.path(),
                    first,
                    last,
                });
            }
        }
        Ok(files)
    }

    pub fn base_path(&self, commit: u64) -> PathBuf {
        self.dir.join(format!("base-{commit:012}.db.gz"))
    }

    pub fn segment_path(&self, first: u64, last: u64) -> PathBuf {
        self.dir.join(format!("{first:012}-{last:012}.wal.gz"))
    }

    pub fn checkpoint(&self) -> Result<Option<Checkpoint>> {
        match fs::read(self.dir.join("checkpoint")) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub fn write_checkpoint(&self, checkpoint: &Checkpoint) -> Result<()> {
        let path = self.dir.join("checkpoint");
        let tmp = tmp_of(&path);
        let mut file = File::create(&tmp)?;
        file.write_all(&serde_json::to_vec(checkpoint)?)?;
        file.sync_all()?;
        fs::rename(&tmp, &path)?;
        sync_dir(&self.dir)
    }

    /// Where its archive ends: its last commit, when that was, and the place in the log after
    /// it (none: a generation whose start was cut short, or whose base was rolled forward with
    /// no segment after it).
    pub fn end(&self) -> Result<Option<End>> {
        if let Some(segment) = self.segments()?.last() {
            let header = read_segment_header(&segment.path)?;
            return Ok(Some(End {
                commit: header.last,
                time: header.last_time,
                position: Some(header.position),
            }));
        }
        let Some(base) = self.bases()?.pop() else {
            return Ok(None);
        };
        let header = read_base_header(&base.path)?;
        Ok(Some(End {
            commit: header.commit,
            time: header.time,
            position: header.position,
        }))
    }
}

/// Where a generation's archive ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct End {
    pub commit: u64,
    pub time: i64,
    pub position: Option<Position>,
}

// MARK: Writing

/// A file being written: gzipped, beside its name until `finish` renames it once it's on disk.
pub struct Writer {
    path: PathBuf,
    tmp: PathBuf,
    gz: GzEncoder<BufWriter<File>>,
}

impl Writer {
    fn create(path: PathBuf, magic: &[u8; 8], header: &impl Serialize) -> Result<Self> {
        let tmp = tmp_of(&path);
        let file = File::create(&tmp).with_context(|| format!("creating {}", tmp.display()))?;
        let mut gz = GzEncoder::new(BufWriter::new(file), Compression::fast());
        let json = serde_json::to_vec(header)?;
        gz.write_all(magic)?;
        gz.write_all(&u32::try_from(json.len())?.to_be_bytes())?;
        gz.write_all(&json)?;
        Ok(Self { path, tmp, gz })
    }

    pub fn base(path: PathBuf, header: &BaseHeader) -> Result<Self> {
        Self::create(path, BASE_MAGIC, header)
    }

    pub fn segment(path: PathBuf, header: &SegmentHeader) -> Result<Self> {
        Self::create(path, SEGMENT_MAGIC, header)
    }

    pub fn write(&mut self, bytes: &[u8]) -> Result<()> {
        Ok(self.gz.write_all(bytes)?)
    }

    pub fn commit(&mut self, commit: &CommitHeader) -> Result<()> {
        self.write(&commit.number.to_be_bytes())?;
        self.write(&commit.time.to_be_bytes())?;
        self.write(&commit.size.to_be_bytes())?;
        self.write(&commit.count.to_be_bytes())
    }

    pub fn page(&mut self, number: u32, page: &[u8]) -> Result<()> {
        self.write(&number.to_be_bytes())?;
        self.write(page)
    }

    /// On disk, under its name.
    pub fn finish(self) -> Result<PathBuf> {
        let file = self
            .gz
            .finish()?
            .into_inner()
            .map_err(|error| error.into_error())?;
        file.sync_all()?;
        fs::rename(&self.tmp, &self.path)?;
        if let Some(dir) = self.path.parent() {
            sync_dir(dir)?;
        }
        Ok(self.path)
    }
}

/// `name.tmp`, beside `path`.
pub fn tmp_of(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".tmp");
    PathBuf::from(name)
}

pub fn sync_dir(dir: &Path) -> Result<()> {
    File::open(dir)?.sync_all()?;
    Ok(())
}

// MARK: Reading

/// A file of the archive being read: its header read, then what follows.
pub struct Reader {
    gz: GzDecoder<BufReader<File>>,
}

impl Reader {
    fn open<T: for<'de> Deserialize<'de>>(path: &Path, magic: &[u8; 8]) -> Result<(Self, T)> {
        let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
        let mut gz = GzDecoder::new(BufReader::new(file));
        let mut start = [0; 12];
        gz.read_exact(&mut start)
            .with_context(|| format!("reading {}", path.display()))?;
        if &start[..8] != magic {
            bail!("{} isn't one of the archive's files", path.display());
        }
        let len = u32::from_be_bytes(start[8..].try_into()?) as usize;
        let mut json = vec![0; len];
        gz.read_exact(&mut json)?;
        let header = serde_json::from_slice(&json)
            .with_context(|| format!("reading {}'s header", path.display()))?;
        Ok((Self { gz }, header))
    }

    pub fn base(path: &Path) -> Result<(Self, BaseHeader)> {
        Self::open(path, BASE_MAGIC)
    }

    pub fn segment(path: &Path) -> Result<(Self, SegmentHeader)> {
        Self::open(path, SEGMENT_MAGIC)
    }

    pub fn read(&mut self, bytes: &mut [u8]) -> Result<()> {
        Ok(self.gz.read_exact(bytes)?)
    }

    /// A segment's next commit, or none at its end.
    pub fn commit(&mut self) -> Result<Option<CommitHeader>> {
        let mut bytes = [0; 24];
        match self.gz.read_exact(&mut bytes) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::UnexpectedEof => return Ok(None),
            Err(error) => return Err(error.into()),
        }
        Ok(Some(CommitHeader {
            number: u64::from_be_bytes(bytes[..8].try_into()?),
            time: i64::from_be_bytes(bytes[8..16].try_into()?),
            size: u32::from_be_bytes(bytes[16..20].try_into()?),
            count: u32::from_be_bytes(bytes[20..24].try_into()?),
        }))
    }

    /// The commit's next page: its number, its bytes into `page`.
    pub fn page(&mut self, page: &mut [u8]) -> Result<u32> {
        let mut number = [0; 4];
        self.read(&mut number)?;
        self.read(page)?;
        Ok(u32::from_be_bytes(number))
    }

    /// The rest of the file, read through: its gzip checksum checked.
    pub fn finish(mut self) -> Result<()> {
        std::io::copy(&mut self.gz, &mut std::io::sink())?;
        Ok(())
    }
}

pub fn read_base_header(path: &Path) -> Result<BaseHeader> {
    Ok(Reader::base(path)?.1)
}

pub fn read_segment_header(path: &Path) -> Result<SegmentHeader> {
    Ok(Reader::segment(path)?.1)
}
