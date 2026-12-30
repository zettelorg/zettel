//! What a change does, as facts. The words for it are somebody else's.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::num::NonZeroU32;

use uuid::Uuid;
use zettel_api::{
    AccessLevel, DisplayName, EmailAddress, GroupName, PageTitle, SharingMode, SpaceName, TagName,
    ThreadState, Timestamp, WorkspaceName, WorkspaceRole,
};
use zettel_doc::blocks::Extent;

use super::deed_properties::PropertyDeed;
use crate::body::Beginning;

/// People who can read something.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Readers {
    /// All of them, the caller and the guests included.
    pub people: u32,
    pub guests: u32,
    /// Whether a public link shows it, so that anybody who has the address reads it as well.
    pub is_public: bool,
}

impl Readers {
    fn add(&mut self, is_guest: bool) {
        self.people = self.people.saturating_add(1);
        self.guests = self.guests.saturating_add(u32::from(is_guest));
    }

    pub(super) fn of(people: &People) -> Self {
        let mut readers = Self::default();
        for reader in people.values() {
            readers.add(reader.is_guest);
        }
        readers
    }
}

/// Everybody who can read something, by id.
pub(super) type People = BTreeMap<Uuid, Reader>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Reader {
    pub(super) is_guest: bool,
    pub(super) level: AccessLevel,
}

/// What becomes of the people who can read something, before or after.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub before: Readers,
    pub after: Readers,
    /// Those who can do more with it than before, or could not even read it.
    pub more: Shift,
    /// Those who can do less, or nothing any more.
    pub less: Shift,
}

/// People whose level changes, and how many of them have which one afterwards. `None`: no access.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Shift {
    pub who: Readers,
    pub to: BTreeMap<Option<AccessLevel>, u32>,
}

impl Shift {
    fn add(&mut self, is_guest: bool, to: Option<AccessLevel>) {
        self.who.add(is_guest);
        let count = self.to.entry(to).or_default();
        *count = count.saturating_add(1);
    }
}

impl Change {
    pub(super) fn between(before: &People, after: &People) -> Self {
        let mut change = Self {
            before: Readers::of(before),
            after: Readers::of(after),
            more: Shift::default(),
            less: Shift::default(),
        };
        let new = after.iter().filter(|(id, _)| !before.contains_key(*id));
        for (id, reader) in before.iter().chain(new) {
            let level = |people: &People| people.get(id).map(|reader| reader.level);
            let (was, is) = (level(before), level(after));
            match is.cmp(&was) {
                Ordering::Greater => change.more.add(reader.is_guest, is),
                Ordering::Less => change.less.add(reader.is_guest, is),
                Ordering::Equal => {}
            }
        }
        change
    }
}

/// A name in a line. Two that look the same there have to be told apart, or somebody who agrees to a change of
/// the one has also agreed to the same change of the other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label<T> {
    pub name: T,
    pub mark: Option<Mark>,
}

/// What tells something from others that look like it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// The `nth` of `of` that the caller can see in the same place, from the oldest.
    Twin { nth: u32, of: u32, made: Timestamp },
    /// Nobody can say whether there is another one, because what it is in is not named.
    Made(Timestamp),
}

/// Where something is, as far as the caller can see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// `None` if the caller cannot open it.
    pub space: Option<Label<SpaceName>>,
    /// Whether something is above the first title: too much to name, or a page that the caller cannot see.
    pub is_cut: bool,
    /// From the top down. None for the top of a space.
    pub titles: Vec<Label<PageTitle>>,
}

/// A page or a space, with what goes along with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thing {
    pub place: Place,
    /// How many pages below it that the caller can see this is about as well.
    pub below: u32,
    pub hidden: Hidden,
}

/// Whether a change is also about pages that the caller cannot see. How many is said to nobody.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hidden {
    Nothing,
    FromThePerson,
    /// The program may only go into one space, and not to the restricted pages there. The person perhaps can.
    FromTheProgram,
}

/// The pages that have a tag, an option, or a value of a property.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tagged {
    /// How many of them the caller can see, in the trash or not.
    pub seen: u32,
    /// How many of those are in the trash.
    pub trashed: u32,
    pub hidden: Hidden,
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
        name: Label<GroupName>,
        people: Readers,
    },
}

/// What gets a name, with the one it has had.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Named {
    Workspace(WorkspaceName),
    Group(Label<GroupName>),
    NewGroup,
    NewTag,
}

/// What becomes of the name of a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionNaming {
    /// It gets a name, or another one.
    Given,
    /// It loses the one it has, and can be deleted because of its age then.
    TakenAway,
}

/// Somebody who goes into a group, or out of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InGroup {
    pub who: Who,
    pub group: Label<GroupName>,
    /// Those in it afterwards.
    pub people: Readers,
    pub opens: Opens,
}

