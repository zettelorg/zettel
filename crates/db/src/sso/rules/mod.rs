//! What somebody has because of their groups at the provider: `ZETTEL_OIDC_WORKSPACES` and `ZETTEL_OIDC_GROUPS`, and the
//! rules that admins of the server set in the browser (`stored.rs`).
//!
//! It is looked at each time they sign in there, and each time the server asks about them again (`asking`). What to do is
//! decided in `decide.rs`. It is done by the functions that an admin's click runs too, so it announces and closes the same.
//!
//! **A rule from the browser** counts beside those of the settings, unless they have one for the same group and place. It
//! is changed in two steps: what would happen is shown (`preview.rs`), and a yes counts for that and nothing else: the change
//! does it in its own transaction, reads from the tables what has changed (`happened.rs`), and takes all of it back if
//! that is anything else than what was shown (`edit.rs`).
//!
//! | What happens | What becomes of the rule, and of what it gave |
//! | --- | --- |
//! | it is set or changed | with the yes everybody who is connected gets or loses what the preview has said, by the groups that the provider named last. Then everybody is asked about soon, for what is newer there. Whoever cannot be asked about is looked at again when they next sign in |
//! | something moves between the look and the yes: a group, a person, a place, another admin | `conflict`, and nothing is changed |
//! | the rule is gone by then, or whoever says yes is no admin any more | `not_found`, `forbidden` |
//! | it is taken away | what it gave stays, and is changed by hand from then on |
//! | it makes its workspace | whoever says yes owns that. If somebody was faster: `slug_taken`, and there is no rule either |
//! | the workspace is deleted, or was never there | the rule does nothing and says so. Only an admin of the server makes one with this address, and then it counts |
//! | the group that it fills is not there | the same. While it is there, nobody renames or deletes it |
//! | the settings have the same rule after a new start | that one counts. When they lose it, the one from the browser counts again |
//! | another provider takes the place of this one | it is for the groups of that name there |
//! | the account of whoever set it goes | it stays |
//! | somebody was put in by hand, or is the last owner | nothing is taken from them (`decide.rs`) |

mod apply;
mod decide;
mod edit;
mod give_back;
mod happened;
mod preview;
mod rows;
mod stored;

use zettel_api::{GroupEffect, GroupFill, GroupRule, UserId, WorkspaceSlug};

use decide::EVERYONE;
pub use decide::KnownGroups;
pub(super) use edit::note_fills;
pub(super) use give_back::{Held, LAST_OWNER_FIRST, held};
pub(crate) use rows::keep_by_hand;
use rows::places;
pub(super) use rows::store_fills;

pub use stored::AllRules;

use crate::steps::in_time;
use crate::{Db, DbError};
use apply::Follower;

/// What the settings of the server say about groups of the provider.
#[derive(Debug, Clone, Copy)]
pub struct GroupRules<'a> {
    /// The provider whose groups they are about. Only somebody who is connected to it gets something by them.
    pub issuer: &'a str,
    /// Who joins which workspaces, no two for the same group and workspace.
    pub workspaces: &'a [GroupRule],
    /// Who is in which groups of workspaces.
    pub groups: &'a [GroupFill],
}

impl<'a> GroupRules<'a> {
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.workspaces.is_empty() && self.groups.is_empty()
    }

    /// Whether one of them is about some people and not about everyone, so that it matters who is in which group.
    #[must_use]
    pub fn name_a_group(self) -> bool {
        let of_workspaces = self.workspaces.iter().map(|rule| &rule.group);
        let mut groups = of_workspaces.chain(self.groups.iter().map(|rule| &rule.group));
        groups.any(|group| group != EVERYONE)
    }

    /// Whether one of them can take something away from somebody.
    #[must_use]
    pub fn take_away(self) -> bool {
        let follows = |rule: &GroupRule| rule.effect == GroupEffect::Follow;
        !self.groups.is_empty() || self.workspaces.iter().any(follows)
    }

    /// The workspaces that they name, each once.
    fn slugs(self) -> Vec<&'a WorkspaceSlug> {
        let mut slugs: Vec<&WorkspaceSlug> = Vec::new();
        let of_workspaces = self.workspaces.iter().map(|rule| &rule.workspace);
        for slug in of_workspaces.chain(self.groups.iter().map(|rule| &rule.workspace)) {
            if !slugs.contains(&slug) {
                slugs.push(slug);
            }
        }
        slugs
    }
}

/// What rules name and this server does not have. Somebody may have misspelt it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unknown {
    pub workspaces: Vec<WorkspaceSlug>,
    /// Rules for a group that a workspace does not have.
    pub groups: Vec<GroupFill>,
}

/// How often somebody is looked at again because a rule was changed at that moment.
const AGAIN: usize = 3;

impl Db {
    /// The same as [`Db::follow_groups`], with the rules in `settings` and those that were set in the browser. `all` are the
    /// ones that were there a moment ago. If an admin has changed one since, that change was about this person too, and
    /// this one may have come after it with the older rules: so they are looked at once more.
    ///
    /// # Errors
    ///
    /// As for [`Db::follow_groups`].
    pub async fn follow_all_rules(
        &self,
        user: UserId,
        (settings, all): (GroupRules<'_>, &AllRules),
        groups: Option<KnownGroups<'_>>,
    ) -> Result<Unknown, DbError> {
        let mut all = all.clone();
        let mut unknown = self.follow_groups(user, all.rules(), groups).await?;
        for _ in 0..AGAIN {
            let now = in_time(self.sso_rules_with(settings)).await?;
            if now == all {
                break;
            }
            all = now;
            unknown = self.follow_groups(user, all.rules(), groups).await?;
        }
        Ok(unknown)
    }

    /// Brings what `user` has in workspaces in line with their groups at the provider, as `rules` say. Returns
    /// what the rules name and nobody has made.
    ///
    /// `groups` is `None` if the provider did not say which groups they are in. Then only a rule for everyone
    /// lets them in where they are not, and nothing else changes.
    ///
    /// Each workspace is one transaction, and a step of its own. For somebody for whom nothing changes, which is the usual case, all of
    /// it are queries without a lock.
    ///
    /// # Errors
    ///
    /// Fails if a query fails. The other workspaces are in line all the same.
    pub async fn follow_groups(
        &self,
        user: UserId,
        rules: GroupRules<'_>,
        groups: Option<KnownGroups<'_>>,
    ) -> Result<Unknown, DbError> {
        let slugs = rules.slugs();
        let places = {
            let looks = async {
                let mut conn = self.pool.acquire().await?;
                places(&mut conn, user, &slugs, rules).await
            };
            in_time(looks).await?
        };
        let (mut unknown, mut done) = (Unknown::default(), Ok(()));
        for slug in slugs {
            let Some(place) = places.get(slug.as_str()) else {
                unknown.workspaces.push(slug.clone());
                continue;
            };
            let follower = Follower::new(user, groups, slug, rules);
            unknown.groups.extend(follower.missing(place));
            done = done.and(in_time(self.follow_in(&follower, place)).await);
        }
        done.map(|()| unknown)
    }
}
