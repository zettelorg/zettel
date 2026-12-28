//! What a person was told in a workspace: that somebody mentioned them, answered them, or commented on a page
//! that they made.
//!
//! A notification is stored as ids. What it shows, the title of the page and the comment, is read for its
//! reader when they ask, and only while they can open the page.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::words::words;
use crate::{
    BlockId, Comment, Icon, NamedInComments, NotificationId, PageId, PageTitle, Person, ThreadId,
    Timestamp, WorkspaceId,
};

/// Why somebody was told, as the database has it. In JSON it is the `kind` of [`NotificationAbout`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotificationKind {
    PageMention,
    CommentMention,
    Reply,
    PageComment,
}

words!(NotificationKind {
    PageMention = "page_mention",
    CommentMention = "comment_mention",
    Reply = "reply",
    PageComment = "page_comment",
});

/// Whether its person has seen a notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum NotificationState {
    Unread,
    Read,
}

words!(NotificationState {
    Unread = "unread",
    Read = "read",
});

/// The state that a notification is to have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SetNotificationState {
    pub state: NotificationState,
}

/// Up to which notification everything is read: that one, and every older one. What came after it stays as it
/// is, so nothing that arrives in the meantime is marked unseen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ReadThrough {
    pub through: NotificationId,
}

/// The page that a notification is about, as it is called now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NotifiedPage {
    pub page_id: PageId,
    pub title: PageTitle,
    pub icon: Option<Icon>,
}

/// What happened, with what it shows now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NotificationAbout {
    /// Somebody mentioned the reader in the text of the page.
    PageMention {
        /// The mention in the text.
        mention_id: BlockId,
        /// `null` for somebody who has left the workspace.
        by: Option<Person>,
    },
    /// A comment mentions the reader.
    CommentMention {
        thread_id: ThreadId,
        comment: Comment,
    },
    /// Somebody answered in a thread that the reader wrote in.
    Reply {
        thread_id: ThreadId,
        comment: Comment,
    },
    /// Somebody started a thread on a page that the reader made.
    PageComment {
        thread_id: ThreadId,
        comment: Comment,
    },
}

impl NotificationAbout {
    #[must_use]
    pub const fn kind(&self) -> NotificationKind {
        match self {
            Self::PageMention { .. } => NotificationKind::PageMention,
            Self::CommentMention { .. } => NotificationKind::CommentMention,
            Self::Reply { .. } => NotificationKind::Reply,
            Self::PageComment { .. } => NotificationKind::PageComment,
        }
    }
}

/// One thing that the reader was told. The comment is as it is now: one that was changed shows its new
/// words, and one that was deleted has no notification any more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Notification {
    pub id: NotificationId,
    pub state: NotificationState,
    pub at: Timestamp,
    pub page: NotifiedPage,
    pub about: NotificationAbout,
}

/// Up to 50 notifications of the reader in a workspace, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NotificationList {
    pub notifications: Vec<Notification>,
    /// The last of `notifications` if older ones follow; `null` on the last part.
    pub next: Option<NotificationId>,
    /// Whoever the comments here mention, and the pages that they link to, as for a thread.
    pub named: NamedInComments,
}

impl NotificationList {
    /// The most notifications in one part.
    pub const PART: usize = 50;
}

/// How many notifications somebody has not read, of those about pages that they can open now. Nobody counts
/// past 99.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "count", rename_all = "snake_case")]
pub enum Unread {
    /// As many as it says, from 0 to 99.
    Exactly { unread: u32 },
    /// More than it says, which is 99.
    MoreThan { unread: u32 },
}

impl Unread {
    /// The greatest number that is told.
    pub const MOST: u32 = 99;

    /// How many whoever counts looks for at most: one more than is told, which is enough to say "more".
    pub const LOOKED_FOR: u32 = Self::MOST + 1;

    /// What is told of `found` unread ones, where nobody looked for more than [`Self::LOOKED_FOR`].
    #[must_use]
    pub const fn counted(found: u32) -> Self {
        if found > Self::MOST {
            Self::MoreThan { unread: Self::MOST }
        } else {
            Self::Exactly { unread: found }
        }
    }

    /// Whether there is nothing unread.
    #[must_use]
    pub const fn is_nothing(self) -> bool {
        matches!(self, Self::Exactly { unread: 0 })
    }
}

/// A workspace of the reader in which something is unread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct UnreadWorkspace {
    pub workspace_id: WorkspaceId,
    pub unread: Unread,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    SetNotificationState::export_all(config)?;
    ReadThrough::export_all(config)?;
    NotificationList::export_all(config)?;
    UnreadWorkspace::export_all(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever hears that an inbox changed hears nothing else: no page, no person and no number.
    #[test]
    fn the_event_of_an_inbox_has_no_field() -> Result<(), serde_json::Error> {
        let event = serde_json::to_value(crate::WorkspaceEvent::InboxChanged)?;
        assert_eq!(event, serde_json::json!({ "type": "inbox_changed" }));
        Ok(())
    }

    #[test]
    fn nobody_counts_past_99() {
        assert_eq!(Unread::counted(0), Unread::Exactly { unread: 0 });
        assert!(Unread::counted(0).is_nothing());
        assert_eq!(Unread::counted(99), Unread::Exactly { unread: 99 });
        assert_eq!(Unread::counted(100), Unread::MoreThan { unread: 99 });
        assert!(!Unread::counted(100).is_nothing());
    }
}