/// On how many pages somebody can do more or less than before, among those the caller can see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opens {
    /// Pages that they could not open.
    pub new: u32,
    /// Pages that they cannot open any more.
    pub gone: u32,
    /// Pages that they can open as before, and do more with.
    pub more: u32,
    pub less: u32,
}

/// Somebody who was a guest is a member again, and gets their private space back. Whoever else has been let
/// into it meanwhile has to leave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Returned {
    pub from: Readers,
    /// Whether the caller is one of those.
    pub from_the_caller: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deed {
    /// Text goes to a page or the top of a space, or to its name.
    Write {
        to: Place,
        readers: Readers,
    },
    /// This much of the text of a page is changed or goes.
    Rewrite {
        page: Place,
        extent: Extent,
        readers: Readers,
    },
    /// The text of a page becomes what it was then again.
    RestoreText {
        page: Place,
        from: Timestamp,
        extent: Extent,
        readers: Readers,
    },
    /// The version of a page that was kept then gets a name. Without one it can be deleted later.
    NameVersion {
        page: Place,
        at: Timestamp,
        name: VersionNaming,
        /// Those who may edit the page.
        seen_by: Readers,
    },
    /// A page whose text cannot be read any more begins again.
    Recover {
        page: Place,
        with: Beginning,
        readers: Readers,
    },
    /// So many files of a page go to another one as well.
    CopyFiles {
        count: u32,
        from: Place,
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
        /// Those who read a page below it afterwards, and not this one.
        only_below: Readers,
    },
    /// Out of the trash.
    Restore {
        page: Thing,
        to: Place,
        readers: Change,
        only_below: Readers,
    },
    Trash {
        /// At least one. None of them is below another one.
        pages: Vec<Thing>,
        /// Of any of these pages, also of one below that they were given by itself.
        readers: Readers,
    },
    DeletePage {
        /// `below` are those that are gone with it.
        page: Thing,
        /// Whether some below are kept, because the caller has no full access to them. How many is not said:
        /// they may be hidden.
        keeps_some: bool,
        /// Of any page that is gone then.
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
        name: Label<SpaceName>,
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
        group: Label<GroupName>,
        people: Readers,
        /// How many spaces and pages are shared with it, among those the caller can see.
        shared: u32,
    },
    ChangeRole {
        who: Who,
        to: WorkspaceRole,
        opens: Opens,
        returned: Option<Returned>,
    },
    /// The search index of the workspace is made anew. Nobody can do or see more or less.
    RebuildSearch,
    /// These people see the new name.
    RenameTag {
        /// With the name that it has had.
        tag: Label<TagName>,
        seen_by: Readers,
    },
    /// These people see the new colour.
    ColorTag {
        tag: Label<TagName>,
        seen_by: Readers,
    },
    /// Off every page that has it.
    DeleteTag {
        tag: Label<TagName>,
        pages: Tagged,
    },
    TagPage {
        tag: Label<TagName>,
        to: Place,
        readers: Readers,
    },
    UntagPage {
        tag: Label<TagName>,
        from: Place,
        readers: Readers,
    },
    /// Something about the comments of a page. `readers` are those who read them: no visitor of a public link
    /// does, whatever `is_public` says about the page.
    Comments {
        on: Place,
        what: CommentDeed,
        readers: Readers,
    },
    /// Something about a property, the values of pages, or a database.
    Properties(PropertyDeed),
    /// Something about what the caller was told. Nobody else sees it, and it says no word of any comment.
    Inbox(InboxDeed),
}

/// What is done to the notifications of the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboxDeed {
    /// So many are read from now on.
    MarkRead { count: NonZeroU32 },
    /// One is unread again.
    MarkUnread,
    /// What was named is as asked already: nothing changes.
    Nothing,
}

/// What is done to the comments of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentDeed {
    /// The caller says something.
    Write {
        new: NewComment,
        /// How many people are told of it.
        told: u32,
    },
    /// A comment of the caller says something else.
    Change {
        /// How many people are told of it who were not before: those whom it mentions now.
        told: u32,
    },
    /// A thread is resolved, or open again.
    SetThread(ThreadState),
    DeleteComment(Whose),
    /// A thread goes, with so many comments.
    DeleteThread {
        comments: u32,
    },
}

/// What a new comment is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewComment {
    /// The first of a thread about a page.
    Thread,
    /// The first of a thread about words of a page, which get its mark in the text.
    ThreadOnWords(Marked),
    /// An answer in a thread.
    Answer,
}

/// How many words of the text of a page get the mark of a new thread, as the page's room had them when whoever
/// agrees was asked. Which words they are is not said: the line of an approval shows no text of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Marked {
    pub words: u32,
    /// A text without spaces is one word, however long it is.
    pub characters: u32,
}

/// Whose comment it is: never who that is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Whose {
    /// The caller's.
    Own,
    Another,
}
