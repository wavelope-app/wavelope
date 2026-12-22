//! The archive kept to `RECOVERY_DAYS`, once a day: a past day's segments merged into one, a
//! generation's base rolled forward to the oldest moment still kept once it's a week behind it,
//! what's before that removed, and a generation removed once a later one covers the whole
//! window. Nothing here opens the live database: the archiver goes on meanwhile, and writes only
//! segments newer than any merged or removed.

use std::fs;
use std::path::Path;

use anyhow::Result;
use chrono::{DateTime, Duration, Local, TimeZone as _, Utc};

use super::archive::{Archive, Generation, Named, Reader, SegmentHeader, Writer, tmp_of};
use super::archive::{BaseHeader, read_base_header, read_segment_header};
use super::restore::{self, spans};
use super::{RECOVERY_DAYS, ROLL_DAYS, archiver};
use crate::LogErr as _;

/// What maintenance found and did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub merged: usize,
    pub rolled: usize,
    pub removed: usize,
    /// The oldest moment the archive can restore to (ms), and its size.
    pub oldest: Option<i64>,
    pub size: u64,
}

pub fn maintain(archive: &Archive, now: DateTime<Utc>) -> Result<Report> {
    let horizon = (now - Duration::days(RECOVERY_DAYS)).timestamp_millis();
    let mut report = Report::default();
    let generations = archive.generations()?;
    let newest = generations.last().cloned();
    remove_cut_short(archive, now).log_err("clear what a restore left");
    for generation in &generations {
        remove_stale_tmp(generation, now)
            .log_err(format_args!("clear generation {}", generation.name));
    }

    // A generation goes once a later one starts at or before the horizon: everything from then
    // on is restored from that one. One whose start was cut short goes, unless it's the newest
    // (the archiver may be taking its base); one that can't be read stays till it's covered.
    let spans = spans(archive)?;
    for generation in &generations {
        let covered = spans
            .iter()
            .any(|span| span.generation.order() > generation.order() && span.start <= horizon);
        let unstarted = Some(generation) != newest.as_ref() && generation.unstarted();
        if covered || unstarted {
            let removed = fs::remove_dir_all(&generation.dir)
                .log_err(format_args!("remove generation {}", generation.name));
            report.removed += usize::from(removed.is_some());
        }
    }

    let yesterday = start_of_yesterday(now);
    // One that can't be merged or rolled forward doesn't keep the others from it.
    for generation in archive.generations()? {
        let failed = format_args!("keep generation {}", generation.name).to_string();
        let merged = merge(&generation, yesterday).log_err(&failed);
        report.merged += merged.unwrap_or(0);
        let rolled = roll(&generation, horizon).log_err(&failed);
        report.rolled += usize::from(rolled == Some(true));
    }
    report.oldest = spans_now(archive)?;
    report.size = archive.size()?;
    Ok(report)
}

fn spans_now(archive: &Archive) -> Result<Option<i64>> {
    Ok(spans(archive)?.first().map(|span| span.start))
}

/// The start of yesterday, on this Mac's clock, in ms.
fn start_of_yesterday(now: DateTime<Utc>) -> i64 {
    let today = now.with_timezone(&Local).date_naive();
    let yesterday = today.pred_opt().unwrap_or(today);
    let midnight = yesterday.and_hms_opt(0, 0, 0).unwrap_or_default();
    Local
        .from_local_datetime(&midnight)
        .earliest()
        .map_or(now.timestamp_millis(), |at| at.timestamp_millis())
}

/// Whether the file at `path` was last written over an hour ago: it isn't being written now.
fn stale(path: &Path, now: DateTime<Utc>) -> Result<bool> {
    let modified: DateTime<Utc> = fs::metadata(path)?.modified()?.into();
    Ok(now - modified > Duration::hours(1))
}

/// The database a restore was building when it was cut short.
fn remove_cut_short(archive: &Archive, now: DateTime<Utc>) -> Result<()> {
    let building = archive.restoring();
    if building.exists() && stale(&building, now)? {
        fs::remove_file(&building)?;
        remove_journal(&building);
    }
    Ok(())
}

