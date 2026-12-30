//! What the rules about one workspace do for one person. Without a database, so that a test can go through
//! every case.
//!
//! Each rule answers for what it gave itself, and nothing else. A rule that does not follow its group
//! ([`GroupEffect::Add`]) lets somebody in who is not in the workspace, and that is all it ever does: it changes no
//! role. One that follows ([`GroupEffect::Follow`]) gives its role for as long as the person is in the group.

use zettel_api::{GroupEffect, GroupFill, GroupRule, InviteRole, WorkspaceRole};

/// The groups that somebody is in, if the provider said so.
///
/// There is no such value for an empty list in an answer of the provider, nor for a claim that is missing or cannot be
/// read: all of them are also what a provider says that is set up wrongly, and nobody may lose anything because of that.
#[derive(Clone, Copy)]
pub struct KnownGroups<'a> {
    names: &'a [String],
    /// Those of them that are only known from before.
    old: &'a [String],
}

impl<'a> KnownGroups<'a> {
    /// `None` if there is no name in the list.
    #[must_use]
    pub fn new(names: &'a [String]) -> Option<Self> {
        let is_name = |name: &String| !name.trim().is_empty();
        names
            .iter()
            .any(is_name)
            .then_some(Self { names, old: &[] })
    }

    /// What was stored about somebody. That they are in none is only ever written down because the provider has said it with
    /// its own list, group by group (`sso/scim`), and never because an answer named none. So it takes away what a group gave.
    ///
    /// Nobody has said for a while that they are in one of `old`. What it gave stays, and it gives nothing new.
    #[must_use]
    pub fn stored(names: &'a [String], old: &'a [String]) -> Self {
        Self { names, old }
    }

    pub(super) fn names(self) -> &'a [String] {
        self.names
    }

    /// Character for character: a name that only looks the same is another group.
    fn has(self, group: &str) -> bool {
        self.names.iter().any(|name| name == group)
    }

    fn is_old(self, group: &str) -> bool {
        self.old.iter().any(|name| name == group)
    }
}

/// Without the names, so that it can be logged.
impl std::fmt::Debug for KnownGroups<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "KnownGroups({}, {})", self.names.len(), self.old.len())
    }
}

/// In the place of a group: whoever signs in.
pub(super) const EVERYONE: &str = "*";

/// Whether a rule for `group` is about somebody in `groups`.
pub(super) fn fits(group: &str, groups: Option<KnownGroups<'_>>) -> bool {
    group == EVERYONE || groups.is_some_and(|groups| groups.has(group))
}

/// Whether such a rule may give them something that they do not have.
fn gives(group: &str, groups: Option<KnownGroups<'_>>) -> bool {
    fits(group, groups) && !groups.is_some_and(|groups| groups.is_old(group))
}

/// What one rule has given somebody.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Given {
    pub(super) group: String,
    pub(super) role: InviteRole,
    pub(super) effect: GroupEffect,
}

impl Given {
    pub(super) fn by(rule: &GroupRule) -> Self {
        Self {
            group: rule.group.clone(),
            role: rule.role,
            effect: rule.effect,
        }
    }

    /// The same with this role, if that is less.
    fn at_most(self, role: WorkspaceRole) -> Self {
        let most = match role {
            WorkspaceRole::Guest => InviteRole::Guest,
            WorkspaceRole::Member => InviteRole::Member,
            WorkspaceRole::Admin | WorkspaceRole::Owner => InviteRole::Admin,
        };
        if role < WorkspaceRole::from(self.role) {
            Self { role: most, ..self }
        } else {
            self
        }
    }
}

/// Where somebody stands in a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Standing {
    Stranger,
    /// Somebody in the workspace made them a member, or gave them the role that they have.
    ByHand,
    /// Rules did, these. There is at least one.
    ByRules(WorkspaceRole, Vec<Given>),
}

/// What has to be done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Step {
    Nothing,
    /// Makes them a member with the highest of these.
    Join(Vec<Given>),
    /// Puts these in the place of what was given before, and gives the role of the second, if there is one.
    Give(Vec<Given>, Option<Given>),
    /// Takes them out, because the last thing that was given is gone: this.
    TakeOut(Given),
}

/// The one that decides about the role: the first of the highest.
pub(super) fn highest(given: &[Given]) -> Option<&Given> {
    given
        .iter()
        .rev()
        .max_by_key(|given| WorkspaceRole::from(given.role))
}

/// `rules` are those about the workspace, no two for the same group.
pub(super) fn decide(
    standing: &Standing,
    rules: &[&GroupRule],
    groups: Option<KnownGroups<'_>>,
) -> Step {
    match (standing, groups) {
        (Standing::Stranger, _) => {
            let fitting = rules.iter().filter(|rule| gives(&rule.group, groups));
            let given: Vec<_> = fitting.map(|rule| Given::by(rule)).collect();
            if given.is_empty() {
                Step::Nothing
            } else {
                Step::Join(given)
            }
        }
        // Whoever is an owner was made one by hand, whatever let them in: no rule gives that role. So no
        // rule takes the last owner away.
        (Standing::ByHand | Standing::ByRules(WorkspaceRole::Owner, _), _)
        | (Standing::ByRules(..), None) => Step::Nothing,
        (Standing::ByRules(role, before), Some(groups)) => follow(*role, before, rules, groups),
    }
}

