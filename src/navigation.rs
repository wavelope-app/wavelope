//! Where each mailbox is in the window: a drawer along the bottom of a tab's pages, or a tab of
//! its own. The toolbar's tabs are the Inbox, whose drawers are the archive, Sort through (the
//! inbox itself), Get back to, Spam, Blocked and the Trash; Writings, whose drawers are Sent and
//! Drafts; News, with none; and Contacts, no mailbox's, whose drawers are its groups: the
//! approved, the new senders and the blocked (`ContactStatus::DRAWERS`).

use crate::store::{ContactStatus, Mailbox};

/// A drawer along the bottom of a tab's pages: a mailbox's, or one of Contacts' groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Drawer {
    Mail(Mailbox),
    Contacts(ContactStatus),
}

impl Drawer {
    /// As the log has it: `drawer CODE at X,Y`.
    pub fn code(self) -> &'static str {
        match self {
            Drawer::Mail(mailbox) => mailbox.code(),
            Drawer::Contacts(group) => group.code(),
        }
    }

    /// It says how many it holds (`Mailbox::counted`; every one of Contacts' groups).
    pub fn counted(self) -> bool {
        match self {
            Drawer::Mail(mailbox) => mailbox.counted(),
            Drawer::Contacts(_) => true,
        }
    }

    /// What it says it holds, holding `count`: nothing if it isn't counted; empty, Sort
    /// through's and Get back to's check (`Mailbox::checked_when_empty`); otherwise how many, 0
    /// too (an empty Drafts, an empty group of contacts).
    pub fn tally(self, count: usize) -> Option<Tally> {
        let checked = matches!(self, Drawer::Mail(mailbox) if mailbox.checked_when_empty());
        match count {
            _ if !self.counted() => None,
            0 if checked => Some(Tally::Check),
            count => Some(Tally::Count(count)),
        }
    }

    /// Every tab's drawers, in the tabs' order, and each's.
    pub fn all() -> impl Iterator<Item = Drawer> {
        Tab::ALL.into_iter().flat_map(Tab::drawer_row)
    }
}

/// What a drawer says it holds (`Drawer::tally`): a check, done with, or how many.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tally {
    Check,
    Count(usize),
}

/// A tab on the toolbar. `⌘1`…`⌘4` show them (`keys::DIGITS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Inbox,
    /// Sent and Drafts, drawers along the bottom of its pages, and a message being written on a
    /// page of its own.
    Writings,
    News,
    Contacts,
}

impl Tab {
    /// The toolbar's tabs, in their order.
    pub const ALL: [Tab; 4] = [Tab::Inbox, Tab::Writings, Tab::News, Tab::Contacts];

    /// The tab a mailbox shows under: the inbox's drawers under the Inbox, Sent and Drafts under
    /// Writings.
    pub fn of(mailbox: Mailbox) -> Tab {
        match mailbox {
            Mailbox::Sent | Mailbox::Drafts => Tab::Writings,
            Mailbox::News => Tab::News,
            _ => Tab::Inbox,
        }
    }

    /// The mailbox it opens on: Sort through, Sent, News. Contacts is no mailbox's.
    pub fn mailbox(self) -> Option<Mailbox> {
        match self {
            Tab::Inbox => Some(Mailbox::Inbox),
            Tab::Writings => Some(Mailbox::Sent),
            Tab::News => Some(Mailbox::News),
            Tab::Contacts => None,
        }
    }

