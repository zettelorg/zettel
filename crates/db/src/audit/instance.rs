//! The log of the server.

use sqlx::PgConnection;
use zettel_api::{
    AiAddress, AiConnectionId, AiConnectionName, AiModelName, AuditAction, AuditEntryId,
    ScimDecision, SsoRule, SsoRuleId, UserId, WorkspaceId, WorkspaceName,
};

use super::{Actor, Line, at, detailed, plain};
use crate::DbError;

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
    /// By themselves, or by an admin.
    UserDeleted {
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
    /// The list of the provider had made the account, nobody has used it, and its person has connected another one.
    SsoAccountGivenUp {
        user: UserId,
    },
    /// The provider says that the person is in the group of admins, and did not say so before.
    SsoAdminGranted {
        user: UserId,
    },
    SsoAdminRevoked {
        user: UserId,
    },
    /// The provider has let the person go, and the account is disabled until it knows them again.
    SsoAccountDisabled {
        user: UserId,
    },
    SsoAccountEnabled {
        user: UserId,
    },
    SsoRuleAdded {
        id: SsoRuleId,
        rule: &'a SsoRule,
    },
    SsoRuleChanged {
        id: SsoRuleId,
        rule: &'a SsoRule,
    },
    SsoRuleRemoved {
        id: SsoRuleId,
        rule: &'a SsoRule,
    },
    /// The log of the workspace says the same, which an admin of the server need not see.
    SsoRuleApplied {
        user: UserId,
        what: &'a str,
    },
    /// The provider may tell this server about people from then on, with a secret that nobody had before.
    ScimSecretMade {
        by: UserId,
    },
    ScimTurnedOff {
        by: UserId,
    },
    ScimHeldDecided {
        by: UserId,
        people: u32,
        decision: ScimDecision,
    },
    /// A connection to a provider of language models, and where it goes. Never its key.
    AiConnectionAdded {
        id: AiConnectionId,
        name: &'a AiConnectionName,
        origin: &'a AiAddress,
    },
    AiConnectionChanged {
        id: AiConnectionId,
        name: &'a AiConnectionName,
        origin: &'a AiAddress,
    },
    AiConnectionKeyChanged {
        id: AiConnectionId,
        name: &'a AiConnectionName,
    },
    AiConnectionDeleted {
        id: AiConnectionId,
        name: &'a AiConnectionName,
    },
    /// The text of pages goes there from now on.
    MeaningModelChosen {
        connection: AiConnectionId,
        model: &'a AiModelName,
        origin: &'a AiAddress,
    },
    MeaningModelBuiltIn {
        by: UserId,
    },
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
            Self::InstanceClaimed { by } => plain(A::InstanceClaimed, by.0),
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
            Self::UserDisabled { user } => plain(A::UserDisabled, user.0),
            Self::UserEnabled { user } => plain(A::UserEnabled, user.0),
            Self::UserDeleted { user } => plain(A::UserDeleted, user.0),
            Self::UserMadeAdmin { user } => plain(A::UserMadeAdmin, user.0),
            Self::UserAdminRemoved { user } => plain(A::UserAdminRemoved, user.0),
            Self::ResetLinkCreated { user } => plain(A::ResetLinkCreated, user.0),
            Self::PasswordReset { user } => plain(A::PasswordReset, user.0),
            Self::SsoAccountCreated { user } => plain(A::SsoAccountCreated, user.0),
            Self::SsoConnected { user } => plain(A::SsoConnected, user.0),
            Self::SsoDisconnected { user } => plain(A::SsoDisconnected, user.0),
            Self::SsoAccountGivenUp { user } => plain(A::SsoAccountGivenUp, user.0),
            Self::SsoAdminGranted { user } => plain(A::SsoAdminGranted, user.0),
            Self::SsoAdminRevoked { user } => plain(A::SsoAdminRevoked, user.0),
            Self::SsoAccountDisabled { user } => plain(A::SsoAccountDisabled, user.0),
            Self::SsoAccountEnabled { user } => plain(A::SsoAccountEnabled, user.0),
            Self::SsoRuleAdded { id, rule } => detailed(A::SsoRuleAdded, id.0, &rule.to_string()),
            Self::SsoRuleChanged { id, rule } => {
                detailed(A::SsoRuleChanged, id.0, &rule.to_string())
            }
            Self::SsoRuleRemoved { id, rule } => {
                detailed(A::SsoRuleRemoved, id.0, &rule.to_string())
            }
            Self::SsoRuleApplied { user, what } => detailed(A::SsoRuleApplied, user.0, what),
            Self::ScimSecretMade { by } => plain(A::ScimSecretMade, by.0),
            Self::ScimTurnedOff { by } => plain(A::ScimTurnedOff, by.0),
            Self::ScimHeldDecided {
                by,
                people,
                decision,
            } => {
                let what = match decision {
                    ScimDecision::Apply => "applied",
                    ScimDecision::Keep => "kept",
                };
                let whom = if people == 1 { "person" } else { "people" };
                detailed(A::ScimHeldDecided, by.0, &format!("{what} {people} {whom}"))
            }
            Self::AiConnectionAdded { id, name, origin } => {
                detailed(A::AiConnectionAdded, id.0, &at(name.as_str(), origin))
            }
            Self::AiConnectionChanged { id, name, origin } => {
                detailed(A::AiConnectionChanged, id.0, &at(name.as_str(), origin))
            }
            Self::AiConnectionKeyChanged { id, name } => {
                detailed(A::AiConnectionKeyChanged, id.0, name.as_str())
            }
            Self::AiConnectionDeleted { id, name } => {
                detailed(A::AiConnectionDeleted, id.0, name.as_str())
            }
            Self::MeaningModelChosen {
                connection,
                model,
                origin,
            } => {
                let detail = at(model.as_str(), origin);
                detailed(A::MeaningModelChosen, connection.0, &detail)
            }
            Self::MeaningModelBuiltIn { by } => plain(A::MeaningModelBuiltIn, by.0),
        }
    }
}
