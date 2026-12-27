//! The audit logs: one per workspace, and one for the server.
//!
//! An entry is an enum, not free text, so nobody can write a page's title into a log that admins
//! read. The names in it are the ones admins gave.

use anyhow::anyhow;
use sqlx::PgConnection;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AccessListId, ApiTokenId, AuditAction, AuditEntry, AuditEntryId, AuditPage, AuditVia, GroupId,
    GroupName, InviteId, InviteRole, PageId, PublicLinkSettings, SpaceId, SpaceName, TagId,
    TagName, TakeoverReason, TokenScope, UserId, WorkspaceId, WorkspaceName, WorkspaceRole,
};

use crate::access::{as_reader, readable_cte};
use crate::codec::decode;
use crate::tenancy::person;
use crate::{Db, DbError, Scope};

/// Something that happened in a workspace.
#[derive(Debug, Clone, Copy)]
pub enum WorkspaceAudit<'a> {
    WorkspaceRenamed {
        to: &'a WorkspaceName,
    },
    MemberJoined {
        user: UserId,
        role: WorkspaceRole,
    },
    /// A group of the sign-in provider brought them in. Somebody whom an admin has just removed can come
    /// back this way, so it has to be told apart.
    MemberJoinedByGroup {
        user: UserId,
        role: WorkspaceRole,
    },
    MemberRoleChanged {
        user: UserId,
        from: WorkspaceRole,
        to: WorkspaceRole,
    },
    MemberRemoved {
        user: UserId,
    },
    MemberLeft {
        user: UserId,
    },
    OwnerRecovered {
        user: UserId,
    },
    GroupCreated {
        group: GroupId,
        name: &'a GroupName,
    },
    GroupRenamed {
        group: GroupId,
        to: &'a GroupName,
    },
    GroupDeleted {
        group: GroupId,
        name: &'a GroupName,
    },
    GroupMemberAdded {
        user: UserId,
        group: &'a GroupName,
    },
    GroupMemberRemoved {
        user: UserId,
        group: &'a GroupName,
    },
    InviteCreated {
        invite: InviteId,
        role: InviteRole,
    },
    InviteLinkRenewed {
        invite: InviteId,
    },
    InviteRevoked {
        invite: InviteId,
    },
    PageInviteCreated {
        invite: InviteId,
    },
    PageInviteLinkRenewed {
        invite: InviteId,
    },
    PageInviteRevoked {
        invite: InviteId,
    },
    TokenCreated {
        token: ApiTokenId,
        scope: TokenScope,
    },
    TokenRevoked {
        token: ApiTokenId,
    },
    SpaceCreated {
        space: SpaceId,
        name: &'a SpaceName,
    },
    SpaceRenamed {
        space: SpaceId,
        to: &'a SpaceName,
    },
    SpaceDeleted {
        space: SpaceId,
        name: &'a SpaceName,
    },
    SpaceAccessChanged {
        space: SpaceId,
    },
    PrivateSpaceReturned {
        owner: UserId,
    },
    /// It cannot be brought back.
    TagDeleted {
        tag: TagId,
        name: &'a TagName,
    },
    AccessTakenOver {
        list: AccessListId,
        reason: &'a TakeoverReason,
    },
    PublicLinkCreated {
        page: PageId,
        settings: PublicLinkSettings,
    },
    PublicLinkChanged {
        page: PageId,
        settings: PublicLinkSettings,
    },
    PublicLinkRenewed {
        page: PageId,
    },
    PublicLinkEnded {
        page: PageId,
        why: LinkEnd,
    },
    PublicLinksTurnedOn,
    PublicLinksTurnedOff,
}

/// Why a public link ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkEnd {
    /// Somebody with full access to the page ended it.
    Withdrawn,
    /// At the date that it had from the beginning.
    Expired,
    PageTrashed,
    /// Whoever kept it has no full access to the page any more, or is not in the workspace.
    KeeperLostAccess,
    KeeperDisabled,
    /// An admin turned all links off.
    TurnedOff,
}

impl LinkEnd {
    /// As the log says it.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Withdrawn => "withdrawn",
            Self::Expired => "expired",
            Self::PageTrashed => "page_trashed",
            Self::KeeperLostAccess => "keeper_lost_access",
            Self::KeeperDisabled => "keeper_disabled",
            Self::TurnedOff => "turned_off",
        }
    }
}

/// `page_and_below, until 2027-01-31T23:00:00.000000Z`
fn described(settings: PublicLinkSettings) -> String {
    let shows = settings.shows.as_str();
    let ends_at = settings
        .ends_at
        .and_then(|at| serde_json::to_value(at).ok());
    match ends_at.as_ref().and_then(|at| at.as_str()) {
        Some(at) => format!("{shows}, until {at}"),
        None => shows.to_owned(),
    }
}