    /// The mailboxes' drawers along the bottom of its pages, in their order. News has none, and
    /// Contacts' are its groups (`drawer_row`).
    pub fn drawers(self) -> &'static [Mailbox] {
        match self {
            Tab::Inbox => &Mailbox::DRAWERS,
            Tab::Writings => &Mailbox::WRITINGS,
            Tab::News | Tab::Contacts => &[],
        }
    }

    /// Every drawer along the bottom of its pages, in their order: its mailboxes', or Contacts'
    /// groups.
    pub fn drawer_row(self) -> Vec<Drawer> {
        match self {
            Tab::Contacts => ContactStatus::DRAWERS.map(Drawer::Contacts).to_vec(),
            tab => tab.drawers().iter().copied().map(Drawer::Mail).collect(),
        }
    }

    /// The tab digit `digit` (1 to 4) shows.
    pub fn numbered(digit: u32) -> Option<Tab> {
        let index = usize::try_from(digit).ok()?.checked_sub(1)?;
        Self::ALL.get(index).copied()
    }

    /// ⌥Tab (`forward`) or ⇧⌥Tab from this tab: the next, or the one before, around.
    pub fn step(self, forward: bool) -> Tab {
        let tabs = Self::ALL;
        let index = tabs.iter().position(|tab| *tab == self).unwrap_or(0);
        let step = if forward { 1 } else { tabs.len() - 1 };
        tabs[(index + step) % tabs.len()]
    }

    pub fn name(self) -> &'static str {
        match self {
            Tab::Inbox => "Inbox",
            Tab::Writings => "Writings",
            Tab::News => "News",
            Tab::Contacts => "Contacts",
        }
    }

    /// As the log has it: `tab CODE at X,Y`.
    pub fn code(self) -> &'static str {
        match self {
            Tab::Inbox => "inbox",
            Tab::Writings => "writings",
            Tab::News => "news",
            Tab::Contacts => "contacts",
        }
    }
}

impl Mailbox {
    /// The inbox's drawers, along the bottom of its pages, as their keys are along the keyboard
    /// (`a`, `s`, `d`): the archive, Sort through (the inbox itself) and Get back to, by name;
    /// then Spam, Blocked and the Trash, each an icon.
    pub const DRAWERS: [Mailbox; 6] = [
        Mailbox::Archive,
        Mailbox::Inbox,
        Mailbox::Later,
        Mailbox::Junk,
        Mailbox::Blocked,
        Mailbox::Trash,
    ];
    /// Writings' drawers: what I've sent, and what I'm writing still.
    pub const WRITINGS: [Mailbox; 2] = [Mailbox::Sent, Mailbox::Drafts];

    /// Its drawer has its name on it: all but Spam, Blocked and the Trash, which have only an
    /// icon.
    pub fn named_drawer(self) -> bool {
        !matches!(self, Mailbox::Junk | Mailbox::Blocked | Mailbox::Trash)
    }

    /// Tab (`forward`) or ⇧Tab from this mailbox: the next drawer of its tab's, or the one
    /// before, around. Stay put on a tab without drawers.
    pub fn step_drawer(self, forward: bool) -> Mailbox {
        let drawers = Tab::of(self).drawers();
        let Some(index) = drawers.iter().position(|drawer| *drawer == self) else {
            return self;
        };
        let step = if forward { 1 } else { drawers.len() - 1 };
        drawers[(index + step) % drawers.len()]
    }

    /// Its drawer says how many it holds: Sort through and Get back to, which are emptied, and
    /// Drafts, what's still being written. Not the archive, which only fills up, nor Sent.
    pub fn counted(self) -> bool {
        matches!(self, Mailbox::Inbox | Mailbox::Later | Mailbox::Drafts)
    }

    /// Empty, its drawer has a green check, and loses its color (`Theme::drawer_holding`): Sort
    /// through and Get back to, done with. Drafts empty says 0.
    pub fn checked_when_empty(self) -> bool {
        matches!(self, Mailbox::Inbox | Mailbox::Later)
    }

    /// The name on its drawer, and over its list: the inbox's is Sort through.
    pub fn drawer_name(self) -> &'static str {
        match self {
            Mailbox::Inbox => "Sort through",
            mailbox => mailbox.name(),
        }
    }
}

impl ContactStatus {
    /// Contacts' drawers, its groups: who's approved, who's written but isn't yet (nothing remote
    /// of theirs loads), who's blocked.
    pub const DRAWERS: [ContactStatus; 3] = [
        ContactStatus::Known,
        ContactStatus::New,
        ContactStatus::Blocked,
    ];

