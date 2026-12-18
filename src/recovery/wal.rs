//! A database's write-ahead log as SQLite writes it (<https://sqlite.org/fileformat2.html#walformat>),
//! read from its file with no SQLite: the header, each frame's page, and which frames end a
//! transaction. A frame counts only if it carries the header's salts and its checksum follows on
//! from the one before; the log ends at the first that doesn't (torn, or left from before the log
//! restarted), and what counts of it ends at the last frame that commits.

use std::fs::File;
use std::io::{ErrorKind, Read as _};
use std::os::unix::fs::FileExt as _;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};

/// The log's header, its first 32 bytes.
pub const HEADER: u64 = 32;
/// A frame's header, before its page.
pub const FRAME_HEADER: u64 = 24;

/// The log beside `database`: `mail.sqlite-wal`.
pub fn path_of(database: &Path) -> PathBuf {
    let mut name = database.as_os_str().to_owned();
    name.push("-wal");
    PathBuf::from(name)
}

/// What the header says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// The checksums' words are big-endian (the magic number's low bit).
    pub big_endian: bool,
    pub page_size: u32,
    /// Changed each time the log starts over: frames that don't carry them aren't this log's.
    pub salts: (u32, u32),
    /// The header's own checksum, which the first frame's follows on from.
    pub checksum: (u32, u32),
}

/// A place in a log: after frame `frame` (0, the header) of the log with `salts`, the running
/// checksum there. The archive keeps where it has read to, to go on from there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub salts: (u32, u32),
    pub frame: u32,
    pub checksum: (u32, u32),
}

impl Header {
    /// The place before the log's first frame.
    pub fn start(&self) -> Position {
        Position {
            salts: self.salts,
            frame: 0,
            checksum: self.checksum,
        }
    }

    /// Where frame `frame` (from 1) starts in the file.
    pub fn offset(&self, frame: u32) -> u64 {
        HEADER + u64::from(frame - 1) * (FRAME_HEADER + u64::from(self.page_size))
    }

    /// How many frames a file of `len` bytes has room for, whole or not.
    pub fn frames_in(&self, len: u64) -> u32 {
        let frame = FRAME_HEADER + u64::from(self.page_size);
        u32::try_from(len.saturating_sub(HEADER) / frame).unwrap_or(u32::MAX)
    }
}

/// A transaction the log has whole: it ends at frame `end.frame`, and leaves the database
/// `pages` long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Commit {
    pub end: Position,
    pub pages: u32,
}

/// The log's file, open for reading.
pub struct Wal {
    file: File,
    pub header: Header,
}