/// Something that happened to accounts or to whole workspaces.
#[derive(Debug, Clone, Copy)]
pub enum InstanceAudit<'a> {
    InstanceClaimed {
        by: UserId,
    },
    WorkspaceCreated {
        workspace: WorkspaceId,
        name: &'a WorkspaceName,
    },
    /// All that is left of a workspace: its own log goes with it.
    WorkspaceDeleted {
        workspace: WorkspaceId,
        name: &'a WorkspaceName,
        /// Those in the trash as well, whoever could see them.
        pages: u64,
        members: u64,
    },
    UserDisabled {
        user: UserId,
    },
    UserEnabled {
        user: UserId,
    },
    UserMadeAdmin {
        user: UserId,
    },
    UserAdminRemoved {
        user: UserId,
    },
    ResetLinkCreated {
        user: UserId,
    },
    PasswordReset {
        user: UserId,
    },
    /// By signing in through the provider.
    SsoAccountCreated {
        user: UserId,
    },
    SsoConnected {
        user: UserId,
    },
    SsoDisconnected {
        user: UserId,
    },
    /// The provider says that the person is in the group of admins, and did not say so before.
    SsoAdminGranted {
        user: UserId,
    },
    SsoAdminRevoked {
        user: UserId,
    },
}

/// Who did it. Not to be mixed up with the account it was done to, which is in the entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Actor {
    Account(UserId),
    /// Someone with access to the machine.
    CommandLine,
}

impl Actor {
    fn id(self) -> Option<Uuid> {
        match self {
            Self::Account(user) => Some(user.0),
            Self::CommandLine => None,
        }
    }
}

/// The columns both logs share.
pub(crate) struct Line {
    pub(crate) action: AuditAction,
    pub(crate) subject: Uuid,
    pub(crate) detail: Option<String>,
}

fn line(action: AuditAction, subject: Uuid) -> Line {
    Line {
        action,
        subject,
        detail: None,
    }
}

fn detailed(action: AuditAction, subject: Uuid, detail: &str) -> Line {
    Line {
        detail: Some(detail.to_owned()),
        ..line(action, subject)
    }
}

impl WorkspaceAudit<'_> {
    /// What to write. `WorkspaceTx::audit` does the writing, because only a transaction knows who is
    /// behind it.
    pub(crate) fn line(&self, workspace: WorkspaceId) -> Line {
        use AuditAction as A;
        match *self {
            Self::WorkspaceRenamed { to } => {
                detailed(A::WorkspaceRenamed, workspace.0, to.as_str())
            }
            Self::MemberJoined { user, role } => detailed(A::MemberJoined, user.0, role.as_str()),
            Self::MemberJoinedByGroup { user, role } => {
                detailed(A::MemberJoinedByGroup, user.0, role.as_str())
            }
            Self::MemberRoleChanged { user, from, to } => {
                let change = format!("{} → {}", from.as_str(), to.as_str());
                detailed(A::MemberRoleChanged, user.0, &change)
            }
            Self::MemberRemoved { user } => line(A::MemberRemoved, user.0),
            Self::MemberLeft { user } => line(A::MemberLeft, user.0),
            Self::OwnerRecovered { user } => line(A::OwnerRecovered, user.0),
            Self::GroupCreated { group, name } => detailed(A::GroupCreated, group.0, name.as_str()),
            Self::GroupRenamed { group, to } => detailed(A::GroupRenamed, group.0, to.as_str()),
            Self::GroupDeleted { group, name } => detailed(A::GroupDeleted, group.0, name.as_str()),
            Self::GroupMemberAdded { user, group } => {
                detailed(A::GroupMemberAdded, user.0, group.as_str())
            }
            Self::GroupMemberRemoved { user, group } => {
                detailed(A::GroupMemberRemoved, user.0, group.as_str())
            }
            Self::InviteCreated { invite, role } => {
                detailed(A::InviteCreated, invite.0, role.as_str())
            }
            Self::InviteLinkRenewed { invite } => line(A::InviteLinkRenewed, invite.0),
            Self::InviteRevoked { invite } => line(A::InviteRevoked, invite.0),
            Self::PageInviteCreated { invite } => line(A::PageInviteCreated, invite.0),
            Self::PageInviteLinkRenewed { invite } => line(A::PageInviteLinkRenewed, invite.0),
            Self::PageInviteRevoked { invite } => line(A::PageInviteRevoked, invite.0),
            Self::TokenCreated { token, scope } => {
                detailed(A::TokenCreated, token.0, scope.as_str())
            }
            Self::TokenRevoked { token } => line(A::TokenRevoked, token.0),
            Self::SpaceCreated { space, name } => detailed(A::SpaceCreated, space.0, name.as_str()),
            Self::SpaceRenamed { space, to } => detailed(A::SpaceRenamed, space.0, to.as_str()),
            Self::SpaceDeleted { space, name } => detailed(A::SpaceDeleted, space.0, name.as_str()),
            Self::SpaceAccessChanged { space } => line(A::SpaceAccessChanged, space.0),
            Self::PrivateSpaceReturned { owner } => line(A::PrivateSpaceReturned, owner.0),
            Self::TagDeleted { tag, name } => detailed(A::TagDeleted, tag.0, name.as_str()),
            Self::AccessTakenOver { list, reason } => {
                detailed(A::AccessTakenOver, list.0, reason.as_str())
            }
            Self::PublicLinkCreated { page, settings } => {
                detailed(A::PublicLinkCreated, page.0, &described(settings))
            }
            Self::PublicLinkChanged { page, settings } => {
                detailed(A::PublicLinkChanged, page.0, &described(settings))
            }
            Self::PublicLinkRenewed { page } => line(A::PublicLinkRenewed, page.0),
            Self::PublicLinkEnded { page, why } => {
                detailed(A::PublicLinkEnded, page.0, why.as_str())
            }
            Self::PublicLinksTurnedOn => line(A::PublicLinksTurnedOn, workspace.0),
            Self::PublicLinksTurnedOff => line(A::PublicLinksTurnedOff, workspace.0),
        }
    }
}