    /// The name on its drawer, and over its list.
    pub fn drawer_name(self) -> &'static str {
        match self {
            ContactStatus::Known => "Approved",
            ContactStatus::New => "New senders",
            ContactStatus::Blocked => "Blocked",
        }
    }

    /// As the log has it (`drawer CODE at X,Y`, `title CODE at X,Y`): not the Inbox's Blocked's.
    pub fn code(self) -> &'static str {
        match self {
            ContactStatus::Known => "approved",
            ContactStatus::New => "new senders",
            ContactStatus::Blocked => "blocked senders",
        }
    }

    /// Tab (`forward`) or ⇧Tab from this group: the next of Contacts' drawers, or the one before,
    /// around.
    pub fn step_drawer(self, forward: bool) -> ContactStatus {
        let groups = Self::DRAWERS;
        let index = groups.iter().position(|group| *group == self).unwrap_or(0);
        let step = if forward { 1 } else { groups.len() - 1 };
        groups[(index + step) % groups.len()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_and_shift_tab_go_from_drawer_to_drawer_of_the_tab_s_around() {
        use Mailbox::{Archive, Blocked, Drafts, Inbox, Junk, Later, Sent, Trash};
        assert_eq!(Archive.step_drawer(true), Inbox);
        assert_eq!(Inbox.step_drawer(true), Later);
        assert_eq!(Later.step_drawer(true), Junk);
        assert_eq!(Junk.step_drawer(true), Blocked);
        assert_eq!(Blocked.step_drawer(true), Trash);
        assert_eq!(Trash.step_drawer(true), Archive);
        assert_eq!(Archive.step_drawer(false), Trash);
        assert_eq!(Inbox.step_drawer(false), Archive);
        assert_eq!(Junk.step_drawer(false), Later);
        // Writings': Sent and Drafts, around.
        assert_eq!(Sent.step_drawer(true), Drafts);
        assert_eq!(Drafts.step_drawer(true), Sent);
        assert_eq!(Sent.step_drawer(false), Drafts);
        // No drawers in News.
        assert_eq!(Mailbox::News.step_drawer(true), Mailbox::News);
        assert_eq!(Mailbox::News.step_drawer(false), Mailbox::News);
    }

    #[test]
    fn a_drawer_says_how_many_it_holds_0_too_but_sort_through_and_get_back_to_empty_a_check() {
        use Mailbox::{Archive, Drafts, Inbox, Later, Sent};
        for mailbox in [Inbox, Later] {
            assert_eq!(Drawer::Mail(mailbox).tally(0), Some(Tally::Check));
            assert_eq!(Drawer::Mail(mailbox).tally(3), Some(Tally::Count(3)));
        }
        assert_eq!(Drawer::Mail(Drafts).tally(0), Some(Tally::Count(0)));
        assert_eq!(Drawer::Mail(Drafts).tally(2), Some(Tally::Count(2)));
        for group in ContactStatus::DRAWERS {
            assert_eq!(Drawer::Contacts(group).tally(0), Some(Tally::Count(0)));
        }
        // Not counted: the archive only fills up, Sent too.
        for mailbox in [Archive, Sent] {
            assert_eq!(Drawer::Mail(mailbox).tally(0), None);
            assert_eq!(Drawer::Mail(mailbox).tally(7), None);
        }
    }

    #[test]
    fn option_tab_goes_from_tab_to_tab_around_contacts_last() {
        use Mailbox::{Archive, Drafts, Junk, Later, Sent};
        assert_eq!(Tab::Inbox.step(true), Tab::Writings);
        assert_eq!(Tab::Writings.step(true), Tab::News);
        assert_eq!(Tab::News.step(true), Tab::Contacts);
        assert_eq!(Tab::Contacts.step(true), Tab::Inbox);
        assert_eq!(Tab::Inbox.step(false), Tab::Contacts);
        assert_eq!(Tab::Contacts.step(false), Tab::News);
        assert_eq!(Tab::Writings.step(false), Tab::Inbox);
        // From a drawer, from the tab it's under.
        for drawer in [Archive, Later, Junk] {
            assert_eq!(Tab::of(drawer), Tab::Inbox);
        }
        assert_eq!(Tab::of(Sent), Tab::Writings);
        assert_eq!(Tab::of(Drafts), Tab::Writings);
        // The digits: 1 to 4.
        let numbered: Vec<_> = (0..=5).map(Tab::numbered).collect();
        assert_eq!(
            numbered,
            [
                None,
                Some(Tab::Inbox),
                Some(Tab::Writings),
                Some(Tab::News),
                Some(Tab::Contacts),
                None
            ]
        );
        // Each opens on its first list: Sort through, Sent, News.
        let opens: Vec<_> = Tab::ALL.into_iter().map(Tab::mailbox).collect();
        assert_eq!(
            opens,
            [Some(Mailbox::Inbox), Some(Sent), Some(Mailbox::News), None]
        );
    }

    #[test]
    fn sort_through_get_back_to_and_drafts_have_counts() {
        let counted: Vec<_> = (Mailbox::ALL.into_iter())
            .filter(|mailbox| mailbox.counted())
            .collect();
        assert_eq!(counted, [Mailbox::Inbox, Mailbox::Drafts, Mailbox::Later]);
        // Only those emptied get a check.
        let checked: Vec<_> = (Mailbox::ALL.into_iter())
            .filter(|mailbox| mailbox.checked_when_empty())
            .collect();
        assert_eq!(checked, [Mailbox::Inbox, Mailbox::Later]);
    }

    #[test]
    fn every_mailbox_is_a_tab_s_drawer_but_news() {
        use Mailbox::*;
        // Spam, Blocked and the Trash have an icon for a name.
        let named: Vec<_> = Mailbox::DRAWERS
            .into_iter()
            .filter(|mailbox| mailbox.named_drawer())
            .collect();
        assert_eq!(named, [Archive, Inbox, Later]);
        assert!(Sent.named_drawer() && Drafts.named_drawer());
        for mailbox in Mailbox::ALL {
            let tab = Tab::of(mailbox);
            let drawer = tab.drawers().contains(&mailbox);
            assert_eq!(drawer, mailbox != News, "{mailbox:?}");
            // Each tab opens on a mailbox under it.
            if let Some(opens) = tab.mailbox() {
                assert_eq!(Tab::of(opens), tab);
            }
        }
        assert_eq!(Tab::Writings.drawers(), [Sent, Drafts]);
        assert!(Tab::News.drawers().is_empty());
    }

    #[test]
    fn contacts_drawers_are_its_groups_tab_going_through_them_around() {
        use ContactStatus::{Blocked, Known, New};
        assert_eq!(
            Tab::Contacts.drawer_row(),
            [Known, New, Blocked].map(Drawer::Contacts)
        );
        let names = ContactStatus::DRAWERS.map(ContactStatus::drawer_name);
        assert_eq!(names, ["Approved", "New senders", "Blocked"]);
        // Its codes are none of a mailbox's: the log tells their drawers apart.
        for group in ContactStatus::DRAWERS {
            let code = Drawer::Contacts(group).code();
            assert!(Mailbox::ALL.iter().all(|mailbox| mailbox.code() != code));
        }
        assert_eq!(Known.step_drawer(true), New);
        assert_eq!(New.step_drawer(true), Blocked);
        assert_eq!(Blocked.step_drawer(true), Known);
        assert_eq!(Known.step_drawer(false), Blocked);
        // The others' row: their mailboxes.
        assert_eq!(
            Tab::Writings.drawer_row(),
            [Mailbox::Sent, Mailbox::Drafts].map(Drawer::Mail)
        );
        assert!(Tab::News.drawer_row().is_empty());
    }
}
