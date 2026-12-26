//! Workspaces and the people in them.

mod groups;
mod invite_accept;
mod invites;
mod member_rules;
mod members;
mod tokens;
mod workspaces;

pub use invite_accept::Invitee;
pub(crate) use invites::end_all_invites_of;
pub(crate) use members::person;

use crate::write::WorkspaceTx;
use crate::{DbError, WorkspaceAudit, WorkspaceSignal};

/// Reads every row of a list into its wire type.
pub(crate) fn read_all<Row, T>(rows: Vec<Row>) -> Result<Vec<T>, DbError>
where
    T: TryFrom<Row, Error = DbError>,
{
    rows.into_iter().map(T::try_from).collect()
}

/// The last step of every change to members, roles and groups: logs it, announces that people and
/// what they can read may have changed, and commits.
async fn commit_people(mut tx: WorkspaceTx, entry: &WorkspaceAudit<'_>) -> Result<(), DbError> {
    tx.audit(entry).await?;
    tx.signal(WorkspaceSignal::MembersChanged);
    tx.signal(WorkspaceSignal::AccessChanged);
    tx.commit().await
}
