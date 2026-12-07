//! Powering through (P): the inbox's new mail (what its "New" lists: the approved senders' unread
//! mail, and the new senders' mail, read or not), one message at a time. The approved senders'
//! first, oldest first, then straight on to the new senders', oldest first, with nothing between.
//! At the end of everything, it's back to the inbox. Dealing with a message (archiving it, marking
//! it read…) goes on to the next one that's still new; l skips the rest of the thread open, h goes
//! back.
//!
//! The queue is plain data over the `Store`, so it's tested without gpui; `Root` shows its
//! messages.

use anyhow::Result;

use crate::store::{Mailbox, Store};

/// Where powering through is: the message's place among the new ones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PowerProgress {
    pub position: usize,
    pub total: usize,
}

/// Where a step through the queue got to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Another message: the queue's `current` one now.
    Moved,
    /// Past the last one: done.
    End,
    /// Back past the first one: nothing to go back to.
    Start,
}

/// The new messages being powered through, the approved senders' then the new senders', each
/// oldest first, as they were when it started.
#[derive(Debug)]
pub struct PowerQueue {
    queue: Vec<i64>,
    position: usize,
}

impl PowerQueue {
    /// What's new in the inbox, from its first. `None` when nothing is.
    pub fn start(store: &Store) -> Result<Option<Self>> {
        let queue = store.new_in_inbox()?;
        Ok((!queue.is_empty()).then_some(Self { queue, position: 0 }))
    }

    /// The message powering through is at.
    pub fn current(&self) -> i64 {
        self.queue[self.position]
    }

    pub fn progress(&self) -> PowerProgress {
        PowerProgress {
            position: self.position + 1,
            total: self.queue.len(),
        }
    }

    /// On to the next message that's still new in the inbox (dealt with elsewhere meanwhile,
    /// or an approved sender's read along with its thread, one isn't).
    pub fn advance(&mut self, store: &Store) -> Step {
        let next = (self.position + 1..self.queue.len())
            .find(|&index| still_new(store, self.queue[index]));
        self.move_to(next, Step::End)
    }

    /// Past the thread open (`thread`, the messages it shows): forward, to the next message
    /// that's still new; back, to the one before, new or not.
    pub fn skip(&mut self, thread: &[i64], forward: bool, store: &Store) -> Step {
        let elsewhere = |index: usize| !thread.contains(&self.queue[index]);
        let target = if forward {
            (self.position + 1..self.queue.len())
                .find(|&index| elsewhere(index) && still_new(store, self.queue[index]))
        } else {
            (0..self.position).rev().find(|&index| elsewhere(index))
        };
        self.move_to(target, if forward { Step::End } else { Step::Start })
    }

    /// Back to `id`, after its action was undone. False when it isn't in the queue.
    pub fn go_to(&mut self, id: i64) -> bool {
        let position = self.queue.iter().position(|queued| *queued == id);
        self.move_to(position, Step::End) == Step::Moved
    }

    fn move_to(&mut self, position: Option<usize>, otherwise: Step) -> Step {
        match position {
            Some(position) => {
                self.position = position;
                Step::Moved
            }
            None => otherwise,
        }
    }
}

