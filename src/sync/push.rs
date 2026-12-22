//! The server's push stream (RFC 8620 §7.3), listened to on a thread of its own, which wakes the
//! sync at each change. A stream that ended, went silent, or tells of nothing though it pings
//! is started again; without one the sync looks every `POLL`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::Duration;

use anyhow::Result;
use chrono::Utc;

use super::{Engine, Wake};
use crate::jmap::Client;

/// How long it waits for a wake before looking anyway: with the push stream, and without.
pub(super) const POLL_WITH_PUSH: Duration = Duration::from_secs(5 * 60);
pub(super) const POLL: Duration = Duration::from_secs(30);
/// The push stream's ping, in seconds; a stream silent for three of them is taken for dead.
pub(super) const PING: u32 = 30;
/// How long, in seconds, a change sent from here waits for the push stream to tell of it, as a
/// stream tells of every change, before the stream is taken for deaf: one that only pings, as
/// Fastmail's did for half an hour (2026-12-21), is started again.
pub(super) const ECHO: i64 = 60;

/// The push stream's thread, as the sync sees it.
pub(super) struct Push {
    /// It's still reading the stream.
    pub(super) running: Arc<AtomicBool>,
    /// When it last heard from the server (a ping or a change), in seconds since the epoch.
    pub(super) heard: Arc<AtomicI64>,
    /// When it last told of a change (when it started, before it has), in seconds since the
    /// epoch.
    pub(super) changed: Arc<AtomicI64>,
    /// Set when another stream takes its place: its thread lets it go at its next event.
    pub(super) retired: Arc<AtomicBool>,
}

impl Push {
    /// Whether it's deaf to a change sent from here at `sent`: it hasn't told of one since,
    /// `ECHO` seconds on, though it's running.
    pub(super) fn deaf(&self, sent: Option<i64>, now: i64) -> bool {
        self.running.load(Ordering::Relaxed)
            && sent.is_some_and(|sent| {
                self.changed.load(Ordering::Relaxed) < sent && now - sent >= ECHO
            })
    }

    pub(super) fn should_wait(&self, now: i64) -> bool {
        // A failed stream wakes the sync. Let polling take over before reconnecting.
        let quiet = now - self.heard.load(Ordering::Relaxed);
        if self.running.load(Ordering::Relaxed) {
            quiet < 3 * i64::from(PING)
        } else {
            quiet < POLL.as_secs() as i64
        }
    }
}

impl Engine {
    /// How long it waits for a wake before looking anyway: longer while the push stream is
    /// heard from.
    pub(super) fn poll(&self) -> Duration {
        let pushing = !self.deaf()
            && self.push.as_ref().is_some_and(|push| {
                push.running.load(Ordering::Relaxed)
                    && Utc::now().timestamp() - push.heard.load(Ordering::Relaxed)
                        < 3 * i64::from(PING)
            });
        if pushing { POLL_WITH_PUSH } else { POLL }
    }

    /// Lets go of the change sent from here (`echo`) once the push stream has told of a change
    /// since, or when there's no stream to tell of it.
    pub(super) fn heard_echo(&mut self) {
        let told = match &self.push {
            Some(push) if push.running.load(Ordering::Relaxed) => {
                (self.echo).is_some_and(|sent| push.changed.load(Ordering::Relaxed) >= sent)
            }
            _ => true,
        };
        if told {
            self.echo = None;
        }
    }

    /// Whether the push stream is deaf to what was sent from here (`Push::deaf`).
    pub(super) fn deaf(&self) -> bool {
        let now = Utc::now().timestamp();
        (self.push.as_ref()).is_some_and(|push| push.deaf(self.echo, now))
    }

    /// The push stream, listened to on a thread of its own, started again if it ended or went
    /// quiet.
    pub(super) fn listen(&mut self, client: &Arc<Client>) {
        let now = Utc::now().timestamp();
        if client.session.event_source_url.is_empty() {
            return;
        }
        if let Some(push) = &self.push {
            if push.deaf(self.echo, now) {
                log::warn!(
                    "sync: the push stream told of no change in {ECHO} s, only pinged: \
                     starting it again"
                );
            } else if push.should_wait(now) {
                return;
            }
            // Silent, its thread may still be reading: it's let go too.
            push.retired.store(true, Ordering::Relaxed);
        }
        // What was sent before a new stream is no stream's to tell of: the pass that starts it
        // has asked the server.
        self.echo = None;
        let running = Arc::new(AtomicBool::new(true));
        let heard = Arc::new(AtomicI64::new(now));
        let changed = Arc::new(AtomicI64::new(now));
        let retired = Arc::new(AtomicBool::new(false));
        let wake = self.wake.clone();
        let stop = self.stop.clone();
        let client = client.clone();
        let (thread_running, thread_heard) = (running.clone(), heard.clone());
        let (thread_changed, thread_retired) = (changed.clone(), retired.clone());
        let started = std::thread::Builder::new()
            .name("sync push".into())
            .spawn(move || {
                let result = (|| -> Result<()> {
                    let types = match client.session.contacts_account() {
                        Some(_) => "Email,Mailbox,ContactCard",
                        None => "Email,Mailbox",
                    };
                    let Some(mut events) = client.events(types, PING)? else {
                        return Ok(());
                    };
                    log::info!("sync: listening for the server's changes");
                    while let Some(event) = events.next()? {
                        // Stopped, or another stream took its place: this one goes (within a
                        // ping).
                        if stop.load(Ordering::Relaxed) || thread_retired.load(Ordering::Relaxed) {
                            return Ok(());
                        }
                        let now = Utc::now().timestamp();
                        thread_heard.store(now, Ordering::Relaxed);
                        if let Some(change) = event
                            && change.changed.values().any(|types| {
                                types.contains_key("Email")
                                    || types.contains_key("Mailbox")
                                    || types.contains_key("ContactCard")
                            })
                        {
                            thread_changed.store(now, Ordering::Relaxed);
                            if wake.send(Wake::Server).is_err() {
                                return Ok(());
                            }
                        }
                    }
                    Ok(())
                })();
                if let Err(error) = result {
                    log::warn!("sync: the push stream ended: {error:#}");
                }
                thread_running.store(false, Ordering::Relaxed);
                // Tell the sync, so it starts it again (or looks without it), unless another
                // took its place.
                if !thread_retired.load(Ordering::Relaxed) {
                    wake.send(Wake::Server).ok();
                }
            });
        if started.is_ok() {
            self.push = Some(Push {
                running,
                heard,
                changed,
                retired,
            });
        }
    }
}
