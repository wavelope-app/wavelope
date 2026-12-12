//! Where each mailbox is in the window: a tab on the toolbar (with its digit), a drawer of the
//! inbox's along the bottom of the page, or both (the inbox, whose drawer is Sort through). The
//! toolbar's last tab is no mailbox's: Contacts (`Tab`).

use crate::store::Mailbox;

/// A tab on the toolbar: a mailbox's (`Mailbox::TABS`), or Contacts, the last. `1`…`5` show them
/// (`keys::DIGITS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Mailbox(Mailbox),
    Contacts,
}

impl Tab {
    /// The toolbar's tabs, in their order: the mailboxes', then Contacts.
    pub const ALL: [Tab; Mailbox::TABS.len() + 1] = [
        Tab::Mailbox(Mailbox::TABS[0]),
        Tab::Mailbox(Mailbox::TABS[1]),
        Tab::Mailbox(Mailbox::TABS[2]),
        Tab::Mailbox(Mailbox::TABS[3]),
        Tab::Contacts,
    ];

    /// The tab a mailbox shows under: the inbox's drawers, under the Inbox tab.
    pub fn of(mailbox: Mailbox) -> Tab {
        Tab::Mailbox(mailbox.toolbar_tab())
    }

    /// The tab digit `digit` (1 to 5) shows.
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
            Tab::Mailbox(mailbox) => mailbox.name(),
            Tab::Contacts => "Contacts",
        }
    }

    /// As the log has it: `showed tab CODE`, `tab CODE at X,Y`.
    pub fn code(self) -> &'static str {
        match self {
            Tab::Mailbox(mailbox) => mailbox.code(),
            Tab::Contacts => "contacts",
        }
    }
}

impl Mailbox {
    /// The tabs on the toolbar, Drafts last; `1`…`4` show them (`keys::DIGITS`). The archive, Get
    /// back to, Spam, Blocked and the Trash are drawers of the inbox's (`DRAWERS`).
    pub const TABS: [Mailbox; 4] = [
        Mailbox::Inbox,
        Mailbox::Sent,
        Mailbox::News,
        Mailbox::Drafts,
    ];
    /// The inbox's drawers, along the bottom of its page, as their keys are along the keyboard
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

    /// One of the inbox's drawers (`DRAWERS`).
    pub fn is_drawer(self) -> bool {
        Self::DRAWERS.contains(&self)
    }

    /// The toolbar's tab it shows under: the inbox's drawers, under the Inbox tab.
    pub fn toolbar_tab(self) -> Mailbox {
        if self.is_drawer() {
            Mailbox::Inbox
        } else {
            self
        }
    }

    /// Its drawer has its name on it: the archive, Sort through and Get back to. Spam, Blocked
    /// and the Trash have only an icon.
    pub fn named_drawer(self) -> bool {
        matches!(self, Mailbox::Archive | Mailbox::Inbox | Mailbox::Later)
    }

    /// Tab (`forward`) or ⇧Tab from this mailbox: the next drawer, or the one before, around;
    /// from anywhere else, Sort through, the inbox itself.
    pub fn step_drawer(self, forward: bool) -> Mailbox {
        let drawers = Self::DRAWERS;
        let Some(index) = drawers.iter().position(|drawer| *drawer == self) else {
            return Mailbox::Inbox;
        };
        let step = if forward { 1 } else { drawers.len() - 1 };
        drawers[(index + step) % drawers.len()]
    }

    /// Its drawer says how many messages it holds (a check when it's empty): Sort through and
    /// Get back to, which are emptied. Not the archive, which only fills up.
    pub fn counted(self) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_and_shift_tab_go_from_drawer_to_drawer_around() {
        use Mailbox::{Archive, Blocked, Inbox, Junk, Later, Trash};
        assert_eq!(Archive.step_drawer(true), Inbox);
        assert_eq!(Inbox.step_drawer(true), Later);
        assert_eq!(Later.step_drawer(true), Junk);
        assert_eq!(Junk.step_drawer(true), Blocked);
        assert_eq!(Blocked.step_drawer(true), Trash);
        assert_eq!(Trash.step_drawer(true), Archive);
        assert_eq!(Archive.step_drawer(false), Trash);
        assert_eq!(Inbox.step_drawer(false), Archive);
        assert_eq!(Junk.step_drawer(false), Later);
        // From another tab, either way to Sort through.
        for mailbox in [Mailbox::Sent, Mailbox::News, Mailbox::Drafts] {
            assert_eq!(mailbox.step_drawer(true), Inbox);
            assert_eq!(mailbox.step_drawer(false), Inbox);
        }
    }

    #[test]
    fn option_tab_goes_from_tab_to_tab_around_contacts_last() {
        use Mailbox::{Archive, Drafts, Inbox, Junk, Later, News, Sent};
        let tab = |mailbox| Tab::Mailbox(mailbox);
        assert_eq!(tab(Inbox).step(true), tab(Sent));
        assert_eq!(tab(Sent).step(true), tab(News));
        assert_eq!(tab(News).step(true), tab(Drafts));
        assert_eq!(tab(Drafts).step(true), Tab::Contacts);
        assert_eq!(Tab::Contacts.step(true), tab(Inbox));
        assert_eq!(tab(Inbox).step(false), Tab::Contacts);
        assert_eq!(Tab::Contacts.step(false), tab(Drafts));
        assert_eq!(tab(Sent).step(false), tab(Inbox));
        // From a drawer, from the Inbox tab it's under.
        for drawer in [Archive, Later, Junk] {
            assert_eq!(Tab::of(drawer), tab(Inbox));
            assert_eq!(Tab::of(drawer).step(true), tab(Sent));
        }
        // The digits: 1 to 4 the mailboxes', 5 Contacts.
        let numbered: Vec<_> = (0..=6).map(Tab::numbered).collect();
        assert_eq!(
            numbered,
            [
                None,
                Some(tab(Inbox)),
                Some(tab(Sent)),
                Some(tab(News)),
                Some(tab(Drafts)),
                Some(Tab::Contacts),
                None
            ]
        );
    }

    #[test]
    fn the_archive_drawer_has_no_count() {
        let counted: Vec<_> = Mailbox::DRAWERS
            .into_iter()
            .filter(|mailbox| mailbox.counted())
            .collect();
        assert_eq!(counted, [Mailbox::Inbox, Mailbox::Later]);
    }

    #[test]
    fn every_mailbox_is_a_tab_or_a_drawer() {
        use Mailbox::*;
        // Spam, Blocked and the Trash are drawers, with an icon for a name; not tabs.
        let named: Vec<_> = Mailbox::DRAWERS
            .into_iter()
            .filter(|mailbox| mailbox.named_drawer())
            .collect();
        assert_eq!(named, [Archive, Inbox, Later]);
        for mailbox in [Junk, Blocked, Trash] {
            assert!(mailbox.is_drawer() && !Mailbox::TABS.contains(&mailbox));
            assert!(!mailbox.counted());
        }
        // Every mailbox is a tab or a drawer (the inbox both, Sort through under its tab), Drafts
        // the last tab.
        for mailbox in Mailbox::ALL {
            let tab = Mailbox::TABS.contains(&mailbox);
            assert!(tab || mailbox.is_drawer(), "{mailbox:?}");
            assert!(
                !(tab && mailbox.is_drawer()) || mailbox == Inbox,
                "{mailbox:?}"
            );
        }
        assert_eq!(Mailbox::TABS.last(), Some(&Drafts));
    }
}
