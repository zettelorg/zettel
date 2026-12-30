//! What makes a change happen once, however often the request for it arrives.
//!
//! Whoever asks for a change can give it a key, in the header [`CHANGE_KEY`]. A browser sends a request again
//! by itself when a connection that it had kept ends before the answer, and so does many a proxy. The server
//! does a change with a key once, and answers the second request with
//! [`already_done`](crate::ApiErrorCode::AlreadyDone).

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::newtypes::wire_id;
use crate::{
    AiConnectionId, AiConversationId, ApiTokenId, CommentId, FileId, GroupId, ImportId, InviteId,
    OptionId, PageId, PropertyId, PublicLinkId, SpaceId, TagId, ThreadId, ViewId, WorkspaceId,
};

/// The header with the [`ChangeKey`] of a request.
pub const CHANGE_KEY: &str = "Change-Key";

wire_id! {
    /// Tells one change from all others of its account: a new random UUID for each, and the same one when the
    /// same request is sent again.
    ChangeKey
}

macro_rules! made {
    ($($(#[$meta:meta])* $what:ident { $field:ident: $id:ident $(, $more:ident: u32)? } = $word:literal),+ $(,)?) => {
        /// What a change made.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        pub enum Made {
            $($(#[$meta])* $what { $field: $id $(, $more: u32)? },)+
        }

        impl Made {
            /// Every word that [`Made::kind`] gives.
            pub const KINDS: &'static [&'static str] = &[$($word),+];

            /// The word for what it is, the same in JSON and in the database.
            #[must_use]
            pub const fn kind(self) -> &'static str {
                match self {
                    $(Self::$what { .. } => $word,)+
                }
            }

            #[must_use]
            pub const fn id(self) -> Uuid {
                match self {
                    $(Self::$what { $field, .. } => $field.0,)+
                }
            }

            /// The other way round. `None` for a word that is none of these. `count` is for what has one.
            #[must_use]
            pub fn read(kind: &str, id: Uuid, count: u32) -> Option<Self> {
                match kind {
                    $($word => Some(Self::$what { $field: $id(id) $(, $more: count)? }),)+
                    _ => None,
                }
            }
        }

        #[cfg(test)]
        const ALL: &[Made] = &[$(Made::$what { $field: $id(Uuid::nil()) $(, $more: 7)? }),+];
    };
}

made! {
    Page { page_id: PageId } = "page",
    /// Of a page. How many restricted pages below it were left out.
    Copy { page_id: PageId, skipped_restricted: u32 } = "copy",
    Space { space_id: SpaceId } = "space",
    Group { group_id: GroupId } = "group",
    /// Also one that somebody has joined.
    Workspace { workspace_id: WorkspaceId } = "workspace",
    File { file_id: FileId } = "file",
    /// On a page, copied from another one.
    Files { page_id: PageId, copied: u32 } = "files",
    Tag { tag_id: TagId } = "tag",
    /// Of an export that was uploaded.
    Import { import_id: ImportId } = "import",
    /// Its link was in the answer, and nobody can see it again.
    Invite { invite_id: InviteId } = "invite",
    /// Its secret was in the answer, and nobody can see it again.
    Token { token_id: ApiTokenId } = "token",
    AiConnection { connection_id: AiConnectionId } = "ai_connection",
    /// With the assistant. Only whoever made it sees it.
    AiConversation { conversation_id: AiConversationId } = "ai_conversation",
    /// Its address was in the answer, and nobody can see it again.
    PublicLink { public_link_id: PublicLinkId } = "public_link",
    /// Of comments, with its first one.
    Thread { thread_id: ThreadId } = "thread",
    /// In a thread that was there.
    Comment { comment_id: CommentId } = "comment",
    /// Also a column of a database.
    Property { property_id: PropertyId } = "property",
    /// Of a property.
    Option { option_id: OptionId } = "option",
    /// Of a database.
    View { view_id: ViewId } = "view",
}

impl Made {
    /// The number that belongs to it, or 0.
    #[must_use]
    pub const fn count(self) -> u32 {
        match self {
            Self::Copy {
                skipped_restricted, ..
            } => skipped_restricted,
            Self::Files { copied, .. } => copied,
            Self::Page { .. }
            | Self::Space { .. }
            | Self::Group { .. }
            | Self::Workspace { .. }
            | Self::File { .. }
            | Self::Tag { .. }
            | Self::Import { .. }
            | Self::Invite { .. }
            | Self::Token { .. }
            | Self::AiConnection { .. }
            | Self::AiConversation { .. }
            | Self::PublicLink { .. }
            | Self::Thread { .. }
            | Self::Comment { .. }
            | Self::Property { .. }
            | Self::Option { .. }
            | Self::View { .. } => 0,
        }
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    ChangeKey::export_all(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_made_is_read_as_it_is_written() {
        for made in ALL {
            let json = serde_json::to_value(made).unwrap();
            assert_eq!(json["kind"], made.kind());
            assert_eq!(
                Made::read(made.kind(), made.id(), made.count()),
                Some(*made)
            );
        }
        assert_eq!(Made::read("teapot", Uuid::nil(), 0), None);
    }
}
