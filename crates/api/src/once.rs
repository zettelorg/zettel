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
use crate::{ApiTokenId, GroupId, InviteId, PageId, SpaceId, WorkspaceId};

/// The header with the [`ChangeKey`] of a request.
pub const CHANGE_KEY: &str = "Change-Key";

wire_id! {
    /// Tells one change from all others of its account: a new random UUID for each, and the same one when the
    /// same request is sent again.
    ChangeKey
}

macro_rules! made {
    ($($(#[$meta:meta])* $what:ident { $field:ident: $id:ident } = $word:literal),+ $(,)?) => {
        /// What a change made.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        pub enum Made {
            $($(#[$meta])* $what { $field: $id },)+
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
                    $(Self::$what { $field } => $field.0,)+
                }
            }

            /// The other way round. `None` for a word that is none of these.
            #[must_use]
            pub fn read(kind: &str, id: Uuid) -> Option<Self> {
                match kind {
                    $($word => Some(Self::$what { $field: $id(id) }),)+
                    _ => None,
                }
            }
        }

        #[cfg(test)]
        const ALL: &[Made] = &[$(Made::$what { $field: $id(Uuid::nil()) }),+];
    };
}

made! {
    Page { page_id: PageId } = "page",
    Space { space_id: SpaceId } = "space",
    Group { group_id: GroupId } = "group",
    /// Also one that somebody has joined.
    Workspace { workspace_id: WorkspaceId } = "workspace",
    /// Its link was in the answer, and nobody can see it again.
    Invite { invite_id: InviteId } = "invite",
    /// Its secret was in the answer, and nobody can see it again.
    Token { token_id: ApiTokenId } = "token",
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
            assert_eq!(Made::read(made.kind(), made.id()), Some(*made));
        }
        assert_eq!(Made::read("teapot", Uuid::nil()), None);
    }
}