/// Still new in the inbox, in its "New": what powering through goes on to. Unread, or from a
/// new sender, read or not.
fn still_new(store: &Store, id: i64) -> bool {
    matches!(
        store.summary(id),
        Ok(Some(email)) if email.mailbox == Mailbox::Inbox && (!email.seen || !email.sender_approved)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;
    use crate::store::EmailState;

    fn store() -> Store {
        let store = Store::open_in_memory().unwrap();
        sample::seed(&store).unwrap();
        store
    }

    fn read(store: &Store, id: i64) {
        store
            .set_email_state(
                id,
                EmailState {
                    mailbox: Mailbox::Inbox,
                    seen: true,
                },
            )
            .unwrap();
    }

    #[test]
    fn approved_senders_first_then_straight_on_to_new_senders_then_nothing() {
        let store = store();
        let queue = store.new_in_inbox().unwrap();
        let email = |id: i64| store.summary(id).unwrap().unwrap();
        // The approved senders' first, then the new senders', each oldest first.
        let first_new = queue
            .iter()
            .position(|&id| !email(id).sender_approved)
            .unwrap();
        assert!(first_new > 2 && first_new < queue.len());
        assert!(
            queue[first_new..]
                .iter()
                .all(|&id| !email(id).sender_approved)
        );
        let oldest_first = |ids: &[i64]| {
            ids.windows(2)
                .all(|pair| email(pair[0]).received_at <= email(pair[1]).received_at)
        };
        assert!(oldest_first(&queue[..first_new]) && oldest_first(&queue[first_new..]));
        // A new sender's, older than an approved sender's, still comes after it.
        assert!(email(queue[first_new]).received_at < email(queue[first_new - 1]).received_at);

        let mut power = PowerQueue::start(&store).unwrap().unwrap();
        assert_eq!(power.current(), queue[0]);
        let progress = PowerProgress {
            position: 1,
            total: queue.len(),
        };
        assert_eq!(power.progress(), progress);
        // From the approved senders' last, straight on to the new senders' first.
        assert!(power.go_to(queue[first_new - 1]));
        assert_eq!(power.advance(&store), Step::Moved);
        assert_eq!(power.current(), queue[first_new]);
        assert_eq!(power.progress().position, first_new + 1);

        // Read, an approved sender's is nothing new; a new sender's is, until they're approved.
        for &id in &queue {
            read(&store, id);
        }
        let power = PowerQueue::start(&store).unwrap().unwrap();
        assert_eq!(power.current(), queue[first_new]);
        assert_eq!(power.progress().total, queue.len() - first_new);
        assert!(still_new(&store, queue[first_new]));
        for &id in &queue[first_new..] {
            crate::mail::apply(&store, crate::mail::MailAction::ApproveSender, id).unwrap();
        }
        assert!(!still_new(&store, queue[first_new]));
        assert!(PowerQueue::start(&store).unwrap().is_none());
    }

    #[test]
    fn goes_on_to_what_is_still_new_and_then_ends() {
        let store = store();
        let mut power = PowerQueue::start(&store).unwrap().unwrap();
        let queue = power.queue.clone();
        // The second one was read meanwhile: the first goes on to the third.
        read(&store, queue[1]);
        assert_eq!(power.advance(&store), Step::Moved);
        assert_eq!(power.current(), queue[2]);
        assert_eq!(power.progress().position, 3);
        // Nothing new after the last one.
        power.go_to(*queue.last().unwrap());
        assert_eq!(power.advance(&store), Step::End);
        // An undo brings back one dealt with before.
        assert!(power.go_to(queue[1]));
        assert_eq!(power.current(), queue[1]);
        assert!(!power.go_to(i64::MAX));
    }

    #[test]
    fn skipping_passes_the_thread_open() {
        let store = store();
        let mut power = PowerQueue::start(&store).unwrap().unwrap();
        let queue = power.queue.clone();
        // The first two are in the thread open: on to the third.
        assert_eq!(power.skip(&queue[..2], true, &store), Step::Moved);
        assert_eq!(power.current(), queue[2]);
        // Back, past the third's thread, to the second (read or not).
        read(&store, queue[1]);
        assert_eq!(power.skip(&queue[2..3], false, &store), Step::Moved);
        assert_eq!(power.current(), queue[1]);
        // Nothing before the first; nothing new after a thread that has the rest.
        power.go_to(queue[0]);
        assert_eq!(power.skip(&queue[..1], false, &store), Step::Start);
        assert_eq!(power.skip(&queue, true, &store), Step::End);
        assert_eq!(power.current(), queue[0]);
    }
}
