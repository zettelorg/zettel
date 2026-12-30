//! What a change of the rules would do, without doing it.
//!
//! It is worked out by the same code that decides it later (`decide.rs`), for the groups that the provider named last for
//! each person. It is all that the rules do in that workspace from the change on, also if a rule that was there before
//! has not done it yet: whoever says yes says it to everything that happens then.

use std::collections::BTreeSet;

use sha2::{Digest as _, Sha256};
use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{
    ApiErrorCode, DisplayName, GroupFill, SsoRule, SsoRuleEdit, SsoRuleEffect, SsoRuleOutcome,
    SsoRulePlace, SsoRulePreview, UserId, WorkspaceRole,
};

use super::apply::{Follower, Plan};
use super::decide::{EVERYONE, KnownGroups, Shift, Standing, Step, highest};
use super::rows::{Place, places_of};
use super::stored::{AllRules, slug_of};
use crate::codec::decode;
use crate::{DbError, Refusal};

/// How many are shown.
const MOST: usize = 200;

/// More than this would hold up everybody else who writes in the workspace.
const MOST_AT_ONCE: usize = 500;

const TOO_MANY_PEOPLE: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "this would change more than 500 things at once: set it in the settings of the server, where it counts person by person",
);

/// A change, with the rule that it is about and all rules after it.
pub(super) struct Change<'a> {
    pub(super) edit: &'a SsoRuleEdit,
    pub(super) about: &'a SsoRule,
    pub(super) after: &'a AllRules,
    /// Whoever makes a workspace along with a rule. They own it, whatever their groups are.
    pub(super) maker: Option<UserId>,
}

#[derive(sqlx::FromRow)]
pub(super) struct PersonRow {
    pub(super) id: Uuid,
    pub(super) display_name: String,
    provider_groups: Option<Vec<String>>,
    old_groups: Vec<String>,
}

impl PersonRow {
    pub(super) fn groups(&self) -> Option<KnownGroups<'_>> {
        let names = self.provider_groups.as_deref()?;
        Some(KnownGroups::stored(names, &self.old_groups))
    }
}

/// Everybody who is connected to the provider and can sign in.
pub(super) async fn connected(
    conn: &mut PgConnection,
    issuer: &str,
) -> Result<Vec<PersonRow>, DbError> {
    Ok(sqlx::query_as(
        "SELECT u.id, u.display_name, i.provider_groups, i.old_groups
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

async fn effects(
    conn: &mut PgConnection,
    change: &Change<'_>,
    people: &[PersonRow],
) -> Result<Vec<SsoRuleEffect>, DbError> {
    let (slug, rules) = (slug_of(change.about), change.after.rules());
    let users: Vec<UserId> = people.iter().map(|person| UserId(person.id)).collect();
    let places = places_of(conn, &users, &[slug], rules).await?;
    let nowhere = Place::nowhere();
    let mut effects = Vec::new();
    for person in people {
        let user = UserId(person.id);
        let place = match change.maker {
            Some(maker) if maker == user => None,
            Some(_) => Some(&nowhere),
            None => places.get(&person.id).and_then(|it| it.get(slug.as_str())),
        };
        let Some(place) = place else { continue };
        let plan = Follower::new(user, person.groups(), slug, rules).plan(place);
        let name: DisplayName = decode(person.display_name.clone())?;
        let outcomes = outcomes(&plan, place).into_iter();
        effects.extend(outcomes.map(|outcome| SsoRuleEffect {
            user_id: user,
            display_name: name.clone(),
            outcome,
        }));
    }
    // By name already.
    effects.sort_by_key(|effect| !takes_away(&effect.outcome));
    Ok(effects)
}

/// What a yes is for: the change, where it leads, and what it does, in an order of its own.
pub(super) fn seen(
    (edit, about): (&SsoRuleEdit, &SsoRule),
    place: SsoRulePlace,
    effects: &[SsoRuleEffect],
) -> String {
    let mut lines: Vec<String> = effects.iter().map(|it| format!("{it:?}")).collect();
    lines.sort();
    let all = format!("{edit:?} {about:?} {place:?} {lines:?}");
    // Half of it tells two of them apart as well, and does not look like a secret.
    hex::encode(&Sha256::digest(all)[..16])
}

/// For how many of them the rules about this workspace will have more to say, once their groups are known.
fn unknown(people: &[PersonRow], change: &Change<'_>) -> usize {
    let slug = slug_of(change.about);
    let rules = change.after.rules();
    let of_workspace = rules.workspaces.iter().filter(|it| it.workspace == *slug);
    let of_groups = rules.groups.iter().filter(|it| it.workspace == *slug);
    let mut groups = of_workspace
        .map(|it| &it.group)
        .chain(of_groups.map(|it| &it.group));
    if groups.all(|group| group == EVERYONE) {
        return 0;
    }
    let is_unknown = |person: &&PersonRow| person.provider_groups.is_none();
    people.iter().filter(is_unknown).count()
}

/// See [`SsoRulePreview`].
pub(super) async fn preview(
    conn: &mut PgConnection,
    change: &Change<'_>,
) -> Result<SsoRulePreview, DbError> {
    let people = connected(&mut *conn, change.after.rules().issuer).await?;
    let place = match change.maker {
        Some(_) => SsoRulePlace::WillBeMade,
        None => place_of(&mut *conn, change.about).await?,
    };
    let mut effects = effects(conn, change, &people).await?;
    if effects.len() > MOST_AT_ONCE {
        return Err(TOO_MANY_PEOPLE.into());
    }
    // All of them count, also those that are not shown.
    let seen = seen((change.edit, change.about), place, &effects);
    let count = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
    let effect_count = count(effects.len());
    let affected: BTreeSet<Uuid> = effects.iter().map(|effect| effect.user_id.0).collect();
    effects.truncate(MOST);
    Ok(SsoRulePreview {
        seen,
        place,
        effects,
        effect_count,
        people_count: count(affected.len()),
        unknown: count(unknown(&people, change)),
    })
}
