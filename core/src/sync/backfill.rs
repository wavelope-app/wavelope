//! The rest of the server's mail, brought in behind the sync (`Engine::backfill`): all of it,
//! however much there is, a batch at a time between everything else the sync does, so mail that
//! comes in and what's done here never wait for it.
//!
//! It goes through the server's mail in passes (`Pass`), each newest first, a page of ids at a
//! time (`Email/query` at a position), bringing in whole what isn't here yet: first the front
//! drawers' (`FRONT`: what's looked at first), then all of it, then all of it again as a check.
//! A message deleted on the server during a pass moves those after it up a place, and one can be
//! passed over: so it's checked again until a check finds nothing new. Where it has got to is
//! kept in the database with each page done (`Backfill`, `sync_state`'s `backfill`), so after a
//! quit it goes on from there, and nothing here is asked for twice. What changes on the server
//! meanwhile comes with `Email/changes` as ever (`Engine::pull`), from the state the first sync
//! kept before any of this began.

use std::collections::VecDeque;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Engine, Status};
use crate::jmap::{self, Client, call};
use crate::store::{JmapEmailId, Mailbox, Store};

/// How many ids a page of the server's mail lists (a server may give fewer).
pub(super) const PAGE: usize = 500;

/// Where it's kept in `sync_state`.
const KEY: &str = "backfill";

/// The drawers whose mail comes first: the inbox, Get back to, the latest news, Read later, and
/// the drafts.
const FRONT: [Mailbox; 5] = [
    Mailbox::Inbox,
    Mailbox::Later,
    Mailbox::News,
    Mailbox::ReadLater,
    Mailbox::Drafts,
];

/// Which of the server's mail a pass goes through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Pass {
    /// The front drawers' (`FRONT`).
    Front,
    /// All of it.
    All,
    /// All of it again: whether any was passed over.
    Check,
}

/// How far bringing in the server's mail has got.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Backfill {
    pub pass: Pass,
    /// How many of the pass's messages, newest first, are gone through.
    pub position: usize,
    /// Whether the pass has brought any in (then all of it is checked after).
    #[serde(default)]
    pub found: bool,
    /// How many messages the server has, as it last said.
    #[serde(default)]
    pub total: Option<usize>,
    /// All of it is here.
    #[serde(default)]
    pub done: bool,
}

/// Whether the account's mail is still coming in, or being checked, as the database has it
/// (nothing kept yet: it hasn't started).
pub(super) fn bringing_in(store: &Store) -> Result<bool> {
    let Some(kept) = store.sync_value(KEY)? else {
        return Ok(true);
    };
    Ok(serde_json::from_str::<Backfill>(&kept)
        .ok()
        .is_none_or(|progress| !progress.done))
}

impl Backfill {
    /// Before any of it: the first pass, from its newest message.
    pub fn start(total: Option<usize>) -> Self {
        Backfill {
            pass: Pass::Front,
            position: 0,
            found: false,
            total,
            done: false,
        }
    }

    /// As the database has it. One that has none begins: a new account's, or one synced before
    /// all of the mail was brought in (its newest 1,000 messages then). What can't be read
    /// begins again too, and is kept so (what's here is passed by, not asked for again).
    pub fn read(store: &Store) -> Result<Self> {
        let Some(kept) = store.sync_value(KEY)? else {
            return Ok(Self::start(None));
        };
        match serde_json::from_str(&kept) {
            Ok(progress) => Ok(progress),
            Err(error) => {
                log::warn!("sync: how far the mail had come in can't be read ({error}): again");
                let again = Self::start(None);
                again.save(store)?;
                Ok(again)
            }
        }
    }

    pub fn save(&self, store: &Store) -> Result<()> {
        store.set_sync_value(KEY, &serde_json::to_string(self)?)
    }

    /// The pass is over, its last page empty: on to the next, from its newest message. All of it
    /// is checked after a pass that brought something in, and it's done after one that didn't.
    pub fn pass_done(&mut self) {
        let next = match self.pass {
            Pass::Front => Some(Pass::All),
            Pass::All | Pass::Check if self.found => Some(Pass::Check),
            Pass::All | Pass::Check => None,
        };
        self.position = 0;
        self.found = false;
        match next {
            Some(pass) => self.pass = pass,
            None => self.done = true,
        }
    }
}

/// A page of a pass, as the server listed it.
pub(super) struct Page {
    /// How many ids it has.
    listed: usize,
    /// Those not here yet, newest first.
    missing: VecDeque<String>,
}

impl Engine {
    /// How far bringing in the server's mail has got, while there's more of it to bring in or
    /// check. None once it's all here, or before the first sync has kept its state.
    pub(super) fn backfilling(&self) -> Result<Option<Backfill>> {
        let store = self.store();
        if store.sync_value("email_state")?.is_none() {
            return Ok(None);
        }
        let progress = Backfill::read(store)?;
        Ok((!progress.done).then_some(progress))
    }

