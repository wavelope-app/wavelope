//! The database built again as of a moment, from the archive: the newest base at or before it,
//! then each commit after the base up to the moment, its pages written where they go and the file
//! cut to the length it left. What the archive can restore to, generation by generation
//! (`spans`); a database restored in place reconciled with the one it replaces (`reconcile`) and
//! written into it in one transaction (`copy_into`).

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::os::unix::fs::{FileExt as _, OpenOptionsExt as _};
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use chrono::Utc;
use rusqlite::{Connection, OptionalExtension as _};

use super::archive::{Archive, Generation, Reader, read_base_header, read_segment_header};

/// What a generation can be restored to: any moment from `start` (its first base's) to `end` (its
/// last commit's), in ms since 1970.
#[derive(Clone, Debug)]
pub struct Span {
    pub generation: Generation,
    pub start: i64,
    pub end: i64,
    /// Its commits archived since its first base.
    pub commits: u64,
}

/// The archive's generations that can be restored to, oldest first. One that can't be read is
/// said in the log and left out (`unread`): the others can be restored to all the same.
pub fn spans(archive: &Archive) -> Result<Vec<Span>> {
    let mut spans = Vec::new();
    for generation in archive.generations()? {
        match span(&generation) {
            Ok(span) => spans.extend(span),
            Err(error) => log::warn!(
                "recovery: generation {} can't be read: {error:#}",
                generation.name
            ),
        }
    }
    Ok(spans)
}

/// What `generation` can be restored to: up to its last segment that can be read. None if its
/// start was cut short.
fn span(generation: &Generation) -> Result<Option<Span>> {
    let bases = generation.bases()?;
    let (Some(first), Some(last)) = (bases.first(), bases.last()) else {
        return Ok(None);
    };
    let (first, last) = (
        read_base_header(&first.path)?,
        read_base_header(&last.path)?,
    );
    let (mut commit, mut end) = (last.commit, last.time);
    for segment in generation.segments()?.iter().rev() {
        match read_segment_header(&segment.path) {
            Ok(header) => {
                (commit, end) = (header.last, header.last_time);
                break;
            }
            Err(error) => log::warn!("recovery: a segment can't be read: {error:#}"),
        }
    }
    Ok(Some(Span {
        generation: generation.clone(),
        start: first.time,
        end,
        commits: commit.saturating_sub(first.commit),
    }))
}

/// The generations that got going but aren't among `spans`: they can't be read.
pub fn unread(archive: &Archive, spans: &[Span]) -> Result<Vec<Generation>> {
    let mut generations = archive.generations()?;
    generations.retain(|generation| {
        !spans.iter().any(|span| span.generation == *generation) && !generation.unstarted()
    });
    Ok(generations)
}

/// What was built: the database as of commit `commit`, made at `time`.
#[derive(Clone, Copy, Debug)]
pub struct Built {
    pub commit: u64,
    pub time: i64,
}

/// The database as of the last commit at or before `at` the archive has, built into `out` (a
/// new file).
pub fn build(archive: &Archive, at: i64, out: &Path) -> Result<Built> {
    let spans = spans(archive)?;
    let unread = unread(archive, &spans)?;
    let Some(span) = spans.iter().rev().find(|span| span.start <= at) else {
        match spans.first() {
            None if !unread.is_empty() => bail!("the archive can't be read: the log says why"),
            Some(oldest) => bail!(
                "the archive goes back to {} only",
                super::local(oldest.start)
            ),
            None => bail!("there's nothing in the archive yet"),
        }
    };
    // What the database was then may be in a later one that can't be read: said, rather than
    // given as it was before.
    let lost = unread.iter().find(|generation| {
        generation.order() > span.generation.order()
            && generation.started().is_some_and(|started| started <= at)
    });
    if let Some(lost) = lost {
        bail!(
            "generation {}, which has it, can't be read: before it, the archive goes up to {}",
            lost.name,
            super::local(span.end)
        );
    }
    build_in(&span.generation, at, out)
}

