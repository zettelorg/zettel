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
    /// Somebody mentioned the reader in the text of the page. No notification of this kind is made yet: so
    /// far only comments tell somebody.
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

/// Whether a count is the number itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum Counted {
    /// As many as it says.
    Exactly,
    /// More than it says.
    MoreThan,
}

/// How many notifications somebody has not read, of those about pages that they can open now: `exactly` a
/// number from 0 to 99, or `more_than` 99. Nobody counts past 99.
// Only `Unread::counted` makes one, also of what is read from JSON: there is none that says "exactly 5000" or
// "more than 3".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema, TS)]
pub struct Unread {
    count: Counted,
    unread: u32,
}

/// What an [`Unread`] is on the wire, before anybody has looked at it.
#[derive(Deserialize)]
struct UnreadAsWritten {
    count: Counted,
    unread: u32,
}

impl<'de> Deserialize<'de> for Unread {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let UnreadAsWritten { count, unread } = UnreadAsWritten::deserialize(deserializer)?;
        let found = match count {
            Counted::Exactly => unread,
            Counted::MoreThan => unread.saturating_add(1),
        };
        let read = Self::counted(found);
        if read == (Self { count, unread }) {
            Ok(read)
        } else {
            Err(serde::de::Error::custom(
                "an unread count is exactly 0 to 99, or more than 99",
            ))
        }
    }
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
            Self {
                count: Counted::MoreThan,
                unread: Self::MOST,
            }
        } else {
            Self {
                count: Counted::Exactly,
                unread: found,
            }
        }
    }

    /// Whether there is nothing unread.
    #[must_use]
    pub const fn is_nothing(self) -> bool {
        self.unread == 0
    }

    /// Whether the number is the count itself, or the count is more.
    #[must_use]
    pub const fn count(self) -> Counted {
        self.count
    }

    /// The number that is told: the count, or 99 for more.
    #[must_use]
    pub const fn unread(self) -> u32 {
        self.unread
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
    fn nobody_counts_past_99() -> Result<(), serde_json::Error> {
        let told = |found| {
            let unread = Unread::counted(found);
            (unread.count(), unread.unread(), unread.is_nothing())
        };
        assert_eq!(told(0), (Counted::Exactly, 0, true));
        assert_eq!(told(99), (Counted::Exactly, 99, false));
        assert_eq!(told(100), (Counted::MoreThan, 99, false));
        assert_eq!(told(u32::MAX), (Counted::MoreThan, 99, false));
        let written = serde_json::to_value(Unread::counted(100))?;
        assert_eq!(
            written,
            serde_json::json!({ "count": "more_than", "unread": 99 })
        );
        Ok(())
    }

    /// What is read is what `counted` would have made, or it is not read.
    #[test]
    fn an_unread_count_that_cannot_be_is_not_read() -> Result<(), serde_json::Error> {
        let read = |count: &str, unread: u32| {
            let written = serde_json::json!({ "count": count, "unread": unread });
            serde_json::from_value::<Unread>(written)
        };
        assert_eq!(read("exactly", 0)?, Unread::counted(0));
        assert_eq!(read("exactly", 99)?, Unread::counted(99));
        assert_eq!(read("more_than", 99)?, Unread::counted(100));
        for (count, unread) in [
            ("exactly", 100),
            ("exactly", 5000),
            ("more_than", 3),
            ("more_than", 100),
        ] {
            assert!(read(count, unread).is_err(), "{count} {unread}");
        }
        Ok(())
    }
}
