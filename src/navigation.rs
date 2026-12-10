//! Where each mailbox is in the window: a tab on the toolbar (with its digit), a drawer of the
//! inbox's along the bottom of the page, or both (the inbox, whose drawer is Sort through).

use crate::store::Mailbox;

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

    /// ⌥Tab (`forward`) or ⇧⌥Tab from this mailbox: the toolbar's next tab, or the one before,
    /// around, from the tab it's under (a drawer's, the Inbox). The Inbox is Sort through.
    pub fn step_tab(self, forward: bool) -> Mailbox {
        let tabs = Self::TABS;
        let index = tabs
            .iter()
            .position(|tab| *tab == self.toolbar_tab())
            .unwrap_or(0);
        let step = if forward { 1 } else { tabs.len() - 1 };
        tabs[(index + step) % tabs.len()]
    }

    /// The drawers show over its list and its messages: everywhere but the Drafts, whose drafts go
    /// into none (they're sent, or discarded). The Trash is a drawer itself.
    pub fn has_drawers(self) -> bool {
        self != Mailbox::Drafts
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
    fn option_tab_goes_from_tab_to_tab_around() {
        use Mailbox::{Archive, Drafts, Inbox, Junk, Later, News, Sent};
        assert_eq!(Inbox.step_tab(true), Sent);
        assert_eq!(Sent.step_tab(true), News);
        assert_eq!(News.step_tab(true), Drafts);
        assert_eq!(Drafts.step_tab(true), Inbox);
        assert_eq!(Inbox.step_tab(false), Drafts);
        assert_eq!(Sent.step_tab(false), Inbox);
        // From a drawer, from the Inbox tab it's under.
        for drawer in [Archive, Later, Junk] {
            assert_eq!(drawer.toolbar_tab(), Inbox);
            assert_eq!(drawer.step_tab(true), Sent);
            assert_eq!(drawer.step_tab(false), Drafts);
        }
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
    fn the_drawers_show_wherever_mail_can_go_into_one() {
        use Mailbox::*;
        for mailbox in [Inbox, Later, Archive, Sent, News, Junk, Blocked, Trash] {
            assert!(mailbox.has_drawers(), "{mailbox:?}");
        }
        // Not a draft: it's sent or discarded.
        assert!(!Drafts.has_drawers());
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