/// The database as of the last commit at or before `at` in `generation`, built into `out`, a new
/// file that's mine alone to read, as the mail in it is.
pub fn build_in(generation: &Generation, at: i64, out: &Path) -> Result<Built> {
    let mut base = None;
    for named in generation.bases()? {
        let header = read_base_header(&named.path)?;
        if header.time <= at {
            base = Some((named, header));
        }
    }
    let Some((named, header)) = base else {
        bail!("generation {} starts after that", generation.name);
    };
    let file = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(out)
        .with_context(|| format!("creating {}", out.display()))?;
    let page_size = header.page_size;
    let (mut reader, _) = Reader::base(&named.path)?;
    let mut buffer = vec![0; 1 << 20];
    let mut left = u64::from(header.pages) * u64::from(page_size);
    let mut offset = 0;
    while left > 0 {
        let n = buffer.len().min(usize::try_from(left)?);
        reader.read(&mut buffer[..n])?;
        file.write_all_at(&buffer[..n], offset)?;
        offset += n as u64;
        left -= n as u64;
    }
    reader.finish()?;
    let mut built = Built {
        commit: header.commit,
        time: header.time,
    };
    let mut page = vec![0; page_size as usize];
    'segments: for segment in generation.segments()? {
        if segment.last <= built.commit {
            continue;
        }
        match read_segment_header(&segment.path) {
            Ok(header) if header.first_time > at => break,
            Ok(_) => {}
            // As of the last commit before it, that's all there is to read.
            Err(_) if built.time >= at => break,
            Err(error) => {
                let last = super::local(built.time);
                return Err(error.context(format!("the archive can't be read after {last}")));
            }
        }
        let (mut reader, header) = Reader::segment(&segment.path)?;
        if header.page_size != page_size {
            bail!("{} has pages of another size", segment.path.display());
        }
        while let Some(commit) = reader.commit()? {
            if commit.number <= built.commit {
                for _ in 0..commit.count {
                    reader.page(&mut page)?;
                }
                continue;
            }
            if commit.time > at {
                break 'segments;
            }
            if commit.number != built.commit + 1 {
                bail!(
                    "commit {} is missing from generation {}",
                    built.commit + 1,
                    generation.name
                );
            }
            for _ in 0..commit.count {
                let number = reader.page(&mut page)?;
                file.write_all_at(&page, u64::from(number - 1) * u64::from(page_size))?;
            }
            file.set_len(u64::from(commit.size) * u64::from(page_size))?;
            built.commit = commit.number;
            built.time = commit.time;
        }
        reader.finish()?;
    }
    // A database of its own, not one in the log's mode: opened, it makes no log beside it.
    file.write_all_at(&[1, 1], 18)?;
    file.sync_all()?;
    Ok(built)
}

/// Whether the database built at `path` is whole (`PRAGMA integrity_check`), and of a version
/// this Waterway knows.
pub fn check(path: &Path, quick: bool) -> Result<()> {
    let connection = Connection::open(path)?;
    let pragma = if quick {
        "PRAGMA quick_check"
    } else {
        "PRAGMA integrity_check"
    };
    let result: String = connection.query_row(pragma, [], |row| row.get(0))?;
    if result != "ok" {
        bail!("the database built isn't whole: {result}");
    }
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let latest = crate::store::latest_version();
    if version > latest {
        bail!("it's from a newer Waterway (version {version}; this one knows {latest})");
    }
    Ok(())
}

/// Whether the database attached as `schema` has `table`.
fn has_table(connection: &Connection, schema: &str, table: &str) -> Result<bool> {
    let sql = format!("SELECT 1 FROM {schema}.sqlite_schema WHERE type = 'table' AND name = ?1");
    let found = connection.query_row(&sql, [table], |_| Ok(())).optional()?;
    Ok(found.is_some())
}

/// Where a restore notes the queued changes it took out of the queue: never sent, so not sent
/// since either (`reconcile`).
const WITHDRAWN: &str = "withdrawn_changes";