impl Wal {
    /// The log beside `database`, if it has a header (none: no log, or an empty one).
    pub fn open(database: &Path) -> Result<Option<Self>> {
        let path = path_of(database);
        let mut file = match File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error).with_context(|| format!("opening {}", path.display())),
        };
        let mut bytes = [0; HEADER as usize];
        match file.read_exact(&mut bytes) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::UnexpectedEof => return Ok(None),
            Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
        }
        Ok(parse_header(&bytes).map(|header| Self { file, header }))
    }

    /// The file's length now.
    pub fn len(&self) -> Result<u64> {
        Ok(self.file.metadata()?.len())
    }

    /// Whether the log still has `position`: the same salts, and the frame there with the same
    /// running checksum (the header's, at frame 0).
    pub fn has(&self, position: &Position) -> Result<bool> {
        if position.salts != self.header.salts {
            return Ok(false);
        }
        if position.frame == 0 {
            return Ok(position.checksum == self.header.checksum);
        }
        let mut bytes = [0; FRAME_HEADER as usize];
        if !self.read_at(&mut bytes, self.header.offset(position.frame))? {
            return Ok(false);
        }
        let salts = (be(&bytes[8..12]), be(&bytes[12..16]));
        let checksum = (be(&bytes[16..20]), be(&bytes[20..24]));
        Ok(salts == position.salts && checksum == position.checksum)
    }

    /// The whole transactions after `from`, in order, up to the last frame that commits. Each
    /// frame's checksum is checked on the way, so its page is read too.
    pub fn commits_after(&self, from: &Position) -> Result<Vec<Commit>> {
        if from.salts != self.header.salts {
            bail!("the log isn't the one with those salts");
        }
        let page_size = self.header.page_size as usize;
        let mut frame = vec![0; FRAME_HEADER as usize + page_size];
        let mut at = *from;
        let mut commits = Vec::new();
        loop {
            let next = at.frame + 1;
            if !self.read_at(&mut frame, self.header.offset(next))? {
                break;
            }
            let salts = (be(&frame[8..12]), be(&frame[12..16]));
            if salts != self.header.salts {
                break;
            }
            let sum = checksum(&frame[..8], self.header.big_endian, at.checksum);
            let sum = checksum(&frame[24..], self.header.big_endian, sum);
            if sum != (be(&frame[16..20]), be(&frame[20..24])) {
                break;
            }
            at = Position {
                salts,
                frame: next,
                checksum: sum,
            };
            let pages = be(&frame[4..8]);
            if pages > 0 {
                commits.push(Commit { end: at, pages });
            }
        }
        Ok(commits)
    }

    /// Frame `frame`'s page number.
    pub fn page_number(&self, frame: u32) -> Result<u32> {
        let mut number = [0; 4];
        self.file
            .read_exact_at(&mut number, self.header.offset(frame))?;
        Ok(be(&number))
    }

    /// Frame `frame`'s page number, and its page into `page`.
    pub fn page(&self, frame: u32, page: &mut [u8]) -> Result<u32> {
        let offset = self.header.offset(frame);
        let mut number = [0; 4];
        self.file.read_exact_at(&mut number, offset)?;
        self.file.read_exact_at(page, offset + FRAME_HEADER)?;
        Ok(be(&number))
    }

    /// Fills `bytes` from `offset`: false if the file ends first.
    fn read_at(&self, bytes: &mut [u8], offset: u64) -> Result<bool> {
        match self.file.read_exact_at(bytes, offset) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == ErrorKind::UnexpectedEof => Ok(false),
            Err(error) => Err(error.into()),
        }
    }
}

/// The header in `bytes`, if it's a log's whole and checks out.
pub fn parse_header(bytes: &[u8; HEADER as usize]) -> Option<Header> {
    let big_endian = match be(&bytes[0..4]) {
        0x377f0682 => false,
        0x377f0683 => true,
        _ => return None,
    };
    let page_size = be(&bytes[8..12]);
    if !(512..=65536).contains(&page_size) || !page_size.is_power_of_two() {
        return None;
    }
    let header = Header {
        big_endian,
        page_size,
        salts: (be(&bytes[16..20]), be(&bytes[20..24])),
        checksum: (be(&bytes[24..28]), be(&bytes[28..32])),
    };
    (checksum(&bytes[..24], big_endian, (0, 0)) == header.checksum).then_some(header)
}

/// SQLite's checksum of `data` (a multiple of 8 bytes) going on from `sum`: its 32-bit words in
/// pairs, in the byte order the magic number says.
pub fn checksum(data: &[u8], big_endian: bool, (mut s0, mut s1): (u32, u32)) -> (u32, u32) {
    let word = |bytes: [u8; 4]| {
        if big_endian {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        }
    };
    for pair in data.as_chunks::<8>().0 {
        let (first, second) = pair.split_at(4);
        let first: [u8; 4] = first.try_into().unwrap_or_default();
        let second: [u8; 4] = second.try_into().unwrap_or_default();
        s0 = s0.wrapping_add(word(first)).wrapping_add(s1);
        s1 = s1.wrapping_add(word(second)).wrapping_add(s0);
    }
    (s0, s1)
}

/// A big-endian 32-bit number: the log's headers are all of them.
fn be(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes.try_into().unwrap_or_default())
}