/// Such as `1 page` and `2 pages`.
fn counted(count: u64, one: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {one}{plural}")
}

impl InstanceAudit<'_> {
    /// Writes the entry to the server's log, in the transaction it is about.
    pub(crate) async fn record(
        &self,
        conn: &mut PgConnection,
        actor: Actor,
    ) -> Result<(), DbError> {
        let line = self.line();
        sqlx::query(
            "INSERT INTO instance_audit_log (id, actor_id, action, subject_id, detail)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(AuditEntryId::generate().0)
        .bind(actor.id())
        .bind(line.action.as_str())
        .bind(line.subject)
        .bind(line.detail)
        .execute(conn)
        .await?;
        Ok(())
    }

    fn line(&self) -> Line {
        use AuditAction as A;
        match *self {
            Self::InstanceClaimed { by } => line(A::InstanceClaimed, by.0),
            Self::WorkspaceCreated { workspace, name } => {
                detailed(A::WorkspaceCreated, workspace.0, name.as_str())
            }
            Self::WorkspaceDeleted {
                workspace,
                name,
                pages,
                members,
            } => {
                let (pages, members) = (counted(pages, "page"), counted(members, "member"));
                let what = format!("{} ({pages}, {members})", name.as_str());
                detailed(A::WorkspaceDeleted, workspace.0, &what)
            }
            Self::UserDisabled { user } => line(A::UserDisabled, user.0),
            Self::UserEnabled { user } => line(A::UserEnabled, user.0),
            Self::UserMadeAdmin { user } => line(A::UserMadeAdmin, user.0),
            Self::UserAdminRemoved { user } => line(A::UserAdminRemoved, user.0),
            Self::ResetLinkCreated { user } => line(A::ResetLinkCreated, user.0),
            Self::PasswordReset { user } => line(A::PasswordReset, user.0),
            Self::SsoAccountCreated { user } => line(A::SsoAccountCreated, user.0),
            Self::SsoConnected { user } => line(A::SsoConnected, user.0),
            Self::SsoDisconnected { user } => line(A::SsoDisconnected, user.0),
            Self::SsoAdminGranted { user } => line(A::SsoAdminGranted, user.0),
            Self::SsoAdminRevoked { user } => line(A::SsoAdminRevoked, user.0),
        }
    }
}

/// Writes to a workspace's log what happened there without its lock: an invite ended with the password of whoever
/// made it, or a public link with the account of whoever kept it. Everything else comes from `WorkspaceTx::audit`.
/// Why there is no lock is said at `end_all_invites_of`. Without an `actor` nobody in the workspace did it.
pub(crate) async fn record_apart(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    entry: &WorkspaceAudit<'_>,
    actor: Option<UserId>,
) -> Result<(), DbError> {
    let line = entry.line(workspace);
    sqlx::query(
        "INSERT INTO audit_log (workspace_id, id, actor_id, action, subject_id, detail, via)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(workspace.0)
    .bind(AuditEntryId::generate().0)
    .bind(actor.map(|actor| actor.0))
    .bind(line.action.as_str())
    .bind(line.subject)
    .bind(line.detail)
    .bind(VIA_SESSION)
    .execute(conn)
    .await?;
    Ok(())
}

/// The words of `audit_log.via`.
pub(crate) const VIA_SESSION: &str = "session";
pub(crate) const VIA_REST: &str = "rest";
pub(crate) const VIA_MCP: &str = "mcp";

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
    /// A page. The detail says nothing about it.
    Page,
    /// An invite to a page. Which one is told to nobody here: whoever has full access to the page finds
    /// its invites there.
    PageInvite,
}