/// The database built at `path`, reconciled with the one it replaces, `database`, before it's
/// written into it. A change queued at the moment restored to that isn't queued now was sent
/// since, so it isn't queued again (nothing reaches the server twice), unless a restore took it
/// out (`WITHDRAWN`), unsent: undoing that restore queues it again. And no id is used again that
/// the database has used (each table's `sqlite_sequence` at least as far on).
pub fn reconcile(path: &Path, database: &Path) -> Result<()> {
    let connection = Connection::open(path)?;
    let live = database
        .to_str()
        .context("the database's path isn't UTF-8")?;
    connection.execute("ATTACH DATABASE ?1 AS live", [live])?;
    let has = |schema: &str, table: &str| has_table(&connection, schema, table);
    let ids = |sql: &str| -> Result<BTreeSet<i64>> {
        let mut statement = connection.prepare(sql)?;
        let ids = statement.query_map([], |row| row.get(0))?;
        Ok(ids.collect::<rusqlite::Result<_>>()?)
    };
    let queue = has("main", "pending_changes")? && has("live", "pending_changes")?;
    let sequences = has("main", "sqlite_sequence")? && has("live", "sqlite_sequence")?;
    let records = has("main", "records")? && has("live", "records")?;
    let cards = has("main", "cards")? && has("live", "cards")?;
    connection.execute_batch("BEGIN")?;
    if records {
        reconcile_records(&connection)?;
    }
    if cards {
        reconcile_cards(&connection)?;
    }
    if queue {
        let withdrawn: BTreeSet<i64> = match has("live", "settings")? {
            true => connection
                .query_row(
                    "SELECT value FROM live.settings WHERE key = ?1",
                    [WITHDRAWN],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
                .unwrap_or_default()
                .split(',')
                .filter_map(|id| id.parse().ok())
                .collect(),
            false => BTreeSet::new(),
        };
        let now = ids("SELECT id FROM live.pending_changes")?;
        let restored = ids("SELECT id FROM main.pending_changes")?;
        let kept: BTreeSet<i64> = restored
            .iter()
            .filter(|id| now.contains(id) || withdrawn.contains(id))
            .copied()
            .collect();
        for id in restored.difference(&kept) {
            connection.execute("DELETE FROM main.pending_changes WHERE id = ?1", [id])?;
        }
        // Taken out now, or by a restore before and not brought back.
        let withdrawn: Vec<String> = now
            .union(&withdrawn)
            .filter(|id| !kept.contains(id))
            .map(i64::to_string)
            .collect();
        if has("main", "settings")? {
            connection.execute("DELETE FROM main.settings WHERE key = ?1", [WITHDRAWN])?;
            if !withdrawn.is_empty() {
                connection.execute(
                    "INSERT INTO main.settings (key, value) VALUES (?1, ?2)",
                    [WITHDRAWN, &withdrawn.join(",")],
                )?;
            }
        }
    }
    if sequences {
        connection.execute_batch(
            "UPDATE main.sqlite_sequence
                SET seq = max(seq, (SELECT l.seq FROM live.sqlite_sequence l
                                     WHERE l.name = main.sqlite_sequence.name))
              WHERE name IN (SELECT name FROM live.sqlite_sequence);
             INSERT INTO main.sqlite_sequence (name, seq)
             SELECT l.name, l.seq FROM live.sqlite_sequence l
              WHERE l.name NOT IN (SELECT name FROM main.sqlite_sequence)
                AND l.name IN (SELECT name FROM main.sqlite_schema WHERE type = 'table');",
        )?;
    }
    connection.execute_batch("COMMIT")?;
    connection.execute_batch("DETACH DATABASE live")?;
    Ok(())
}

/// Waterway's records (`store/records.rs`) as the server has them now, from the database
/// replaced (`live`), with the state restored to written as the next revision of each: what's
/// there that differs. A record of a contact that's here is theirs again; one of a contact made
/// since is a tombstone; a tombstone stays one. A record the server doesn't have (one written
/// for another account, a tombstone kept long enough) is written anew. The server's messages
/// still to destroy, and its threads' dates in the Trash, are kept too.
fn reconcile_records(connection: &Connection) -> Result<()> {
    let now = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    connection.execute_batch(
        "UPDATE main.records SET revision = 0, jmap_id = NULL, updated_at = NULL, fields = NULL,
                                 picture = NULL, changed = changed + 1
          WHERE uid NOT IN (SELECT uid FROM live.records);
         UPDATE main.records
            SET revision = l.revision, jmap_id = l.jmap_id, updated_at = l.updated_at,
                fields = l.fields, picture = l.picture, changed = records.changed + 1
           FROM live.records AS l
          WHERE l.uid = records.uid;
         INSERT INTO main.records (uid, kind, contact_id, revision, jmap_id, updated_at, fields,
                                   picture, changed, merged_into, gone_at)
         SELECT uid, kind, NULL, revision, jmap_id, updated_at, fields, picture, 0, merged_into,
                gone_at
           FROM live.records
          WHERE kind = 'tombstone' AND uid NOT IN (SELECT uid FROM main.records);
         INSERT INTO main.records (uid, kind, contact_id, revision, jmap_id, updated_at, fields,
                                   picture, changed, merged_into, gone_at)
         SELECT uid, 'contact', contact_id, revision, jmap_id, updated_at, fields, picture, 1,
                NULL, NULL
           FROM live.records
          WHERE kind = 'contact' AND uid NOT IN (SELECT uid FROM main.records)
            AND contact_id IN (SELECT id FROM main.contacts)
            AND contact_id NOT IN (SELECT contact_id FROM main.records
                                    WHERE contact_id IS NOT NULL);
         INSERT OR IGNORE INTO main.stale_records (jmap_id) SELECT jmap_id FROM live.stale_records;
         INSERT OR IGNORE INTO main.trash_dates (jmap_thread_id, trashed_at)
         SELECT jmap_thread_id, trashed_at FROM live.trash_dates;",
    )?;
    connection.execute(
        "INSERT INTO main.records (uid, kind, contact_id, revision, jmap_id, updated_at, fields,
                                   picture, changed, merged_into, gone_at)
         SELECT uid, 'tombstone', NULL, revision, jmap_id, updated_at, fields, picture, 1, NULL,
                ?1
           FROM live.records
          WHERE uid NOT IN (SELECT uid FROM main.records)",
        [now],
    )?;
    Ok(())
}

