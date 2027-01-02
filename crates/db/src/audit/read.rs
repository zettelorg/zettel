//! Reading the logs, and what a line tells to whom.

use anyhow::anyhow;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AuditAction, AuditEntry, AuditEntryId, AuditPage, AuditVia, Limit, PartOf, WorkspaceRole,
};

use super::{LinkEnd, VIA_MCP, VIA_REST, VIA_SESSION};
use crate::access::{as_reader, readable_cte};
use crate::codec::decode;
use crate::tenancy::person;
use crate::tree::part;
use crate::{Db, DbError, Scope};

fn via(word: &str, token: Option<String>) -> Result<AuditVia, DbError> {
    let token = token.map(decode).transpose()?;
    match (word, token) {
        (VIA_SESSION, None) => Ok(AuditVia::Session),
        (VIA_REST, Some(token)) => Ok(AuditVia::Rest { token }),
        (VIA_MCP, Some(token)) => Ok(AuditVia::Mcp { token }),
        (word, _) => Err(DbError::Internal(anyhow!(
            "a line of the log came by {word:?}"
        ))),
    }
}

/// A line of either log, with the names of whoever did it and of what it is about.
#[derive(sqlx::FromRow)]
pub(crate) struct EntryRow {
    id: Uuid,
    at: OffsetDateTime,
    actor_id: Option<Uuid>,
    actor_name: Option<String>,
    action: String,
    subject_id: Option<Uuid>,
    subject_name: Option<String>,
    detail: Option<String>,
    via: String,
    token_name: Option<String>,
}

impl TryFrom<EntryRow> for AuditEntry {
    type Error = DbError;

    fn try_from(row: EntryRow) -> Result<Self, DbError> {
        Ok(Self {
            id: AuditEntryId(row.id),
            at: row.at.into(),
            actor: person(row.actor_id, row.actor_name)?,
            action: decode(row.action.as_str())?,
            subject: row.subject_id.map(|id| id.to_string()),
            subject_name: row.subject_name,
            detail: row.detail,
            via: via(&row.via, row.token_name)?,
        })
    }
}

/// A line of a workspace's log, with what decides how much of it the reader may see.
#[derive(sqlx::FromRow)]
struct WorkspaceRow {
    #[sqlx(flatten)]
    entry: EntryRow,
    /// Whether the subject is a space, an access list or a page that they can read now.
    is_open: bool,
    /// Whether they did it themselves, and so knew what it was about.
    is_own: bool,
}

/// What a line does not tell a reader who cannot open what it is about. Being an admin opens nothing.
enum Secret {
    /// It says all there is.
    Nothing,
    /// A space, which has its name in the detail.
    Space,
    /// An access list. The detail is a reason, written to be read.
    List,
    /// A property. The line is about the database that it was a column of, whose readers alone know its name, or about the
    /// workspace, of which an admin knows every property.
    Property,
    /// A page. The detail says nothing about it.
    Page,
    /// The same for a link that has ended. Whoever ended it knew the page only if they meant to: most links end
    /// because of something else that somebody did, such as removing a member.
    EndedLink,
    /// An invite to a page. Which one is told to nobody here: whoever has full access to the page finds
    /// its invites there.
    PageInvite,
}

/// A new kind of line has to say here whether it gives something away.
fn secret_of(action: AuditAction) -> Secret {
    use AuditAction as A;
    match action {
        A::SpaceCreated
        | A::SpaceRenamed
        | A::SpaceDeleted
        | A::SpaceAccessChanged
        | A::SpaceOpenedToAssistant
        | A::SpaceClosedToAssistant => Secret::Space,
        A::PropertyDeleted | A::OptionDeleted => Secret::Property,
        A::AccessTakenOver => Secret::List,
        A::PageInviteCreated | A::PageInviteLinkRenewed | A::PageInviteRevoked => {
            Secret::PageInvite
        }
        A::PublicLinkCreated
        | A::PublicLinkChanged
        | A::PublicLinkTaken
        | A::PublicLinkRenewed
        | A::PublicLinkAddressShown
        | A::PageVersionRestored
        | A::CommentRemoved
        | A::ThreadRemoved => Secret::Page,
        A::PublicLinkEnded => Secret::EndedLink,
        A::InstanceClaimed
        | A::WorkspaceCreated
        | A::WorkspaceDeleted
        | A::UserDisabled
        | A::UserEnabled
        | A::UserDeleted
        | A::UserMadeAdmin
        | A::UserAdminRemoved
        | A::ResetLinkCreated
        | A::PasswordReset
        | A::SsoAccountCreated
        | A::SsoConnected
        | A::SsoDisconnected
        | A::SsoAccountGivenUp
        | A::SsoAdminGranted
        | A::SsoAdminRevoked
        | A::SsoAccountDisabled
        | A::SsoAccountEnabled
        | A::SsoRuleAdded
        | A::SsoRuleChanged
        | A::SsoRuleRemoved
        | A::SsoRuleApplied
        | A::ScimSecretMade
        | A::ScimTurnedOff
        | A::ScimHeldDecided
        | A::WorkspaceRenamed
        | A::MemberJoined
        | A::MemberJoinedByGroup
        | A::MemberRoleChanged
        | A::MemberRoleChangedByGroup
        | A::MemberRemoved
        | A::MemberRemovedByGroup
        | A::MemberDisconnected
        | A::MemberGivenUp
        | A::MemberDeleted
        | A::MemberLeft
        | A::OwnerRecovered
        | A::GroupCreated
        | A::GroupRenamed
        | A::GroupDeleted
        | A::GroupMemberAdded
        | A::GroupMemberAddedByGroup
        | A::GroupMemberRemoved
        | A::GroupMemberRemovedByGroup
        | A::GroupMemberDisconnected
        | A::InviteCreated
        | A::InviteLinkRenewed
        | A::InviteRevoked
        | A::TokenCreated
        | A::TokenRevoked
        | A::PrivateSpaceReturned
        | A::AiConnectionAdded
        | A::AiConnectionChanged
        | A::AiConnectionKeyChanged
        | A::MeaningModelChosen
        | A::MeaningModelBuiltIn
        | A::AiConnectionDeleted
        | A::AssistantSwitchedOn
        | A::AssistantSwitchedOff
        | A::AssistantTakenAway
        | A::AssistantMoved
        | A::PublicLinksTurnedOn
        | A::PublicLinksTurnedOff
        // An admin knows of all tags.
        | A::TagDeleted => Secret::Nothing,
    }
}

