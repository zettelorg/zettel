//! Doing in one workspace what was decided for one person.

use zettel_api::{GroupFill, GroupId, GroupRule, UserId, WorkspaceId, WorkspaceSlug};

use super::GroupRules;
use super::decide::{Given, KnownGroups, Shift, Standing, Step, decide, highest, shift};
use super::rows::{Place, is_connected, is_said_last, places, store};
use crate::identity::locks::lock_enabled;
use crate::once::Unnamed;
use crate::tenancy::{LetInBy, finish_people, give_role, put_in_group, take_from_group, take_out};
use crate::write::{LockedTx, WorkspaceTx, retry};
use crate::{Actor, Db, DbError, InstanceAudit, Readers, Refusal, WorkspaceAudit};

/// Somebody who signs in, with the workspace that is looked at and the rules about it.
#[derive(Debug)]
pub(super) struct Follower<'a> {
    user: UserId,
    groups: Option<KnownGroups<'a>>,
    slug: &'a WorkspaceSlug,
    /// All of them.
    rules: GroupRules<'a>,
    joins: Vec<&'a GroupRule>,
    fills: Vec<&'a GroupFill>,
}

/// What has to be done, in this order.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Plan<'a> {
    pub(super) step: Step,
    pub(super) shifts: Vec<(GroupId, &'a GroupFill, Shift)>,
}

/// Whether anybody else can see what was done.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Seen {
    No,
    Yes,
}

impl Plan<'_> {
    pub(super) fn is_empty(&self) -> bool {
        self.step == Step::Nothing && self.shifts.is_empty()
    }
}

impl<'a> Follower<'a> {
    pub(super) fn new(
        user: UserId,
        groups: Option<KnownGroups<'a>>,
        slug: &'a WorkspaceSlug,
        rules: GroupRules<'a>,
    ) -> Self {
        let joins = rules.workspaces.iter();
        let fills = rules.groups.iter();
        Self {
            user,
            groups,
            slug,
            rules,
            joins: joins.filter(|rule| rule.workspace == *slug).collect(),
            fills: fills.filter(|rule| rule.workspace == *slug).collect(),
        }
    }

    /// The rules for groups that this workspace does not have.
    pub(super) fn missing(&self, place: &Place) -> impl Iterator<Item = GroupFill> {
        let is_missing = |rule: &&&GroupFill| !place.seats.contains_key(rule.fills.as_str());
        self.fills
            .iter()
            .filter(is_missing)
            .map(|&rule| rule.clone())
    }

    pub(super) fn plan(&self, place: &Place) -> Plan<'a> {
        let step = decide(&place.standing, &self.joins, self.groups);
        let is_member = match (&step, &place.standing) {
            (Step::TakeOut(_), _) | (Step::Nothing | Step::Give(..), Standing::Stranger) => false,
            (Step::Join(_), _)
            | (Step::Nothing | Step::Give(..), Standing::ByHand | Standing::ByRules(..)) => true,
        };
        let shifts = if is_member {
            self.shifts(place)
        } else {
            // Whoever leaves the workspace leaves its groups with it.
            Vec::new()
        };
        Plan { step, shifts }
    }

    fn shifts(&self, place: &Place) -> Vec<(GroupId, &'a GroupFill, Shift)> {
        let mut shifts = Vec::new();
        for (name, (group, seat)) in &place.seats {
            let fills: Vec<&GroupFill> = self
                .fills
                .iter()
                .copied()
                .filter(|rule| rule.fills.as_str() == name)
                .collect();
            let shift = shift(seat, &fills, self.groups);
            match (&shift, fills.first()) {
                (Shift::Nothing, _) | (_, None) => {}
                (Shift::In(_) | Shift::Out(_), Some(rule)) => shifts.push((*group, *rule, shift)),
            }
        }
        shifts
    }

    /// The rule that gave this, as it was then.
    fn rule(&self, given: &Given) -> GroupRule {
        GroupRule {
            group: given.group.clone(),
            workspace: self.slug.clone(),
            role: given.role,
            effect: given.effect,
        }
    }
}

impl Db {
    pub(super) async fn follow_in(
        &self,
        follower: &Follower<'_>,
        seen: &Place,
    ) -> Result<(), DbError> {
        if follower.plan(seen).is_empty() {
            return Ok(());
        }
        retry(|| self.follow_in_once(follower, seen.workspace)).await
    }

    /// Another sign-in, or an admin, may have been faster, and the workspace may be deleted by now.
    async fn follow_in_once(
        &self,
        follower: &Follower<'_>,
        workspace: WorkspaceId,
    ) -> Result<(), DbError> {
        let tx = match self.write_as_invitee(workspace, Unnamed::SigningIn).await {
            Err(DbError::Refused(Refusal::NO_WORKSPACE)) => return Ok(()),
            tx => tx?,
        };
        match follower.follow(tx).await? {
            Followed::Nothing(_) => Ok(()),
            Followed::Done(tx) => tx.commit().await,
        }
    }
}

/// The transaction that somebody was looked at in, after that.
pub(super) enum Followed {
    Nothing(Box<LockedTx>),
    /// It goes on in their name.
    Done(Box<WorkspaceTx>),
}