/// What's left of a file being written when the app stopped, and the segments a merge cut short
/// had merged already.
fn remove_stale_tmp(generation: &Generation, now: DateTime<Utc>) -> Result<()> {
    for entry in fs::read_dir(&generation.dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|its| its == "tmp") && stale(&path, now)? {
            fs::remove_file(path)?;
        }
    }
    for segment in generation.superseded()? {
        fs::remove_file(segment.path)?;
    }
    Ok(())
}

/// Each day's segments before `before` merged into one, every commit as it was. How many merged
/// segments were written.
fn merge(generation: &Generation, before: i64) -> Result<usize> {
    let mut groups: Vec<Vec<(Named, SegmentHeader)>> = Vec::new();
    for segment in generation.segments()? {
        let header = read_segment_header(&segment.path)?;
        if header.last_time >= before {
            break;
        }
        let day = |time: i64| {
            Local
                .timestamp_millis_opt(time)
                .single()
                .map(|at| at.date_naive())
        };
        let joins = groups
            .last()
            .and_then(|group| group.last())
            .is_some_and(|(last, head)| {
                last.last + 1 == segment.first && day(head.first_time) == day(header.first_time)
            });
        match groups.last_mut() {
            Some(group) if joins => group.push((segment, header)),
            _ => groups.push(vec![(segment, header)]),
        }
    }
    let mut merged = 0;
    for group in groups.into_iter().filter(|group| group.len() > 1) {
        let (Some((first, head)), Some((last, tail))) = (group.first(), group.last()) else {
            continue;
        };
        let header = SegmentHeader {
            first: first.first,
            last: last.last,
            first_time: head.first_time,
            last_time: tail.last_time,
            page_size: head.page_size,
            position: tail.position,
        };
        let mut writer = Writer::segment(generation.segment_path(first.first, last.last), &header)?;
        let mut page = vec![0; head.page_size as usize];
        for (segment, _) in &group {
            let (mut reader, _) = Reader::segment(&segment.path)?;
            while let Some(commit) = reader.commit()? {
                writer.commit(&commit)?;
                for _ in 0..commit.count {
                    let number = reader.page(&mut page)?;
                    writer.page(number, &page)?;
                }
            }
            reader.finish()?;
        }
        writer.finish()?;
        for (segment, _) in &group {
            fs::remove_file(&segment.path)?;
        }
        merged += 1;
    }
    Ok(merged)
}

/// The generation's base rolled forward to the last commit at or before `horizon`, once its
/// base is `ROLL_DAYS` behind that: built, checked, kept, and what's before it removed (all but
/// the last segment, which says where the archive goes on from).
fn roll(generation: &Generation, horizon: i64) -> Result<bool> {
    let Some(base) = generation.bases()?.first().cloned() else {
        return Ok(false);
    };
    let header = read_base_header(&base.path)?;
    if horizon - header.time < Duration::days(ROLL_DAYS).num_milliseconds() {
        return Ok(false);
    }
    let raw = tmp_of(&generation.dir.join("rolled.raw"));
    // One cut short, under an hour ago: only the upkeep rolls.
    fs::remove_file(&raw).ok();
    let built = restore::build_in(generation, horizon, &raw);
    let result = built.and_then(|built| {
        if built.commit == header.commit {
            return Ok(false);
        }
        restore::check(&raw, true)?;
        let pages = u32::try_from(fs::metadata(&raw)?.len() / u64::from(header.page_size))?;
        let rolled = BaseHeader {
            commit: built.commit,
            time: built.time,
            page_size: header.page_size,
            pages,
            position: None,
        };
        archiver::write_base(&raw, generation.base_path(built.commit), &rolled)?;
        remove_before(generation, built.commit)?;
        Ok(true)
    });
    fs::remove_file(&raw).ok();
    remove_journal(&raw);
    result
}

/// The bases before commit `commit`, and the segments that end by it but the last.
fn remove_before(generation: &Generation, commit: u64) -> Result<()> {
    for base in generation.bases()? {
        if base.first < commit {
            fs::remove_file(&base.path)?;
        }
    }
    let segments = generation.segments()?;
    let last = segments.last().map(|segment| segment.path.clone());
    for segment in segments {
        if segment.last <= commit && Some(&segment.path) != last.as_ref() {
            fs::remove_file(&segment.path)?;
        }
    }
    Ok(())
}

/// What SQLite left beside a database it checked.
pub fn remove_journal(path: &Path) {
    for suffix in ["-journal", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        fs::remove_file(name).ok();
    }
}
