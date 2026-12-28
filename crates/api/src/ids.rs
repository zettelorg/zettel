//! Every id on the wire.

use ts_rs::TS as _;

use crate::newtypes::wire_id;

wire_id! {
    /// An account.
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
    /// A group of members.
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
    /// A space.
    SpaceId
}
wire_id! {
    /// A page.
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
    /// A file on a page.
    FileId
}

wire_id! {
    /// The preview of a link on a page.
    LinkPreviewId
}

wire_id! {
    /// A tag.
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
    /// An older version of a page.
    VersionId
}

wire_id! {
    /// A public link (not its secret).
    PublicLinkId
}

wire_id! {
    /// A comment thread. The words that it is about carry it as a mark.
    ThreadId
}

wire_id! {
    /// One comment of a thread. Later ones have greater ids.
    CommentId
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
    FileId::export_all(config)?;
    LinkPreviewId::export_all(config)?;
    TagId::export_all(config)?;
    ImportId::export_all(config)?;
    AiConnectionId::export_all(config)?;
    AiConversationId::export_all(config)?;
    AiTurnId::export_all(config)?;
    PublicLinkId::export_all(config)?;
    ThreadId::export_all(config)?;
    CommentId::export_all(config)?;
    TokenActivityId::export_all(config)?;
    VersionId::export_all(config)
}