    /// What Settings says while the server's mail comes in: none once it's all here.
    pub(super) fn bringing_in(&self) -> Option<Status> {
        let progress = self.backfilling().ok().flatten()?;
        Some(Status::BringingIn {
            here: self.store().server_messages().unwrap_or_default(),
            total: progress.total,
            checking: progress.pass == Pass::Check,
        })
    }

    /// One step of bringing in the server's mail: the next batch of the page it's on that isn't
    /// here yet (the page listed first, if it isn't in memory), or, that page done, how far it
    /// has got kept. Short, so what's done here and what the server pushes come between steps.
    pub(super) fn backfill(&mut self) -> Result<()> {
        let client = self.connect()?;
        if self.mailboxes.is_empty() {
            self.refresh_mailboxes(&client)?;
        }
        let Some(mut progress) = self.backfilling()? else {
            return Ok(());
        };
        let page = match self.page.take() {
            Some(page) => Some(page),
            None => self.list_page(&client, &mut progress)?,
        };
        // None: the pass was over, and the next step begins the next.
        let Some(mut page) = page else {
            return Ok(());
        };
        let batch = self.batch.min(client.max_get()).min(page.missing.len());
        let ids: Vec<String> = page.missing.drain(..batch).collect();
        if !ids.is_empty() && self.bring_in(&client, &ids, &[])? > 0 && !progress.found {
            // Kept at once: a quit before the page is done mustn't forget there's a check due.
            progress.found = true;
            progress.save(self.store())?;
        }
        if page.missing.is_empty() {
            progress.position += page.listed;
            progress.save(self.store())?;
        } else {
            self.page = Some(page);
        }
        Ok(())
    }

    /// The page of its pass that `progress` is at, as the server lists it now. None at the end
    /// of the pass (an empty page), `progress` on to the next pass then, and kept.
    fn list_page(&mut self, client: &Client, progress: &mut Backfill) -> Result<Option<Page>> {
        self.go_on()?;
        let filter = match progress.pass {
            Pass::Front => self.front_filter(),
            Pass::All | Pass::Check => self.mail_filter(),
        };
        if progress.pass == Pass::Front && filter.is_none() {
            // A server with none of them.
            self.pass_done(progress)?;
            return Ok(None);
        }
        let mut arguments = json!({
            "accountId": client.account,
            "sort": [{"property": "receivedAt", "isAscending": false}],
            "position": progress.position,
            "limit": self.listing,
            "calculateTotal": progress.pass != Pass::Front,
        });
        if let Some(filter) = filter {
            arguments["filter"] = filter;
        }
        let responses = client.request(vec![call("Email/query", arguments, "q")])?;
        let queried: jmap::Queried = responses.get("q")?;
        // How much the server has now, kept at once for Settings to go by.
        if progress.pass != Pass::Front
            && queried.total.is_some()
            && queried.total != progress.total
        {
            progress.total = queried.total;
            progress.save(self.store())?;
        }
        if queried.ids.is_empty() {
            self.pass_done(progress)?;
            return Ok(None);
        }
        let store = self.store();
        let mut missing = VecDeque::new();
        for id in &queried.ids {
            let Ok(jmap_id) = id.parse::<JmapEmailId>() else {
                continue;
            };
            if store.email_by_jmap_id(&jmap_id)?.is_none() {
                missing.push_back(id.clone());
            }
        }
        log::debug!(
            "sync: {} of the server's messages from {} on, {} of them not here",
            queried.ids.len(),
            progress.position,
            missing.len()
        );
        Ok(Some(Page {
            listed: queried.ids.len(),
            missing,
        }))
    }

    /// The pass `progress` is in is over: the next one, or none, kept and said.
    fn pass_done(&mut self, progress: &mut Backfill) -> Result<()> {
        let (pass, found) = (progress.pass, progress.found);
        progress.pass_done();
        progress.save(self.store())?;
        if progress.done {
            let here = self.store().server_messages()?;
            log::info!("sync: all of the server's mail is here ({here} messages)");
            return Ok(());
        }
        match pass {
            Pass::Front => log::info!("sync: the front drawers' mail is here: now the rest"),
            Pass::All => log::info!("sync: the rest of the mail is here: checking it all is"),
            Pass::Check if found => log::info!("sync: the check found more: checking again"),
            Pass::Check => {}
        }
        Ok(())
    }

    /// The front drawers' mail, as `Email/query` filters it: in any of those the server has.
    pub(super) fn front_filter(&self) -> Option<Value> {
        let mut conditions: Vec<Value> = (FRONT.iter())
            .filter_map(|mailbox| self.ours.get(mailbox))
            .map(|id| json!({"inMailbox": id}))
            .collect();
        match conditions.len() {
            0 => None,
            1 => conditions.pop(),
            _ => Some(json!({"operator": "OR", "conditions": conditions})),
        }
    }
}
