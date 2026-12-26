//! What a change does, as facts. The words for it are somebody else's.

use std::collections::BTreeMap;

use uuid::Uuid;
use zettel_api::{
    AccessLevel, DisplayName, EmailAddress, GroupName, PageTitle, SharingMode, SpaceName,
    WorkspaceName, WorkspaceRole,
};

/// People who can read something.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Readers {
    /// All of them, the caller and the guests included.
    pub people: u32,
    pub guests: u32,
}

impl Readers {
    /// Of people by their id, and whether each is a guest.
    pub(super) fn count<'a>(people: impl IntoIterator<Item = &'a bool>) -> Self {
        let mut readers = Self::default();
        for is_guest in people {
            readers.people = readers.people.saturating_add(1);
            readers.guests = readers.guests.saturating_add(u32::from(*is_guest));
        }
        readers
    }
}

/// What becomes of the people who can read something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub before: Readers,
    pub after: Readers,
    /// Those who read it afterwards, and could not before.
    pub gain: Readers,
    /// Those who could, and cannot any more.
    pub lose: Readers,
}

impl Change {
    pub(super) fn between(before: &People, after: &People) -> Self {
        // Those who are in `these` and not in `those`.
        let missing = |these: &People, those: &People| {
            let only = these.iter().filter(|(id, _)| !those.contains_key(*id));
            Readers::count(only.map(|(_, is_guest)| is_guest))
        };
        Self {
            before: Readers::count(before.values()),
            after: Readers::count(after.values()),
            gain: missing(after, before),
            lose: missing(before, after),
        }
    }
}

/// Everybody who can read something, by id, and whether they are a guest.
pub(super) type People = BTreeMap<Uuid, bool>;

/// Where something is, as far as the caller can see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// `None` if the caller cannot open it.
    pub space: Option<SpaceName>,
    /// Whether something is above the first title: too much to name, or a page that the caller cannot see.
    pub is_cut: bool,
    /// From the top down. None for the top of a space.
    pub titles: Vec<PageTitle>,
}

/// A page or a space, with what goes along with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thing {
    pub place: Place,
    /// How many pages below it this is about as well.
    pub below: u32,
    /// How many of these the caller cannot see.
    pub hidden: u32,
}

/// Somebody that something is shared with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Who {
    /// Every member who is not a guest.
    Everyone,
    /// Everybody chooses their own name, and nobody their address or role.
    Person {
        name: DisplayName,
        email: EmailAddress,
        role: WorkspaceRole,
    },
    Group {
        name: GroupName,
        people: Readers,
    },
}

/// What gets a name, with the one it has had.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Named {
    Workspace(WorkspaceName),
    Group(GroupName),
    NewGroup,
}

/// Somebody who goes into a group, or out of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InGroup {
    pub who: Who,
    pub group: GroupName,
    /// Those in it afterwards.
    pub people: Readers,
    pub opens: Opens,
}

/// How many pages somebody can open more or fewer than before, among those the caller can see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opens {
    pub more: u32,
    pub fewer: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deed {
    /// Text goes to a page or the top of a space, or to its name.
    Write {
        to: Place,
        readers: Readers,
    },
    Copy {
        from: Thing,
        /// Pages below it that stand alone, and are not copied.
        left_out: u32,
        to: Place,
        readers: Readers,
    },
    /// To another place, or to another one among its siblings.
    Move {
        page: Thing,
        to: Place,
        readers: Change,
    },
    /// Out of the trash.
    Restore {
        page: Thing,
        to: Place,
        readers: Change,
    },
    Trash {
        page: Thing,
        readers: Readers,
    },
    DeletePage {
        /// `below` are those that are gone with it.
        page: Thing,
        /// Those below that are kept, because the caller has no full access to them.
        kept: u32,
        readers: Readers,
    },
    /// Somebody can do more or less with a page or a space.
    Share {
        who: Who,
        before: Option<AccessLevel>,
        after: Option<AccessLevel>,
        on: Thing,
        readers: Change,
    },
    /// A page stands alone from now on, or follows what is above it again.
    ChangeList {
        to: SharingMode,
        page: Thing,
        readers: Change,
    },
    NewSpace {
        name: SpaceName,
        everyone: Option<AccessLevel>,
        readers: Readers,
    },
    DeleteSpace {
        name: SpaceName,
        readers: Readers,
    },
    /// These people see the new name.
    Name {
        of: Named,
        seen_by: Readers,
    },
    JoinGroup(InGroup),
    LeaveGroup(InGroup),
    DeleteGroup {
        group: GroupName,
        people: Readers,
        /// How many spaces and pages are shared with it, among those the caller can see.
        shared: u32,
    },
    ChangeRole {
        who: Who,
        to: WorkspaceRole,
        opens: Opens,
    },
}
