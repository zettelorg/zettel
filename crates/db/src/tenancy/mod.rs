//! Workspaces and the people in them.

mod activity;
mod all_workspaces;
mod groups;
mod invite_accept;
mod invites;
mod leaving;
mod member_rules;
mod members;
mod new_workspaces;
mod page_invites;
mod tokens;
mod workspaces;

pub use activity::{ActivityLine, NewReads};
pub(crate) use activity::{
    NotedValue, mark_done, note_done, note_old_place, note_swap, note_values,
};
pub(crate) use groups::{NO_GROUP, put_in_group, take_from_group};
pub use invite_accept::Invitee;
pub(crate) use invites::end_all_invites_of;
pub(crate) use leaving::Leaving;
pub(crate) use members::{NO_MEMBER, give_role, has_other_owners, person, take_out};
pub(crate) use new_workspaces::{LetInBy, keep_let_in};
pub use new_workspaces::{NewWorkspaceRules, WorkspaceMakers};

pub(crate) use tokens::{TokensOf, end_tokens};

use crate::access::prune_page_invites;
use crate::write::WorkspaceTx;
use crate::{DbError, Readers, WorkspaceAudit, WorkspaceSignal};

/// Reads every row of a list into its wire type.
pub(crate) fn read_all<Row, T>(rows: Vec<Row>) -> Result<Vec<T>, DbError>
where
    T: TryFrom<Row, Error = DbError>,
{
    rows.into_iter().map(T::try_from).collect()
}

/// The last step of every change to members, roles and groups: ends the invites to pages that rested on
/// what somebody has lost, logs it, announces it, and commits. `readers` are those who may be able to open
/// other pages now; `None` for a change that is not about access.
async fn commit_people(
    mut tx: WorkspaceTx,
    readers: Option<Readers>,
    entry: &WorkspaceAudit<'_>,
) -> Result<(), DbError> {
    finish_people(&mut tx, readers).await?;
    tx.audit(entry).await?;
    tx.commit().await
}

/// The part of [`commit_people`] that is done once, for a change that has several lines in the log.
pub(crate) async fn finish_people(
    tx: &mut WorkspaceTx,
    readers: Option<Readers>,
) -> Result<(), DbError> {
    prune_page_invites(tx).await?;
    tx.signal(WorkspaceSignal::MembersChanged);
    if let Some(readers) = readers {
        tx.access_changed(readers);
    }
    Ok(())
}