/// The address book's cards as the server has them now, and where its read had got to, from
/// the database replaced: read from the restored one's state, a card Waterway deleted since
/// would be one deleted elsewhere, its contact sent back to New senders. Each of Waterway's is
/// its contact's by its uid, the record's, in the database restored: a contact made since has
/// none there, so its card is deleted, and one approved then and not since gets a card again.
/// One made elsewhere stays in step with its contact while they're there (ids aren't reused).
fn reconcile_cards(connection: &Connection) -> Result<()> {
    connection.execute_batch(
        "DELETE FROM main.cards;
         INSERT INTO main.cards (id, uid, kind, ours, contact_id, emails, written)
         SELECT l.id, l.uid, l.kind, l.ours,
                CASE WHEN l.ours
                     THEN (SELECT r.contact_id FROM main.records r
                            WHERE r.uid = l.uid
                              AND r.contact_id IN (SELECT id FROM main.contacts))
                     ELSE (SELECT c.id FROM main.contacts c WHERE c.id = l.contact_id)
                END,
                l.emails, l.written
           FROM live.cards l;
         DELETE FROM main.sync_state WHERE key IN ('card_state', 'address_book');
         INSERT INTO main.sync_state (key, value)
         SELECT key, value FROM live.sync_state
          WHERE key IN ('card_state', 'address_book');",
    )?;
    Ok(())
}

/// A copy to look at, never to sync: no account, nothing queued for a server.
pub fn detach(path: &Path) -> Result<()> {
    let connection = Connection::open(path)?;
    for table in ["sync_state", "pending_changes"] {
        if has_table(&connection, "main", table)? {
            connection.execute(&format!("DELETE FROM {table}"), [])?;
        }
    }
    Ok(())
}

/// The database at `path` written into `database` in one transaction (SQLite's backup), through
/// a connection that archives as the app's do: the archive has the restore as a commit.
pub fn copy_into(path: &Path, database: &Path) -> Result<()> {
    let source = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut live = crate::store::connect(database)?;
    let backup = rusqlite::backup::Backup::new(&source, &mut live)?;
    match backup.step(-1)? {
        rusqlite::backup::StepResult::Done => Ok(()),
        other => bail!("the restore was cut short ({other:?})"),
    }
}

/// What SQLite left beside a database it checked.
pub fn remove_journal(path: &Path) {
    for suffix in ["-journal", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        fs::remove_file(name).ok();
    }
}
