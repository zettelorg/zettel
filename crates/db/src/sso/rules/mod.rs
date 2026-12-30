//! What somebody has because of their groups at the provider: `ZETTEL_OIDC_WORKSPACES` and `ZETTEL_OIDC_GROUPS`.
//!
//! It is looked at each time they sign in there, and each time the server asks about them again (`asking`). What to do is decided in `decide.rs`. It is
//! done by the functions that an admin's click runs too, so it announces and closes the same.

mod apply;
mod decide;
mod give_back;
mod rows;

use zettel_api::{GroupEffect, GroupFill, GroupRule, UserId, WorkspaceSlug};

use decide::EVERYONE;
pub use decide::KnownGroups;
pub(super) use give_back::{Held, LAST_OWNER_FIRST, held};
pub(crate) use rows::keep_by_hand;
use rows::places;
pub(super) use rows::store_fills;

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

impl Db {
    /// Brings what `user` has in workspaces in line with their groups at the provider, as `rules` say. Returns
    /// what the rules name and nobody has made.
    ///
    /// `groups` is `None` if the provider did not say which groups they are in. Then only a rule for everyone
    /// lets them in where they are not, and nothing else changes.
    ///
    /// Each workspace is one transaction. For somebody for whom nothing changes, which is the usual case, all of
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
            let mut conn = self.pool.acquire().await?;
            places(&mut conn, user, &slugs, rules).await?
        };
        let (mut unknown, mut done) = (Unknown::default(), Ok(()));
        for slug in slugs {
            let Some(place) = places.get(slug.as_str()) else {
                unknown.workspaces.push(slug.clone());
                continue;
            };
            let follower = Follower::new(user, groups, slug, rules);
            unknown.groups.extend(follower.missing(place));
            done = done.and(self.follow_in(&follower, place).await);
        }
        done.map(|()| unknown)
    }
}
