//! What somebody can do because of a handful of grants, and which of them is the reason.
//!
//! Access itself is decided by `readable_cte!` and nowhere else. This explains it to the people who share
//! something, line by line, and `tests/db/access/standing.rs` holds the two against each other.

use std::cmp::Reverse;

use uuid::Uuid;
use zettel_api::{AccessLevel, AccessSource, AccessStanding, Grantee};

use crate::DbError;
use crate::codec::decode;

/// One grant on a list, or on one that it adds to.
#[derive(Debug, Clone)]
pub(super) struct Given {
    pub(super) to: Grantee,
    pub(super) name: String,
    pub(super) level: AccessLevel,
    /// Where the list is that it is on.
    pub(super) place: AccessSource,
    /// How far above: 0 is the list that decides.
    pub(super) distance: i32,
}

/// Somebody whom grants may reach, by name or otherwise.
#[derive(Debug, Clone)]
pub(super) struct Subject {
    pub(super) who: Grantee,
    /// For a person: the groups they are in.
    pub(super) groups: Vec<Uuid>,
    /// Whether a grant to everyone is for them. For a group: for somebody in it.
    pub(super) is_everyone: bool,
    /// The most they can have. For a group: that somebody in it can.
    pub(super) highest: AccessLevel,
}

impl Subject {
    fn is_reached_by(&self, grant: &Given) -> bool {
        self.who == grant.to
            || match grant.to {
                Grantee::Everyone => self.is_everyone,
                Grantee::Group { group_id } => self.groups.contains(&group_id.0),
                Grantee::User { .. } => false,
            }
    }

    /// The grant that counts for them: the highest. Of two that give as much it is the one with their name
    /// on it, then the nearer one, and a group before everyone.
    fn reason<'a>(&self, grants: impl IntoIterator<Item = &'a Given>) -> Option<&'a Given> {
        let reaching = grants.into_iter().filter(|grant| self.is_reached_by(grant));
        reaching.max_by_key(|grant| {
            let is_by_name = grant.to == self.who;
            let is_everyone = grant.to == Grantee::Everyone;
            let level = grant.level.min(self.highest);
            let nearer = Reverse(grant.distance);
            (
                level,
                is_by_name,
                nearer,
                !is_everyone,
                Reverse(&grant.name),
            )
        })
    }

    /// What they can do because of these grants, and why. `None` if none of them is for them.
    pub(super) fn standing<'a>(
        &self,
        grants: impl IntoIterator<Item = &'a Given>,
    ) -> Result<Option<AccessStanding>, DbError> {
        let Some(reason) = self.reason(grants) else {
            return Ok(None);
        };
        let source = if reason.to == self.who {
            reason.place.clone()
        } else {
            through(reason)?
        };
        Ok(Some(AccessStanding {
            level: reason.level.min(self.highest),
            source,
        }))
    }

    /// Whether they were given more than they can have.
    pub(super) fn is_capped<'a>(&self, grants: impl IntoIterator<Item = &'a Given>) -> bool {
        let mut reaching = grants.into_iter().filter(|grant| self.is_reached_by(grant));
        reaching.any(|grant| grant.level > self.highest)
    }
}

/// The source of a level that somebody has because of a grant to others.
fn through(grant: &Given) -> Result<AccessSource, DbError> {
    Ok(match grant.to {
        Grantee::Group { group_id } => AccessSource::Group {
            group_id,
            name: decode(grant.name.clone())?,
        },
        Grantee::Everyone => AccessSource::Everyone,
        // Nobody else has what a person was given.
        Grantee::User { .. } => grant.place.clone(),
    })
}
