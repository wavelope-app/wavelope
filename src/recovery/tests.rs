//! The archive against SQLite itself: its log read as SQLite wrote it, and every moment archived
//! built again exactly, through checkpoints, the log starting over, a VACUUM, a schema change, a
//! relaunch, a crash and a write the archive didn't see.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use chrono::{Duration, TimeZone as _, Utc};
use rusqlite::Connection;

use super::archive::Archive;
use super::archiver::Archiver;
use super::wal::Wal;
use super::*;

/// A clock that starts at `start` (ms) and goes on a millisecond each time it's read, so a wait
/// for it to move on (`restore_to`) ends; `set` and `advance` move it.
#[derive(Clone)]
struct TestClock(Arc<AtomicI64>);

impl TestClock {
    fn new(start: i64) -> Self {
        Self(Arc::new(AtomicI64::new(start)))
    }

    fn clock(&self) -> Clock {
        let ms = self.0.clone();
        Arc::new(move || {
            let now = ms.fetch_add(1, Ordering::SeqCst);
            Utc.timestamp_millis_opt(now).unwrap()
        })
    }

    fn now(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }

    fn advance(&self, ms: i64) {
        self.0.fetch_add(ms, Ordering::SeqCst);
    }

    fn set(&self, ms: i64) {
        self.0.store(ms, Ordering::SeqCst);
    }
}

const START: i64 = 1_765_000_000_000;

fn small() -> Thresholds {
    Thresholds {
        checkpoint_frames: 20,
        segment_ms: 0,
    }
}

fn database(dir: &Path) -> (PathBuf, Connection) {
    let path = dir.join("mail.sqlite");
    let connection = crate::store::connect(&path).unwrap();
    connection
        .execute_batch("CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT NOT NULL);")
        .unwrap();
    (path, connection)
}

fn archiver(path: &Path, clock: &TestClock, thresholds: Thresholds) -> Archiver {
    let lock = Archive::of(path).lock().unwrap().expect("the lock");
    Archiver::open(path, lock, clock.clock(), thresholds, None).unwrap()
}

/// What's in the database: its schema and every row of `t`, in order.
fn digest(path: &Path) -> String {
    digest_on(&Connection::open(path).unwrap())
}

