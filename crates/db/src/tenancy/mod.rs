//! Workspaces and the people in them.

mod activity;
mod groups;
mod invite_accept;
mod invites;
mod member_rules;
mod members;
mod page_invites;
mod tokens;
mod workspaces;

pub use activity::{ActivityLine, Intent, NewReads};
pub(crate) use activity::{mark_done, note_done, note_old_place};
pub(crate) use groups::NO_GROUP;
pub use invite_accept::Invitee;
pub(crate) use invites::end_all_invites_of;
pub(crate) use members::{NO_MEMBER, person};

pub(crate) use tokens::{TokensOf, end_tokens};

use crate::access::prune_page_invites;
use crate::public::end_links_of_people;
use crate::write::WorkspaceTx;
use crate::{DbError, Readers, WorkspaceAudit, WorkspaceSignal};

/// Reads every row of a list into its wire type.
pub(crate) fn read_all<Row, T>(rows: Vec<Row>) -> Result<Vec<T>, DbError>
where
    T: TryFrom<Row, Error = DbError>,
{
    rows.into_iter().map(T::try_from).collect()
}

/// The last step of every change to members, roles and groups: ends the invites to pages and the public links that
/// rested on what somebody has lost, logs it, announces it, and commits. `readers` are those who may be able to open
/// other pages now; `None` for a change that is not about access.
async fn commit_people(
    mut tx: WorkspaceTx,
    readers: Option<Readers>,
    entry: &WorkspaceAudit<'_>,
) -> Result<(), DbError> {
    prune_page_invites(&mut tx).await?;
    tx.audit(entry).await?;
    tx.signal(WorkspaceSignal::MembersChanged);
    if let Some(readers) = readers {
        end_links_of_people(&mut tx, &readers).await?;
        tx.access_changed(readers);
    }
    tx.commit().await
}
