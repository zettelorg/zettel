//! Doing what a change of the rules does, and telling it.
//!
//! What was done is not what somebody meant to do: it is read from the tables, before and after, for every member of the
//! workspace. The preview is worked out without any of this (`preview.rs`), so a mistake in one of the two makes them differ,
//! and then the change is refused as a whole.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{
    DisplayName, GroupName, SsoRuleEffect, SsoRuleOutcome, UserId, WorkspaceId, WorkspaceRole,
    WorkspaceSlug,
};

use super::GroupRules;
use super::apply::{Followed, Follower};
use super::decide::KnownGroups;
use super::preview::connected;
use super::rows::places_of;
use crate::DbError;
use crate::codec::decode;
use crate::write::LockedTx;

/// What a member has that a rule can give.
#[derive(Debug, PartialEq, Eq)]
struct Has {
    role: WorkspaceRole,
    groups: BTreeSet<String>,
}

/// Every member of a workspace.
type Members = BTreeMap<Uuid, Has>;

async fn members(conn: &mut PgConnection, workspace: WorkspaceId) -> Result<Members, DbError> {
    let rows: Vec<(Uuid, String, Vec<String>)> = sqlx::query_as(
        "SELECT m.user_id, m.role, array(SELECT g.name FROM group_members gm
                                           JOIN groups g ON g.workspace_id = gm.workspace_id AND g.id = gm.group_id
                                          WHERE gm.workspace_id = m.workspace_id AND gm.user_id = m.user_id)
           FROM memberships m WHERE m.workspace_id = $1",
    )
    .bind(workspace.0)
    .fetch_all(conn)
    .await?;
    let members = rows.into_iter().map(|(user, role, groups)| {
        let groups = groups.into_iter().collect();
        let role = decode(role.as_str())?;
        Ok((user, Has { role, groups }))
    });
    members.collect()
}

/// What became of one person.
fn outcomes(before: Option<&Has>, after: Option<&Has>) -> Result<Vec<SsoRuleOutcome>, DbError> {
    let none = BTreeSet::new();
    let mut outcomes = Vec::new();
    match (before, after) {
        (None, None) => {}
        (None, Some(now)) => outcomes.push(SsoRuleOutcome::Joins { role: now.role }),
        // Their groups went with it.
        (Some(_), None) => return Ok(vec![SsoRuleOutcome::Leaves]),
        (Some(was), Some(now)) if was.role != now.role => {
            let (from, to) = (was.role, now.role);
            outcomes.push(SsoRuleOutcome::GetsRole { from, to });
        }
        (Some(_), Some(_)) => {}
    }
    let was = before.map_or(&none, |has| &has.groups);
    let now = after.map_or(&none, |has| &has.groups);
    for name in was.symmetric_difference(now) {
        let group: GroupName = decode(name.clone())?;
        outcomes.push(if now.contains(name) {
            SsoRuleOutcome::JoinsGroup { group }
        } else {
            SsoRuleOutcome::LeavesGroup { group }
        });
    }
    Ok(outcomes)
}

async fn difference(
    conn: &mut PgConnection,
    before: &Members,
    after: &Members,
) -> Result<Vec<SsoRuleEffect>, DbError> {
    let everybody: BTreeSet<Uuid> = before.keys().chain(after.keys()).copied().collect();
    let changed = everybody
        .into_iter()
        .filter(|user| before.get(user) != after.get(user));
    let changed: Vec<Uuid> = changed.collect();
    let names: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, display_name FROM users WHERE id = ANY($1)")
            .bind(changed)
            .fetch_all(conn)
            .await?;
    let mut effects = Vec::new();
    for (user, name) in names {
        let display_name: DisplayName = decode(name)?;
        for outcome in outcomes(before.get(&user), after.get(&user))? {
            effects.push(SsoRuleEffect {
                user_id: UserId(user),
                display_name: display_name.clone(),
                outcome,
            });
        }
    }
    Ok(effects)
}

/// Brings what everybody who is connected has in the workspace in line with `rules`, by the groups that the provider named
/// last for each. Returns what that has changed for any member.
pub(super) async fn carry_out(
    mut tx: LockedTx,
    (workspace, slug): (WorkspaceId, &WorkspaceSlug),
    rules: GroupRules<'_>,
) -> Result<(LockedTx, Vec<SsoRuleEffect>), DbError> {
    let before = members(tx.conn(), workspace).await?;
    let mut people = connected(tx.conn(), rules.issuer).await?;
    // Everybody who locks several accounts does it in this order.
    people.sort_by_key(|person| person.id);
    let users: Vec<UserId> = people.iter().map(|person| UserId(person.id)).collect();
    let places = places_of(tx.conn(), &users, &[slug], rules).await?;
    for person in &people {
        let groups = person.provider_groups.as_deref().and_then(KnownGroups::new);
        let follower = Follower::new(UserId(person.id), groups, slug, rules);
        let place = places.get(&person.id).and_then(|it| it.get(slug.as_str()));
        if place.is_none_or(|place| follower.plan(place).is_empty()) {
            continue;
        }
        tx = match follower.follow(tx).await? {
            Followed::Nothing(tx) => *tx,
            Followed::Done(tx) => tx.hand_over(),
        };
    }
    let after = members(tx.conn(), workspace).await?;
    let effects = difference(tx.conn(), &before, &after).await?;
    Ok((tx, effects))
}