fn follow(
    role: WorkspaceRole,
    before: &[Given],
    rules: &[&GroupRule],
    groups: KnownGroups<'_>,
) -> Step {
    let fitting = |effect| {
        let some = rules.iter().filter(move |rule| rule.effect == effect);
        let some = some.filter(|rule| fits(&rule.group, Some(groups)));
        // By a group that is only known from before they have what they had, and no more.
        let some = some.filter_map(|rule| {
            let given = Given::by(rule);
            if effect == GroupEffect::Add || !groups.is_old(&rule.group) {
                return Some(given);
            }
            let had = before.iter().find(|had| had.group == rule.group)?;
            Some(given.at_most(had.role.into()))
        });
        some.collect::<Vec<_>>()
    };
    let followed = fitting(GroupEffect::Follow);
    let mut now = given_now(before, rules, &followed);
    if now.is_empty() {
        // Another rule would let them in, so they need not go. It gives them no more than they have.
        let others = fitting(GroupEffect::Add).into_iter();
        now.extend(others.map(|given| given.at_most(role)));
    }
    now.sort_by(|a, b| a.group.cmp(&b.group));
    let change = new_role(role, before, &followed, &now);
    match highest(before) {
        Some(last) if now.is_empty() => Step::TakeOut(last.clone()),
        Some(_) | None if now == before && change.is_none() => Step::Nothing,
        Some(_) | None => Step::Give(now, change),
    }
}

/// The line that gives them another role than `role`, the one that they have.
///
/// Only a rule that follows its group ever changes a role: up, if it gives more, and down, when it takes back what it
/// had given. One that does not follow changes no role, whoever has set it, and makes nobody an admin again who is
/// one no more.
fn new_role(
    role: WorkspaceRole,
    before: &[Given],
    followed: &[Given],
    now: &[Given],
) -> Option<Given> {
    let of = |given: &Given| WorkspaceRole::from(given.role);
    if let Some(more) = highest(followed).filter(|given| of(given) > role) {
        return Some(more.clone());
    }
    let is_still_given = |old: &Given| {
        let mut same = now.iter().filter(|new| new.group == old.group);
        same.any(|new| of(new) >= of(old))
    };
    if before.iter().all(is_still_given) {
        return None;
    }
    highest(now).filter(|given| of(given) < role).cloned()
}

/// What rules that follow give now, and what is left of what others gave.
fn given_now(before: &[Given], rules: &[&GroupRule], followed: &[Given]) -> Vec<Given> {
    let rule_for = |group: &str| rules.iter().find(|rule| rule.group == group);
    let left = before.iter().filter_map(|given| {
        match (rule_for(&given.group).map(|rule| rule.effect), given.effect) {
            (Some(GroupEffect::Follow), _) => None,
            (Some(GroupEffect::Add), _) | (None, GroupEffect::Add) => Some(Given {
                effect: GroupEffect::Add,
                ..given.clone()
            }),
            // Its rule is gone from the settings. The group may have another name now, and then the rule with that
            // name is what they have to follow, or they would never lose what the old one gave.
            (None, GroupEffect::Follow) => followed.is_empty().then(|| given.clone()),
        }
    });
    followed.iter().cloned().chain(left).collect()
}

/// Whether somebody is in a group of the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Seat {
    Free,
    ByHand,
    /// Because they were in this group of the provider.
    ByRule(String),
}

/// What has to be done about a group of the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Shift {
    Nothing,
    /// Because of this group of the provider.
    In(String),
    /// They were in it because of this one.
    Out(String),
}

/// `rules` are those that fill the group. There is no other way into it while there is one, so any of them keeps
/// somebody in it whom another one had put there.
pub(super) fn shift(seat: &Seat, rules: &[&GroupFill], groups: Option<KnownGroups<'_>>) -> Shift {
    let fitting = rules.iter().find(|rule| fits(&rule.group, groups));
    let giving = rules.iter().find(|rule| gives(&rule.group, groups));
    if let (Seat::Free, Some(rule)) = (seat, giving) {
        return Shift::In(rule.group.clone());
    }
    match (seat, fitting, groups) {
        (Seat::ByRule(group), None, Some(_)) => Shift::Out(group.clone()),
        (Seat::Free, _, _)
        | (Seat::ByHand, _, _)
        | (Seat::ByRule(_), Some(_), _)
        | (Seat::ByRule(_), None, None) => Shift::Nothing,
    }
}

#[cfg(test)]
#[path = "decide_tests.rs"]
mod tests;
