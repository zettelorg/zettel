//! Which workspaces may use a connection: the one rule for it, and how it is stored.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{AiConnectionId, AiReach, ApiErrorCode, WorkspaceId};

use crate::{DbError, Refusal};

const NO_WORKSPACE_TO_CHOOSE: Refusal = Refusal::new(
    ApiErrorCode::BadRequest,
    "one of the workspaces does not exist",
)
.in_field("reach");

/// `ai_connections.reach` of a connection for every workspace that an admin of the server made. The rule below has
/// the word once more, and a test compares the two.
const MADE_BY_ADMINS: &str = "made_by_admins";
/// And of one for the workspaces in `ai_connection_workspaces`.
const CHOSEN: &str = "chosen";

/// Whether the workspace with the id `$workspace`, a parameter or a column, may use the connection `c`.
///
/// A workspace that somebody made who was no admin of the server then is only ever chosen by name: who made it is
/// written down once, and making them an admin later changes nothing about it.
macro_rules! is_offered {
    ($workspace:literal) => {
        concat!(
            "(CASE c.reach WHEN 'made_by_admins'
                   THEN (SELECT made.made_by_admin FROM workspaces made WHERE made.id = ",
            $workspace,
            ")
                   ELSE EXISTS (SELECT 1 FROM ai_connection_workspaces o
                                 WHERE o.connection_id = c.id AND o.workspace_id = ",
            $workspace,
            ")
              END)"
        )
    };
}
pub(super) use is_offered;

/// The word of the column for it.
pub(super) fn stored(reach: &AiReach) -> &'static str {
    match reach {
        AiReach::MadeByAdmins => MADE_BY_ADMINS,
        AiReach::Chosen { .. } => CHOSEN,
    }
}

/// From the column, and the workspaces that are stored for the connection.
pub(super) fn read(stored: &str, chosen: Vec<WorkspaceId>) -> Result<AiReach, DbError> {
    match stored {
        MADE_BY_ADMINS => Ok(AiReach::MadeByAdmins),
        CHOSEN => Ok(AiReach::Chosen {
            workspace_ids: chosen,
        }),
        _ => Err(DbError::Internal(anyhow::anyhow!(
            "{stored:?} does not say which workspaces a connection is for"
        ))),
    }
}

/// Makes the workspaces that are chosen for a connection those of `reach`: none, unless it is for chosen ones.
pub(super) async fn store_chosen(
    conn: &mut PgConnection,
    id: AiConnectionId,
    reach: &AiReach,
) -> Result<(), DbError> {
    let mut chosen: Vec<Uuid> = match reach {
        AiReach::MadeByAdmins => Vec::new(),
        AiReach::Chosen { workspace_ids } => workspace_ids.iter().map(|it| it.0).collect(),
    };
    chosen.sort_unstable();
    chosen.dedup();
    sqlx::query("DELETE FROM ai_connection_workspaces WHERE connection_id = $1")
        .bind(id.0)
        .execute(&mut *conn)
        .await?;
    let stored = sqlx::query(
        "INSERT INTO ai_connection_workspaces (workspace_id, connection_id)
         SELECT id, $1 FROM workspaces WHERE id = ANY($2) AND deleted_at IS NULL",
    )
    .bind(id.0)
    .bind(&chosen)
    .execute(&mut *conn)
    .await?;
    if usize::try_from(stored.rows_affected()) == Ok(chosen.len()) {
        Ok(())
    } else {
        Err(NO_WORKSPACE_TO_CHOOSE.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rule_and_the_column_have_the_same_words() {
        let rule = is_offered!("$1");
        assert!(rule.contains(&format!("WHEN '{MADE_BY_ADMINS}'")), "{rule}");
        let chosen = WorkspaceId::generate();
        for reach in [
            AiReach::MadeByAdmins,
            AiReach::Chosen {
                workspace_ids: vec![chosen],
            },
        ] {
            assert_eq!(read(stored(&reach), vec![chosen]).ok(), Some(reach));
        }
        assert!(read("all", Vec::new()).is_err());
    }
}
