//! What a change of the rules would do, without doing it.
//!
//! It is worked out by the same code that does it (`decide.rs`), for the groups that the provider named last for each
//! person. Those can have changed since, and so nothing is given or taken because of them: when a change is stored,
//! the provider is asked about everybody again.

use sha2::{Digest as _, Sha256};
use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{
    DisplayName, GroupFill, SsoRule, SsoRuleEdit, SsoRuleEffect, SsoRuleOutcome, SsoRulePlace,
    SsoRulePreview, UserId, WorkspaceRole,
};

use super::GroupRules;
use super::apply::{Follower, Plan};
use super::decide::{KnownGroups, Shift, Standing, Step, highest};
use super::rows::{Place, places};
use super::stored::{AllRules, slug_of};
use crate::DbError;
use crate::codec::decode;

/// How many are shown.
const MOST: usize = 200;

/// The rules before a change and after it, and the one that it is about.
pub(super) struct Change<'a> {
    pub(super) edit: &'a SsoRuleEdit,
    pub(super) about: &'a SsoRule,
    pub(super) before: &'a AllRules,
    pub(super) after: &'a AllRules,
    /// Whoever makes a workspace along with a rule. They own it, whatever their groups are.
    pub(super) maker: Option<UserId>,
}

#[derive(sqlx::FromRow)]
struct PersonRow {
    id: Uuid,
    display_name: String,
    provider_groups: Option<Vec<String>>,
}

/// Everybody who is connected to the provider and can sign in.
async fn people(conn: &mut PgConnection, issuer: &str) -> Result<Vec<PersonRow>, DbError> {
    Ok(sqlx::query_as(
        "SELECT u.id, u.display_name, i.provider_groups
           FROM identities i JOIN users u ON u.id = i.user_id AND u.disabled_at IS NULL
          WHERE i.issuer = $1 ORDER BY lower(u.display_name), u.id",
    )
    .bind(issuer)
    .fetch_all(conn)
    .await?)
}

/// Whether the place is there that a rule leads to.
pub(super) async fn place_of(
    conn: &mut PgConnection,
    rule: &SsoRule,
) -> Result<SsoRulePlace, DbError> {
    let group = match rule {
        SsoRule::Workspace { .. } => None,
        SsoRule::Group { rule } => Some(rule.fills.as_str()),
    };
    let found: Option<bool> = sqlx::query_scalar(
        "SELECT $2::text IS NULL OR EXISTS (SELECT 1 FROM groups g WHERE g.workspace_id = w.id AND g.name = $2)
           FROM workspaces w WHERE w.slug = $1 AND w.deleted_at IS NULL",
    )
    .bind(slug_of(rule).as_str())
    .bind(group)
    .fetch_optional(conn)
    .await?;
    Ok(match found {
        None => SsoRulePlace::NoWorkspace,
        Some(false) => SsoRulePlace::NoGroup,
        Some(true) => SsoRulePlace::There,
    })
}

fn outcomes(plan: &Plan<'_>, place: &Place) -> Vec<SsoRuleOutcome> {
    let mut outcomes = Vec::new();
    match &plan.step {
        Step::Nothing | Step::Give(_, None) => {}
        Step::Join(given) => outcomes.extend(highest(given).map(|given| SsoRuleOutcome::Joins {
            role: given.role.into(),
        })),
        Step::Give(_, Some(given)) => outcomes.push(SsoRuleOutcome::GetsRole {
            from: match &place.standing {
                Standing::ByRules(role, _) => *role,
                Standing::Stranger | Standing::ByHand => WorkspaceRole::Guest,
            },
            to: given.role.into(),
        }),
        Step::TakeOut(_) => outcomes.push(SsoRuleOutcome::Leaves),
    }
    for (_, GroupFill { fills, .. }, shift) in &plan.shifts {
        let group = fills.clone();
        match shift {
            Shift::Nothing => {}
            Shift::In(_) => outcomes.push(SsoRuleOutcome::JoinsGroup { group }),
            Shift::Out(_) => outcomes.push(SsoRuleOutcome::LeavesGroup { group }),
        }
    }
    outcomes
}

fn takes_away(outcome: &SsoRuleOutcome) -> bool {
    match outcome {
        SsoRuleOutcome::Leaves | SsoRuleOutcome::LeavesGroup { .. } => true,
        SsoRuleOutcome::GetsRole { from, to } => to < from,
        SsoRuleOutcome::Joins { .. } | SsoRuleOutcome::JoinsGroup { .. } => false,
    }
}

/// What the rules after the change do that those before it would not have done.
async fn effects(
    conn: &mut PgConnection,
    change: &Change<'_>,
    people: &[PersonRow],
) -> Result<Vec<SsoRuleEffect>, DbError> {
    let slug = slug_of(change.about);
    let (before, after) = (change.before.rules(), change.after.rules());
    // The places have to be there for the groups that either names.
    let fills = [before.groups, after.groups].concat();
    let both = GroupRules {
        groups: &fills,
        ..after
    };
    let mut effects = Vec::new();
    for person in people {
        let groups = person.provider_groups.as_deref().and_then(KnownGroups::new);
        let user = UserId(person.id);
        if groups.is_none() || change.maker == Some(user) {
            continue;
        }
        let place = if change.maker.is_some() {
            Some(Place::nowhere())
        } else {
            places(&mut *conn, user, &[slug], both)
                .await?
                .remove(slug.as_str())
        };
        let Some(place) = place else { continue };
        let plan = Follower::new(user, groups, slug, after).plan(&place);
        if plan == Follower::new(user, groups, slug, before).plan(&place) {
            continue;
        }
        let name: DisplayName = decode(person.display_name.clone())?;
        effects.extend(
            outcomes(&plan, &place)
                .into_iter()
                .map(|outcome| SsoRuleEffect {
                    user_id: user,
                    display_name: name.clone(),
                    outcome,
                }),
        );
    }
    // By name already.
    effects.sort_by_key(|effect| !takes_away(&effect.outcome));
    Ok(effects)
}

/// See [`SsoRulePreview`].
pub(super) async fn preview(
    conn: &mut PgConnection,
    change: &Change<'_>,
) -> Result<SsoRulePreview, DbError> {
    let people = people(&mut *conn, change.after.rules().issuer).await?;
    let place = match change.maker {
        Some(_) => SsoRulePlace::WillBeMade,
        None => place_of(&mut *conn, change.about).await?,
    };
    let mut effects = effects(conn, change, &people).await?;
    // All of them count, also those that are not shown.
    let seen = format!("{:?} {place:?} {effects:?}", change.edit);
    let count = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
    let effect_count = count(effects.len());
    effects.truncate(MOST);
    let unknown = people.iter().filter(|person| {
        let groups = person.provider_groups.as_deref();
        groups.and_then(KnownGroups::new).is_none()
    });
    Ok(SsoRulePreview {
        // Half of it tells two of them apart as well, and does not look like a secret.
        seen: hex::encode(&Sha256::digest(seen)[..16]),
        place,
        effects,
        effect_count,
        unknown: count(unknown.count()),
    })
}