fn digest_on(connection: &Connection) -> String {
    let schema: String = connection
        .query_row(
            "SELECT group_concat(sql, ';') FROM (SELECT sql FROM sqlite_schema ORDER BY name)",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let mut statement = connection.prepare("SELECT * FROM t ORDER BY id").unwrap();
    let columns = statement.column_count();
    let rows: Vec<String> = statement
        .query_map([], |row| {
            (0..columns)
                .map(|column| row.get::<_, rusqlite::types::Value>(column))
                .map(|value| value.map(|value| format!("{value:?}")))
                .collect::<rusqlite::Result<Vec<_>>>()
                .map(|values| values.join("|"))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    format!("{schema}\n{}", rows.join(","))
}

/// The digest of the database built as of `at`.
fn built(dir: &Path, database: &Path, at: i64) -> String {
    let out = dir.join(format!("built-{at}.sqlite"));
    restore::build(&Archive::of(database), at, &out).unwrap();
    let digest = digest(&out);
    std::fs::remove_file(&out).unwrap();
    digest
}

/// A little pseudo-random sequence, the same each run.
struct Steps(u64);

impl Steps {
    fn next(&mut self, below: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % below
    }
}

/// A transaction of a few inserts, updates and deletes, some rows long enough to span pages.
fn change(connection: &Connection, steps: &mut Steps) {
    connection.execute_batch("BEGIN").unwrap();
    changes(connection, steps);
    connection.execute_batch("COMMIT").unwrap();
}

/// What `change` does, in a transaction already begun.
fn changes(connection: &Connection, steps: &mut Steps) {
    for _ in 0..=steps.next(4) {
        let id = steps.next(400) as i64;
        match steps.next(3) {
            0 => {
                let len = if steps.next(5) == 0 { 9000 } else { 40 };
                let text = format!("{id}-{}", "x".repeat(len + steps.next(50) as usize));
                connection
                    .execute(
                        "INSERT OR REPLACE INTO t (id, v) VALUES (?1, ?2)",
                        rusqlite::params![id, text],
                    )
                    .unwrap();
            }
            1 => {
                connection
                    .execute("UPDATE t SET v = v || 'u' WHERE id = ?1", [id])
                    .unwrap();
            }
            _ => {
                connection
                    .execute("DELETE FROM t WHERE id >= ?1 AND id < ?1 + 3", [id])
                    .unwrap();
            }
        }
    }
}

#[test]
fn reads_the_log_as_sqlite_wrote_it() {
    let dir = tempfile::tempdir().unwrap();
    let _archiving = Archiving::new();
    let (path, connection) = database(dir.path());
    for n in 0..5 {
        connection
            .execute("INSERT INTO t (v) VALUES (?1)", [format!("row {n}")])
            .unwrap();
    }
    let wal = Wal::open(&path).unwrap().expect("a log");
    assert_eq!(wal.header.page_size, 4096);
    let commits = wal.commits_after(&wal.header.start()).unwrap();
    // The table made, and five rows: six transactions.
    assert_eq!(commits.len(), 6);
    let pages: u32 = connection
        .pragma_query_value(None, "page_count", |row| row.get(0))
        .unwrap();
    assert_eq!(commits.last().unwrap().pages, pages);
    assert!(wal.has(&commits[2].end).unwrap());
    let mut torn = commits[2].end;
    torn.checksum.0 ^= 1;
    assert!(!wal.has(&torn).unwrap());
    // SQLite counts the same frames.
    let (_, log, _): (i64, i64, i64) = connection
        .query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .unwrap();
    assert_eq!(i64::from(commits.last().unwrap().end.frame), log);
}

#[test]
fn builds_every_moment_again() {
    let dir = tempfile::tempdir().unwrap();
    let _archiving = Archiving::new();
    let (path, a) = database(dir.path());
    let b = crate::store::connect(&path).unwrap();
    let clock = TestClock::new(START);
    let mut archiver = archiver(&path, &clock, small());
    let mut steps = Steps(7);
    let mut moments = Vec::new();
    for step in 0..400 {
        let connection = if steps.next(2) == 0 { &a } else { &b };
        change(connection, &mut steps);
        if step == 150 {
            a.execute_batch("VACUUM").unwrap();
        }
        if step == 250 {
            b.execute_batch("ALTER TABLE t ADD COLUMN w TEXT; UPDATE t SET w = 'w' WHERE id < 50")
                .unwrap();
        }
        if steps.next(3) == 0 {
            clock.advance(10);
            archiver.pass(false).unwrap();
            moments.push((clock.now(), digest(&path)));
            clock.advance(10);
        }
    }
    archiver.flush().unwrap();
    moments.push((clock.now(), digest(&path)));
    assert_eq!(Archive::of(&path).generations().unwrap().len(), 1);
    assert!(
        Archive::of(&path).generations().unwrap()[0]
            .checkpoint()
            .unwrap()
            .is_some(),
        "the log was checkpointed"
    );
    for (at, expected) in &moments {
        assert_eq!(&built(dir.path(), &path, *at), expected, "as of {at}");
    }
}

/// The archiver never holds writers back for long: a writer that gives up after 50 ms commits
/// all along while it takes a base of a 30 MB log and checkpoints a vacuum's, and every moment
/// archived is one the writer committed.
#[test]
fn writers_go_on_while_it_takes_a_base_and_checkpoints() {
    let dir = tempfile::tempdir().unwrap();
    let _archiving = Archiving::new();
    let (path, writer) = database(dir.path());
    writer
        .execute_batch(
            "CREATE TABLE seq (k INTEGER NOT NULL); INSERT INTO seq VALUES (0);
             CREATE TABLE big (b BLOB);
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 30)
               INSERT INTO big SELECT zeroblob(1048576) FROM n;",
        )
        .unwrap();
    assert!(Wal::open(&path).unwrap().unwrap().len().unwrap() > 30 << 20);
    let clock = TestClock::new(START);
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let archiving = {
        let (path, clock, done) = (path.clone(), clock.clone(), done.clone());
        std::thread::spawn(move || -> Result<()> {
            let mut archiver = archiver(&path, &clock, small());
            while !done.load(Ordering::SeqCst) {
                archiver.pass(false)?;
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            archiver.flush()?;
            Ok(())
        })
    };
    writer
        .busy_timeout(std::time::Duration::from_millis(50))
        .unwrap();
    let mut steps = Steps(13);
    // What `t` held after each commit, by `seq`'s number.
    let mut committed = vec![digest_on(&writer)];
    for k in 1..=300 {
        writer.execute_batch("BEGIN").unwrap();
        writer.execute("UPDATE seq SET k = ?1", [k]).unwrap();
        changes(&writer, &mut steps);
        writer.execute_batch("COMMIT").unwrap();
        committed.push(digest_on(&writer));
        if k == 150 {
            writer.execute_batch("VACUUM").unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    done.store(true, Ordering::SeqCst);
    archiving.join().unwrap().unwrap();

    let archive = Archive::of(&path);
    assert_eq!(archive.generations().unwrap().len(), 1);
    let end = archive.generations().unwrap()[0]
        .end()
        .unwrap()
        .unwrap()
        .time;
    let mut seen = Vec::new();
    for at in (0..=12).map(|n| START + (end - START) * n / 12) {
        let out = dir.path().join(format!("built-{at}.sqlite"));
        restore::build(&archive, at, &out).unwrap();
        let built = Connection::open(&out).unwrap();
        let k: usize = built
            .query_row("SELECT k FROM seq", [], |row| row.get(0))
            .unwrap();
        assert_eq!(digest_on(&built), committed[k], "as of {at}, commit {k}");
        drop(built);
        std::fs::remove_file(&out).unwrap();
        seen.push(k);
    }
    assert_eq!(seen.last(), Some(&300), "all of it archived");
    assert!(seen.windows(2).all(|pair| pair[0] <= pair[1]), "{seen:?}");
}

#[test]
fn goes_on_after_a_relaunch_a_crash_and_not_after_a_write_unseen() {
    let dir = tempfile::tempdir().unwrap();
    let archiving = Archiving::new();
    let (path, connection) = database(dir.path());
    let clock = TestClock::new(START);
    let mut steps = Steps(11);
    let mut moments = Vec::new();

    let mut archiver = archiver(&path, &clock, small());
    for _ in 0..30 {
        change(&connection, &mut steps);
        archiver.pass(false).unwrap();
    }
    moments.push((clock.now(), digest(&path)));
    // Quit and launched again: the same generation goes on.
    archiver.flush().unwrap();
    drop(archiver);
    clock.advance(1000);
    let mut archiver = archiver_again(&path, &clock);
    for _ in 0..30 {
        change(&connection, &mut steps);
        archiver.pass(false).unwrap();
    }
    moments.push((clock.now(), digest(&path)));
    let generations = || Archive::of(&path).generations().unwrap().len();
    assert_eq!(generations(), 1, "a relaunch goes on");

    // A crash: commits not archived yet, still in the log, archived at the next launch.
    for _ in 0..5 {
        change(&connection, &mut steps);
    }
    drop(archiver);
    clock.advance(1000);
    // Timed as the log was last written: by the test's clock, which isn't the Mac's.
    let left_over = left_over(&path).unwrap().map(|left| archiver::LeftOver {
        time: clock.now() - 500,
        ..left
    });
    let lock = Archive::of(&path).lock().unwrap().unwrap();
    let mut archiver = Archiver::open(&path, lock, clock.clock(), small(), left_over).unwrap();
    archiver.pass(true).unwrap();
    moments.push((clock.now(), digest(&path)));
    assert_eq!(generations(), 1, "after a crash it goes on");

    // Written and checkpointed while no Waterway watched: a new generation.
    archiver.flush().unwrap();
    drop(archiver);
    drop(archiving);
    {
        let plain = Connection::open(&path).unwrap();
        plain
            .execute("INSERT INTO t (v) VALUES ('unseen')", [])
            .unwrap();
        plain
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();
    }
    let _archiving = Archiving::new();
    clock.advance(1000);
    let mut archiver = archiver_again(&path, &clock);
    archiver.pass(true).unwrap();
    change(&connection, &mut steps);
    archiver.pass(true).unwrap();
    moments.push((clock.now(), digest(&path)));
    assert_eq!(generations(), 2, "a write unseen starts a new generation");
    for (at, expected) in &moments {
        assert_eq!(&built(dir.path(), &path, *at), expected, "as of {at}");
    }
}

fn archiver_again(path: &Path, clock: &TestClock) -> Archiver {
    archiver(path, clock, small())
}

#[test]
fn keeps_thirty_days() {
    let dir = tempfile::tempdir().unwrap();
    let _archiving = Archiving::new();
    let (path, connection) = database(dir.path());
    let day = Duration::days(1).num_milliseconds();
    let clock = TestClock::new(START);
    let mut archiver = archiver(&path, &clock, small());
    let mut steps = Steps(3);
    let mut moments = Vec::new();
    // A few changes a day for 45 days, each archived on its own.
    for d in 0..45 {
        clock.set(START + d * day);
        for _ in 0..4 {
            change(&connection, &mut steps);
            archiver.pass(false).unwrap();
            moments.push((clock.now(), digest(&path)));
            clock.advance(60_000);
        }
    }
    archiver.flush().unwrap();
    let archive = Archive::of(&path);
    let generation = archive.generations().unwrap().pop().unwrap();
    let segments = generation.segments().unwrap().len();
    let now = Utc.timestamp_millis_opt(START + 45 * day).unwrap();
    let report = maintain::maintain(&archive, now).unwrap();
    assert_eq!(report.rolled, 1);
    assert!(
        report.merged > 30,
        "each past day's segments merged: {report:?}"
    );
    assert!(generation.segments().unwrap().len() < segments / 2);
    let horizon = START + 15 * day;
    let oldest = report.oldest.unwrap();
    assert!(
        oldest <= horizon && oldest > horizon - day,
        "the base at the horizon"
    );
    for (at, expected) in moments.iter().filter(|(at, _)| *at >= horizon) {
        assert_eq!(&built(dir.path(), &path, *at), expected, "as of {at}");
    }
    let out = dir.path().join("too-early.sqlite");
    let early = restore::build(&archive, START + 10 * day, &out).unwrap_err();
    assert!(early.to_string().contains("goes back to"), "{early}");
    // Again the same day: nothing more to do.
    let again = maintain::maintain(&archive, now).unwrap();
    assert_eq!((again.rolled, again.merged, again.removed), (0, 0, 0));
}

/// A database of Waterway's, its queue and ids as a restore finds them.
fn queue(path: &Path) -> Vec<i64> {
    let connection = Connection::open(path).unwrap();
    connection
        .prepare("SELECT id FROM pending_changes ORDER BY id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn sequence(path: &Path, table: &str) -> i64 {
    Connection::open(path)
        .unwrap()
        .query_row(
            "SELECT seq FROM sqlite_sequence WHERE name = ?1",
            [table],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn restores_in_place_without_sending_twice_and_undoes() {
    let dir = tempfile::tempdir().unwrap();
    let _archiving = Archiving::new();
    let path = dir.path().join("mail.sqlite");
    drop(crate::store::Store::open(&path).unwrap());
    let connection = crate::store::connect(&path).unwrap();
    let queue_change = |change: &str| {
        connection
            .execute(
                "INSERT INTO pending_changes (email_id, change, created_at) VALUES (1, ?1, 'now')",
                [change],
            )
            .unwrap();
    };
    let clock = TestClock::new(START);
    let mut archiver = archiver(&path, &clock, Thresholds::default());
    queue_change("mailbox=archive");
    queue_change("seen=1");
    archiver.flush().unwrap();
    let restore_point = clock.now();
    clock.advance(60_000);
    // After it: the first change sent, another queued.
    connection
        .execute("DELETE FROM pending_changes WHERE id = 1", [])
        .unwrap();
    queue_change("mailbox=later");
    archiver.flush().unwrap();
    assert_eq!(queue(&path), [2, 3]);

    // Refused while Waterway archives it.
    let at = Utc.timestamp_millis_opt(restore_point).unwrap();
    let refused = restore_to(&path, at, clock.clock()).unwrap_err();
    assert!(refused.to_string().contains("quit it first"), "{refused}");
    drop(archiver);

    clock.advance(60_000);
    let said = restore_to(&path, at, clock.clock()).unwrap();
    assert!(said.contains("To undo it: --restore-to"), "{said}");
    // The change sent since isn't queued again; the one queued since was made after.
    assert_eq!(queue(&path), [2]);
    // No id used twice.
    assert_eq!(sequence(&path, "pending_changes"), 3);
    connection
        .execute(
            "INSERT INTO pending_changes (email_id, change, created_at) VALUES (1, 'x', 'now')",
            [],
        )
        .unwrap();
    assert_eq!(queue(&path), [2, 4]);

    // Undone: back as it was before the restore.
    let undo = said
        .rsplit_once("--restore-to '")
        .unwrap()
        .1
        .trim_end_matches('\'');
    let undo = parse_time(undo).unwrap();
    restore_to(&path, undo, clock.clock()).unwrap();
    assert_eq!(queue(&path), [2, 3]);

    // Brought back, then sent: restored to before again, it's sent already, not queued again.
    connection
        .execute("DELETE FROM pending_changes WHERE id = 3", [])
        .unwrap();
    clock.advance(60_000);
    restore_to(&path, at, clock.clock()).unwrap();
    assert_eq!(queue(&path), [2]);
    assert_eq!(Archive::of(&path).generations().unwrap().len(), 1);
}

#[test]
fn writes_a_copy_that_never_syncs() {
    let dir = tempfile::tempdir().unwrap();
    let _archiving = Archiving::new();
    let path = dir.path().join("mail.sqlite");
    let store = crate::store::Store::open(&path).unwrap();
    store
        .set_sync_account(&crate::store::SyncAccount {
            server: "https://jmap.example.com".into(),
            username: "me@example.com".into(),
        })
        .unwrap();
    drop(store);
    let connection = crate::store::connect(&path).unwrap();
    connection
        .execute(
            "INSERT INTO pending_changes (email_id, change, created_at) VALUES (1, 'seen=1', 'now')",
            [],
        )
        .unwrap();
    let clock = TestClock::new(START);
    let mut archiver = archiver(&path, &clock, Thresholds::default());
    archiver.flush().unwrap();
    let at = Utc.timestamp_millis_opt(clock.now()).unwrap();
    let into = dir.path().join("copy.sqlite");
    // While Waterway runs, too.
    let said = restore_copy(&path, at, &into).unwrap();
    assert!(said.contains("never syncs"), "{said}");
    let copy = crate::store::Store::open(&into).unwrap();
    assert!(copy.sync_account().unwrap().is_none());
    assert_eq!(queue(&into), Vec::<i64>::new());
    assert!(restore_copy(&path, at, &into).is_err(), "not over a file");
}

#[test]
fn reads_times_as_given() {
    let local = |text: &str| parse_time(text).unwrap().with_timezone(&chrono::Local);
    assert_eq!(
        local("2026-12-17 14:30").format("%F %T%.3f").to_string(),
        "2026-12-17 14:30:00.000"
    );
    assert_eq!(
        local("2026-12-17 14:30:05.250")
            .format("%F %T%.3f")
            .to_string(),
        "2026-12-17 14:30:05.250"
    );
    assert_eq!(
        parse_time("2026-12-17T14:30:00Z").unwrap(),
        Utc.with_ymd_and_hms(2026, 12, 17, 14, 30, 0).unwrap()
    );
    assert!(parse_time("yesterday").is_err());
}

/// Space made free in the database at `path`, as a lot of mail deleted at once leaves it:
/// `gone` MiB written and dropped, beside `kept` MiB that stay, in rows of `blob` bytes. SQLite
/// writes new rows into what's free first.
fn free_space(path: &Path, kept: u64, gone: u64, blob: u64) {
    let connection = crate::store::connect(path).unwrap();
    let rows = |mib: u64| (mib << 20) / blob;
    connection
        .execute_batch(&format!(
            "CREATE TABLE IF NOT EXISTS kept (b BLOB);
             CREATE TABLE gone (b BLOB);
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {})
               INSERT INTO kept SELECT zeroblob({blob}) FROM n WHERE {kept} > 0;
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {})
               INSERT INTO gone SELECT zeroblob({blob}) FROM n;
             DROP TABLE gone;",
            rows(kept).max(1),
            rows(gone),
        ))
        .unwrap();
}

#[test]
fn a_vacuum_is_due_once_a_lot_is_free_and_not_while_mail_comes_in() {
    let mib = |n: u64| n << 20;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    let store = crate::store::Store::open(&path).unwrap();
    assert_eq!(vacuum_due(&store).unwrap(), None, "a new database");

    // Most of it free, but less than 64 MiB.
    free_space(&path, 10, 60, 1 << 20);
    assert_eq!(vacuum_due(&store).unwrap(), None, "less than 64 MiB");
    // 70 MiB more written (the 60 free first) and deleted: 70 MiB free of 80.
    free_space(&path, 0, 70, 1 << 20);
    let due = vacuum_due(&store).unwrap().expect("due");
    assert!(due.free > mib(70) && due.free < mib(71), "{due:?}");
    assert!(due.size > mib(80) && due.size < mib(82), "{due:?}");

    // An account's mail still coming in, which would fill it again: not yet.
    let account = crate::store::SyncAccount::new("https://jmap.example.com", "me@example.com");
    store.set_sync_account(&account).unwrap();
    assert_eq!(vacuum_due(&store).unwrap(), None, "nothing brought in yet");
    let coming = r#"{"pass":"all","position":2000,"total":9000}"#;
    store.set_sync_value("backfill", coming).unwrap();
    assert_eq!(vacuum_due(&store).unwrap(), None, "bringing it in");
    let done = r#"{"pass":"check","position":9000,"total":9000,"done":true}"#;
    store.set_sync_value("backfill", done).unwrap();
    assert_eq!(vacuum_due(&store).unwrap(), Some(due), "all of it here");

    // 300 MiB more kept (the 70 free first), then 70 MiB free again: of 380, not worth it.
    free_space(&path, 300, 70, 1 << 20);
    let (pages, free, page_size) = store.free_pages().unwrap();
    assert!(free * page_size > mib(70), "{free} free");
    assert!(pages * page_size > mib(380), "{pages} pages");
    assert_eq!(vacuum_due(&store).unwrap(), None, "a small share of it");
}

#[test]
fn a_vacuum_interrupted_as_it_runs_changes_nothing_and_is_due_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    let store = crate::store::Store::open(&path).unwrap();
    // In rows of a kilobyte: many, each a step of the VACUUM's copying it.
    free_space(&path, 16, 80, 1000);
    let due = vacuum_due(&store).unwrap().expect("due");

    let connection = crate::store::connect(&path).unwrap();
    let interrupt = connection.get_interrupt_handle();
    let (running, began) = std::sync::mpsc::channel();
    // Every so many of its steps: it's running, and slowly enough to be interrupted then.
    connection.progress_handler(
        100,
        Some(move || {
            running.send(()).ok();
            std::thread::sleep(std::time::Duration::from_micros(200));
            false
        }),
    );
    let checked = path.clone();
    let interrupting = std::thread::spawn(move || {
        began.recv().unwrap();
        // The archiver leaves the log alone meanwhile.
        assert!(vacuuming(&checked));
        interrupt.interrupt();
    });
    let error = vacuum(&connection, &path).unwrap_err();
    interrupting.join().unwrap();
    let code = error.downcast_ref::<rusqlite::Error>();
    assert_eq!(
        code.and_then(rusqlite::Error::sqlite_error_code),
        Some(rusqlite::ErrorCode::OperationInterrupted),
        "{error:#}"
    );
    assert!(!vacuuming(&path));
    assert_eq!(vacuum_due(&store).unwrap(), Some(due), "nothing changed");

    // Let be, it's done: nothing free.
    connection.progress_handler(0, None::<fn() -> bool>);
    let after = vacuum(&connection, &path).unwrap();
    assert!(after <= due.size - due.free && after > 16 << 20, "{after}");
    assert_eq!(vacuum_due(&store).unwrap(), None);
    assert_eq!(store.free_pages().unwrap().1, 0);
}

#[test]
fn a_restore_writes_the_records_as_they_were_then_after_the_servers() {
    use crate::address::Address;
    use crate::rich::TextFormat;
    use crate::store::records::RecordKind;
    use crate::store::{ContactEdit, Incoming, Mailbox, Store};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    let store = Store::open(&path).unwrap();
    let mail_from = |from: &str| {
        store
            .insert_incoming(&Incoming {
                mailbox: Mailbox::Inbox,
                seen: false,
                from: Address::new("", from),
                reply_to: "",
                to: "me@example.com",
                cc: "",
                subject: "Hello",
                text: "Hi.",
                html: "",
                format: TextFormat::default(),
                remote_images: 0,
                received_at: Utc::now(),
                jmap_id: None,
                bcc: "",
                message_id: None,
                references: "",
                thread: None,
            })
            .unwrap();
        store.contact_of(from).unwrap().unwrap()
    };
    // Each record written as the server takes it, its message named for its revision.
    let write_all = |store: &Store| {
        let database = store.database_id().unwrap();
        let writes = store.records_to_write(&database, Utc::now()).unwrap();
        for write in &writes {
            let id = format!("{}-{}", write.row.uid, write.file.revision);
            store.record_written(write, &id, None).unwrap();
        }
        writes.len()
    };
    let jana = mail_from("jana@example.com");
    let ivan = mail_from("ivan@example.com");
    store.set_sender_approved(ivan, true).unwrap();
    write_all(&store);
    let ivan_uid = store.record_of(ivan).unwrap().unwrap().uid;
    let then = dir.path().join("then.sqlite");
    Connection::open(&path)
        .unwrap()
        .execute("VACUUM INTO ?1", [then.to_str().unwrap()])
        .unwrap();

    // Since: Jana approved, Ivan's company, Otto a new contact, all on the server.
    store.set_sender_approved(jana, true).unwrap();
    store
        .save_contact(&ContactEdit {
            id: Some(ivan),
            name: "Ivan".into(),
            company: "Acme".into(),
            addresses: vec!["ivan@example.com".into()],
            ..ContactEdit::default()
        })
        .unwrap();
    let otto = mail_from("otto@example.com");
    store.set_sender_approved(otto, true).unwrap();
    assert_eq!(write_all(&store), 3);
    let jana_uid = store.record_of(jana).unwrap().unwrap().uid;
    let otto_uid = store.record_of(otto).unwrap().unwrap().uid;
    drop(store);

    restore::reconcile(&then, &path).unwrap();
    let restored = Store::open(&then).unwrap();
    let database = restored.database_id().unwrap();
    let writes = restored.records_to_write(&database, Utc::now()).unwrap();
    let written = |uid: &str| {
        (writes.iter())
            .find(|write| write.row.uid == uid)
            .unwrap_or_else(|| panic!("{uid} written"))
    };
    // Each the revision after the server's, replacing it.
    let ivan_write = written(&ivan_uid);
    assert_eq!(ivan_write.file.revision, 3);
    assert_eq!(
        ivan_write.row.jmap_id.as_deref(),
        Some(&*format!("{ivan_uid}-2"))
    );
    assert_eq!(ivan_write.file.fields["company"], "");
    // Jana's is hers again, as a new sender.
    let jana_write = written(&jana_uid);
    assert_eq!(jana_write.file.revision, 2);
    assert_eq!(jana_write.file.kind, "contact");
    assert_eq!(jana_write.file.fields["approved"], false);
    assert_eq!(restored.record_of(jana).unwrap().unwrap().uid, jana_uid);
    // Otto wasn't anyone then: a tombstone.
    let otto_write = written(&otto_uid);
    assert_eq!(otto_write.file.kind, "tombstone");
    assert_eq!(otto_write.file.revision, 2);
    assert_eq!(
        restored.record_row(&otto_uid).unwrap().unwrap().kind,
        RecordKind::Tombstone
    );
    // The rest is as the server has it.
    assert_eq!(
        writes.len(),
        3,
        "{:?}",
        writes.iter().map(|w| &w.row.uid).collect::<Vec<_>>()
    );
}

#[test]
fn a_restore_keeps_the_address_book_as_it_is_and_writes_the_cards_as_they_were_then() {
    use crate::address::Address;
    use crate::rich::TextFormat;
    use crate::store::{Incoming, Mailbox, Store};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    let store = Store::open(&path).unwrap();
    let approved = |from: &str| {
        store
            .insert_incoming(&Incoming {
                mailbox: Mailbox::Inbox,
                seen: false,
                from: Address::new("", from),
                reply_to: "",
                to: "me@example.com",
                cc: "",
                subject: "Hello",
                text: "Hi.",
                html: "",
                format: TextFormat::default(),
                remote_images: 0,
                received_at: Utc::now(),
                jmap_id: None,
                bcc: "",
                message_id: None,
                references: "",
                thread: None,
            })
            .unwrap();
        let contact = store.contact_of(from).unwrap().unwrap();
        store.set_sender_approved(contact, true).unwrap();
        contact
    };
    // Records and cards written as the server takes them, a card named for its contact.
    let write_all = |store: &Store| {
        let database = store.database_id().unwrap();
        for write in store.records_to_write(&database, Utc::now()).unwrap() {
            let id = format!("{}-{}", write.row.uid, write.file.revision);
            store.record_written(&write, &id, None).unwrap();
        }
        let plan = store.cards_to_write().unwrap();
        for write in &plan.write {
            let id = write
                .card
                .clone()
                .unwrap_or(format!("card-{}", write.contact.0));
            store.card_written(write, &id, None).unwrap();
        }
        for id in &plan.destroy {
            store.card_destroyed(id).unwrap();
        }
        if let Some(group) = &plan.group {
            store.group_written("news", &group.members).unwrap();
        }
    };
    store.set_cards_wanted(true).unwrap();
    let ivan = approved("ivan@example.com");
    write_all(&store);
    store.set_sync_value("card_state", "then").unwrap();
    let then = dir.path().join("then.sqlite");
    Connection::open(&path)
        .unwrap()
        .execute("VACUUM INTO ?1", [then.to_str().unwrap()])
        .unwrap();

    // Since: Ivan taken back to New senders (his card deleted), Otto approved (a card made).
    store.set_sender_approved(ivan, false).unwrap();
    let otto = approved("otto@example.com");
    write_all(&store);
    let rows = store.card_rows().unwrap();
    assert!(!rows.iter().any(|row| row.id == format!("card-{}", ivan.0)));
    let otto_card = format!("card-{}", otto.0);
    assert!(rows.iter().any(|row| row.id == otto_card));
    store.set_sync_value("card_state", "now").unwrap();
    drop(store);

    restore::reconcile(&then, &path).unwrap();
    let restored = Store::open(&then).unwrap();
    // Read on from where the address book is now, not then: Ivan's card deleted since isn't
    // one deleted elsewhere, which would send him back to New senders.
    assert_eq!(
        restored.sync_value("card_state").unwrap().as_deref(),
        Some("now")
    );
    assert!(restored.contact(ivan).unwrap().unwrap().approved);
    // Otto's card is Waterway's, of no one here: deleted. Ivan's made again, his record's uid.
    let plan = restored.cards_to_write().unwrap();
    assert_eq!(plan.destroy, vec![otto_card.clone()]);
    let ivan_write = (plan.write.iter())
        .find(|write| write.contact == ivan)
        .expect("Ivan's card made again");
    assert_eq!(ivan_write.card, None);
    assert_eq!(
        ivan_write.uid,
        restored.record_of(ivan).unwrap().unwrap().uid
    );
    // Read before it's deleted, it's Waterway's still, and approves no one.
    let otto_row = (restored.card_rows().unwrap().into_iter())
        .find(|row| row.id == otto_card)
        .unwrap();
    let card = crate::store::cards::ServerCard {
        id: otto_card.clone(),
        uid: otto_row.uid.clone(),
        emails: vec!["otto@example.com".into()],
        ..Default::default()
    };
    restored.card_seen(&card, None).unwrap();
    assert!(restored.contact_of("otto@example.com").unwrap().is_none());
    assert_eq!(restored.cards_to_write().unwrap().destroy, vec![otto_card]);
}