impl Follower<'_> {
    /// Decides under the workspace's lock, and does it. The caller commits.
    pub(super) async fn follow(&self, mut tx: LockedTx) -> Result<Followed, DbError> {
        // Whoever disconnects their account locks it too. After that, no rule gives them anything.
        let (user, issuer) = (self.user, self.rules.issuer);
        let is_theirs = lock_enabled(tx.conn(), user).await?
            && is_connected(tx.conn(), user, issuer).await?
            // If the provider has named other groups since, whoever heard that looks at the rules too.
            && is_said_last(tx.conn(), user, issuer, self.groups).await?;
        if !is_theirs {
            return Ok(Followed::Nothing(Box::new(tx)));
        }
        let found = places(tx.conn(), user, &[self.slug], self.rules).await?;
        let plan = found.get(self.slug.as_str()).map(|place| self.plan(place));
        match plan {
            Some(plan) if !plan.is_empty() => {
                Ok(Followed::Done(Box::new(self.carry_out(tx, &plan).await?)))
            }
            Some(_) | None => Ok(Followed::Nothing(Box::new(tx))),
        }
    }

    async fn carry_out(&self, tx: LockedTx, plan: &Plan<'_>) -> Result<WorkspaceTx, DbError> {
        let user = self.user;
        let mut tx = match &plan.step {
            Step::Join(given) => self.join(tx, given).await?,
            Step::Nothing | Step::Give(..) | Step::TakeOut(_) => tx.go_on_as(user).await?,
        };
        let mut seen = match &plan.step {
            // Whoever joins is announced already.
            Step::Nothing | Step::Join(_) => Seen::No,
            Step::Give(given, new) => self.give(&mut tx, given, new.as_ref()).await?,
            Step::TakeOut(last) => {
                take_out(&mut tx, user).await?;
                let rule = &self.rule(last);
                tx.audit(&WorkspaceAudit::MemberRemovedByGroup { user, rule })
                    .await?;
                Seen::Yes
            }
        };
        for what in self.done(plan) {
            InstanceAudit::SsoRuleApplied { user, what: &what }
                .record(tx.conn(), Actor::Account(user))
                .await?;
        }
        for (group, rule, shift) in &plan.shifts {
            self.shift(&mut tx, *group, rule, shift).await?;
            seen = Seen::Yes;
        }
        match seen {
            Seen::Yes => finish_people(&mut tx, Some(Readers::People(vec![user]))).await?,
            Seen::No => {}
        }
        Ok(tx)
    }

    /// What the plan does, in words for the admins of the server, each with the rule that it is because of.
    fn done(&self, plan: &Plan<'_>) -> Vec<String> {
        let (slug, mut done) = (self.slug.as_str(), Vec::new());
        match &plan.step {
            Step::Nothing | Step::Give(_, None) => {}
            Step::Join(given) => done.extend(highest(given).map(|given| {
                let role = given.role.as_str();
                format!("joined {slug} as {role}, by the rule {}", self.rule(given))
            })),
            Step::Give(_, Some(given)) => {
                let role = given.role.as_str();
                done.push(format!(
                    "is {role} in {slug} now, by the rule {}",
                    self.rule(given)
                ));
            }
            Step::TakeOut(given) => {
                done.push(format!("left {slug}, by the rule {}", self.rule(given)))
            }
        }
        for (_, rule, shift) in &plan.shifts {
            let group = rule.fills.as_str();
            match shift {
                Shift::Nothing => {}
                Shift::In(provider) => done.push(format!(
                    "joined the group {group} of {slug}, by the rule {provider}={slug}:{group}"
                )),
                Shift::Out(provider) => done.push(format!(
                    "left the group {group} of {slug}, by the rule {provider}={slug}:{group}"
                )),
            }
        }
        done
    }

    async fn join(&self, tx: LockedTx, given: &[Given]) -> Result<WorkspaceTx, DbError> {
        let highest = highest(given).ok_or_else(|| {
            DbError::Internal(anyhow::anyhow!("rules that give nothing let somebody in"))
        })?;
        let rule = self.rule(highest);
        let mut tx = tx.join_by_group(self.user, rule.role.into(), &rule).await?;
        let workspace = tx.scope().workspace_id();
        store(tx.conn(), workspace, self.user, given).await?;
        Ok(tx)
    }

    async fn give(
        &self,
        tx: &mut WorkspaceTx,
        given: &[Given],
        new: Option<&Given>,
    ) -> Result<Seen, DbError> {
        let user = self.user;
        let (workspace, from) = (tx.scope().workspace_id(), tx.scope().shown_role());
        store(tx.conn(), workspace, user, given).await?;
        let Some(new) = new else {
            // They have what they had, only by another rule.
            return Ok(Seen::No);
        };
        let (rule, to) = (&self.rule(new), new.role.into());
        give_role(tx, user, (from, to), LetInBy::Rule).await?;
        let entry = WorkspaceAudit::MemberRoleChangedByGroup {
            user,
            from,
            to,
            rule,
        };
        tx.audit(&entry).await?;
        Ok(Seen::Yes)
    }

    /// `rule` is one that fills the group. The log says which group of the provider it was.
    async fn shift(
        &self,
        tx: &mut WorkspaceTx,
        group: GroupId,
        rule: &GroupFill,
        shift: &Shift,
    ) -> Result<(), DbError> {
        let user = self.user;
        let of = |provider: &String| GroupFill {
            group: provider.clone(),
            ..rule.clone()
        };
        match shift {
            Shift::Nothing => Ok(()),
            Shift::In(provider) => {
                put_in_group(tx, group, user, Some(provider)).await?;
                let rule = &of(provider);
                tx.audit(&WorkspaceAudit::GroupMemberAddedByGroup { user, rule })
                    .await
            }
            Shift::Out(provider) => {
                take_from_group(tx, group, user).await?;
                let rule = &of(provider);
                tx.audit(&WorkspaceAudit::GroupMemberRemovedByGroup { user, rule })
                    .await
            }
        }
    }
}