/// A new kind of line has to say here whether it gives something away.
fn secret_of(action: AuditAction) -> Secret {
    use AuditAction as A;
    match action {
        A::SpaceCreated | A::SpaceRenamed | A::SpaceDeleted | A::SpaceAccessChanged => {
            Secret::Space
        }
        A::AccessTakenOver => Secret::List,
        A::PageInviteCreated | A::PageInviteLinkRenewed | A::PageInviteRevoked => {
            Secret::PageInvite
        }
        A::PublicLinkCreated
        | A::PublicLinkChanged
        | A::PublicLinkRenewed
        | A::PublicLinkEnded => Secret::Page,
        A::InstanceClaimed
        | A::WorkspaceCreated
        | A::WorkspaceDeleted
        | A::UserDisabled
        | A::UserEnabled
        | A::UserMadeAdmin
        | A::UserAdminRemoved
        | A::ResetLinkCreated
        | A::PasswordReset
        | A::SsoAccountCreated
        | A::SsoConnected
        | A::SsoDisconnected
        | A::SsoAdminGranted
        | A::SsoAdminRevoked
        | A::WorkspaceRenamed
        | A::MemberJoined
        | A::MemberJoinedByGroup
        | A::MemberRoleChanged
        | A::MemberRemoved
        | A::MemberLeft
        | A::OwnerRecovered
        | A::GroupCreated
        | A::GroupRenamed
        | A::GroupDeleted
        | A::GroupMemberAdded
        | A::GroupMemberRemoved
        | A::InviteCreated
        | A::InviteLinkRenewed
        | A::InviteRevoked
        | A::TokenCreated
        | A::TokenRevoked
        | A::PrivateSpaceReturned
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
        let entry = self.entry;
        Ok(match secret_of(decode(entry.action.as_str())?) {
            Secret::Space if !may_know => EntryRow {
                subject_id: None,
                subject_name: None,
                detail: None,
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
            Secret::Nothing | Secret::Space | Secret::List | Secret::Page => entry,
        })
    }
}

/// Where a page starts: the id that all of its entries are older than. Ids grow with time, so they
/// are the order as well, and two entries of the same moment still have one.
pub(crate) fn older_than(before: Option<AuditEntryId>) -> Uuid {
    before.map_or(Uuid::max(), |entry| entry.0)
}

/// The `LIMIT` of a query for [`page`]: the 100 entries of a page, and one more that tells whether
/// there is another page.
pub(crate) const PAGE_ROWS: u8 = 101;

/// Takes away the row that is only there to tell whether there is another page, and says whether there is.
pub(crate) fn without_the_extra_row<T>(mut rows: Vec<T>) -> (Vec<T>, bool) {
    let has_more = rows.len() >= usize::from(PAGE_ROWS);
    if has_more {
        rows.pop();
    }
    (rows, has_more)
}

/// Makes a page of up to [`PAGE_ROWS`] rows, newest first.
pub(crate) fn page(rows: Vec<EntryRow>) -> Result<AuditPage, DbError> {
    let (rows, has_more) = without_the_extra_row(rows);
    let last = rows.last().map(|row| AuditEntryId(row.id));
    Ok(AuditPage {
        entries: rows
            .into_iter()
            .map(AuditEntry::try_from)
            .collect::<Result<_, _>>()?,
        next: last.filter(|_| has_more),
    })
}

impl Db {
    /// One page of the workspace's log, newest first: the entries before `before`, or the latest. A space
    /// or a page that the caller cannot open is not named.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin. Otherwise fails if the query fails.
    pub async fn audit(
        &self,
        scope: &Scope,
        before: Option<AuditEntryId>,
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
                    open.subject_id IS NOT NULL OR p.id IS NOT NULL AS is_open,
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
            .bind(older_than(before))
            .bind(i64::from(PAGE_ROWS))
            .fetch_all(&self.pool)
            .await?;
        let rows = rows.into_iter().map(WorkspaceRow::for_reader);
        page(rows.collect::<Result<_, _>>()?)
    }
}
