//! Every id on the wire.

use std::time::{SystemTime, UNIX_EPOCH};

use ts_rs::TS as _;
use uuid::{NoContext, Timestamp, Uuid};

use crate::newtypes::wire_id;

wire_id! {
    /// An account: the `user_id` of a person in `list_members`.
    UserId
}
wire_id! {
    /// A signed-in browser.
    SessionId
}
wire_id! {
    /// An API token (not its secret).
    ApiTokenId
}
wire_id! {
    /// A workspace.
    WorkspaceId
}
wire_id! {
    /// A group of members, from `list_groups`.
    GroupId
}
wire_id! {
    /// An invite (not its secret).
    InviteId
}
wire_id! {
    /// One line of an audit log.
    AuditEntryId
}
wire_id! {
    /// A rule about a group of the sign-in provider that was set in the browser.
    SsoRuleId
}
wire_id! {
    /// A space, from `list_spaces` or `get_page_tree`.
    SpaceId
}
wire_id! {
    /// From `search_pages` or `get_page_tree`.
    PageId
}
wire_id! {
    /// An access list.
    AccessListId
}

wire_id! {
    /// An entry in the list of what programs changed.
    TokenActivityId
}

wire_id! {
    /// A question before an account is connected (not its secret).
    ConnectionId
}

wire_id! {
    /// A question whether to let the desktop app in (not its secret).
    AppSignInId
}

wire_id! {
    /// A file on a page, from `list_files`.
    FileId
}

wire_id! {
    /// The preview of a link on a page.
    LinkPreviewId
}

wire_id! {
    /// A tag, from `list_tags`.
    TagId
}

wire_id! {
    /// An import of pages from another program.
    ImportId
}

wire_id! {
    /// A connection to a provider of language models.
    AiConnectionId
}

wire_id! {
    /// A conversation of one person with the assistant.
    AiConversationId
}

wire_id! {
    /// One question to the assistant, with its answer.
    AiTurnId
}

wire_id! {
    /// Help with a text that somebody has asked for. The server knows it while somebody waits for it.
    TextHelpId
}

wire_id! {
    /// What came of trying a model for search by meaning. The server knows the last one until it starts anew.
    MeaningTrialId
}

wire_id! {
    /// A version of a page: an `undo_version_id`, or one of `list_versions`.
    VersionId
}

wire_id! {
    /// A public link (not its secret).
    PublicLinkId
}

wire_id! {
    /// A comment thread, from `list_threads`. The words that it is about carry it as a mark.
    ThreadId
}

wire_id! {
    /// One comment of a thread, from `get_thread`. Later ones have greater ids.
    CommentId
}

/// The part of an id that says its millisecond, and one millisecond in it.
const TIME: u128 = 0xFFFF_FFFF_FFFF << 80;
const MILLISECOND: u128 = 1 << 80;

impl CommentId {
    /// The id of a comment that is written at `now` into a thread whose newest comment is `newest`: of that
    /// moment, and greater than `newest` whatever the clock says. If the clock is not past that comment,
    /// because it is behind or the two are of one millisecond, the id is of the millisecond after it.
    ///
    /// `None` only after a comment of the last millisecond that an id can say, in the year 10889.
    #[must_use]
    pub fn after(newest: Option<Self>, now: SystemTime) -> Option<Self> {
        // A clock before 1970 says 1970.
        let since = now.duration_since(UNIX_EPOCH).unwrap_or_default();
        let stamp = Timestamp::from_unix(NoContext, since.as_secs(), since.subsec_nanos());
        let fresh = Uuid::new_v7(stamp);
        let Some(Self(newest)) = newest else {
            return Some(Self(fresh));
        };
        if fresh > newest {
            return Some(Self(fresh));
        }
        let next = (newest.as_u128() & TIME).checked_add(MILLISECOND)?;
        Some(Self(Uuid::from_u128(next | (fresh.as_u128() & !TIME))))
    }
}
wire_id! {
    /// Something that pages can have a value of.
    PropertyId
}

wire_id! {
    /// One of the values that a select can have. A tag is one: an option of the tags of a workspace.
    OptionId
}

/// Every tag is an option. The other way round, only the database knows whether an option is a tag.
impl From<TagId> for OptionId {
    fn from(tag: TagId) -> Self {
        Self(tag.0)
    }
}

wire_id! {
    /// A view of a database.
    ViewId
}

wire_id! {
    /// What a view was when somebody read it: another one after each change of its setup.
    ViewVersion
}

wire_id! {
    /// Something that one person was told in a workspace. Later ones have greater ids.
    NotificationId
}

/// Every id, whether or not a DTO holds one: some appear only in paths.
pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    UserId::export_all(config)?;
    SessionId::export_all(config)?;
    ApiTokenId::export_all(config)?;
    WorkspaceId::export_all(config)?;
    GroupId::export_all(config)?;
    InviteId::export_all(config)?;
    AuditEntryId::export_all(config)?;
    SpaceId::export_all(config)?;
    PageId::export_all(config)?;
    AccessListId::export_all(config)?;
    ConnectionId::export_all(config)?;
    AppSignInId::export_all(config)?;
    FileId::export_all(config)?;
    LinkPreviewId::export_all(config)?;
    TagId::export_all(config)?;
    ImportId::export_all(config)?;
    AiConnectionId::export_all(config)?;
    AiConversationId::export_all(config)?;
    AiTurnId::export_all(config)?;
    TextHelpId::export_all(config)?;
    MeaningTrialId::export_all(config)?;
    PublicLinkId::export_all(config)?;
    ThreadId::export_all(config)?;
    CommentId::export_all(config)?;
    NotificationId::export_all(config)?;
    TokenActivityId::export_all(config)?;
    PropertyId::export_all(config)?;
    OptionId::export_all(config)?;
    ViewId::export_all(config)?;
    ViewVersion::export_all(config)?;
    VersionId::export_all(config)
}

#[cfg(test)]
#[path = "ids_tests.rs"]
mod tests;