impl WorkspaceRow {
    /// The line as the reader may see it.
    fn for_reader(self) -> Result<EntryRow, DbError> {
        let may_know = self.is_open || self.is_own;
        let is_meant = self.entry.detail.as_deref() == Some(LinkEnd::Withdrawn.as_str());
        let is_open = self.is_open;
        let entry = self.entry;
        Ok(match secret_of(decode(entry.action.as_str())?) {
            Secret::Space | Secret::Property if !may_know => EntryRow {
                subject_id: None,
                subject_name: None,
                detail: None,
                ..entry
            },
            Secret::EndedLink if !is_open && !(may_know && is_meant) => EntryRow {
                subject_id: None,
                subject_name: None,
                ..entry
            },
            Secret::List | Secret::Page if !may_know => EntryRow {
                subject_id: None,
                subject_name: None,
                ..entry
            },
            Secret::PageInvite => EntryRow {
                subject_id: None,
                detail: None,
                ..entry
            },
            Secret::Nothing
            | Secret::Space
            | Secret::Property
            | Secret::List
            | Secret::Page
            | Secret::EndedLink => entry,
        })
    }
}

/// Makes a part of the rows that came for [`part::limit`], newest first. Ids grow with time, so they are the order as
/// well, and two entries of the same moment still have one.
pub(crate) fn page(rows: Vec<EntryRow>, limit: Limit<AuditPage>) -> Result<AuditPage, DbError> {
    let (rows, next) = part::cut(rows, limit, |row| AuditEntryId(row.id));
    let items = rows.into_iter().map(AuditEntry::try_from);
    Ok(AuditPage {
        items: items.collect::<Result<_, _>>()?,
        next,
    })
}

impl Db {
    /// A part of the workspace's log, newest first. A space
    /// or a page that the caller cannot open is not named.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin. Otherwise fails if the query fails.
    pub async fn audit(
        &self,
        scope: &Scope,
        wanted: PartOf<AuditPage>,
    ) -> Result<AuditPage, DbError> {
        scope.require(WorkspaceRole::Admin)?;
        let sql = concat!(
            readable_cte!(),
            ", open AS (
               SELECT s.id AS subject_id, s.name FROM spaces s
                 JOIN access_lists dl ON dl.workspace_id = $1 AND dl.space_id = s.id AND dl.page_id IS NULL
                 JOIN readable r ON r.id = dl.id
                WHERE s.workspace_id = $1
               UNION ALL
               SELECT id, NULL FROM readable
             )
             SELECT l.id, l.at, l.actor_id, u.display_name AS actor_name, l.action, l.subject_id,
                    coalesce(s.display_name, g.name, open.name, p.title) AS subject_name, l.detail,
                    l.via, l.token_name,
                    open.subject_id IS NOT NULL OR p.id IS NOT NULL OR l.subject_id IS NOT DISTINCT FROM $1 AS is_open,
                    l.actor_id IS NOT DISTINCT FROM $2 AS is_own
               FROM audit_log l LEFT JOIN users u ON u.id = l.actor_id
               LEFT JOIN users s ON s.id = l.subject_id
               LEFT JOIN groups g ON g.workspace_id = l.workspace_id AND g.id = l.subject_id
               LEFT JOIN open ON open.subject_id = l.subject_id
               LEFT JOIN pages p ON p.workspace_id = l.workspace_id AND p.id = l.subject_id
                                AND p.access_list_id IN (SELECT id FROM readable)
              WHERE l.workspace_id = $1 AND l.id < $5 ORDER BY l.id DESC LIMIT $6"
        );
        let rows: Vec<WorkspaceRow> = as_reader(sql, scope)
            .bind(part::before(wanted.after.map(|entry| entry.0)))
            .bind(part::limit(wanted.limit))
            .fetch_all(&self.pool)
            .await?;
        let rows = rows.into_iter().map(WorkspaceRow::for_reader);
        page(rows.collect::<Result<_, _>>()?, wanted.limit)
    }
}
