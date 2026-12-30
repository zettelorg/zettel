//! One change to who can open a page or a space: what a request says about it, and what has become of it.
//!
//! [`SetAccess`] is the plain body of the request, and [`GrantWish`] what it means. The database finds who that is, and
//! what it does then is a [`SetGrant`].

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::{AccessLevel, DisplayName, EmailAddress, Grantee, GroupId, Person, UserId, WrongField};

/// What somebody may do with a page or a space, `none` included. Each level includes the ones before it.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum GivenLevel {
    None,
    View,
    Comment,
    Edit,
    Full,
}

impl From<Option<AccessLevel>> for GivenLevel {
    fn from(level: Option<AccessLevel>) -> Self {
        match level {
            None => Self::None,
            Some(AccessLevel::View) => Self::View,
            Some(AccessLevel::Comment) => Self::Comment,
            Some(AccessLevel::Edit) => Self::Edit,
            Some(AccessLevel::Full) => Self::Full,
        }
    }
}

/// What is done with somebody on an access list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantChange {
    Set { level: AccessLevel },
    Remove,
}

impl From<GivenLevel> for GrantChange {
    fn from(level: GivenLevel) -> Self {
        let level = match level {
            GivenLevel::None => return Self::Remove,
            GivenLevel::View => AccessLevel::View,
            GivenLevel::Comment => AccessLevel::Comment,
            GivenLevel::Edit => AccessLevel::Edit,
            GivenLevel::Full => AccessLevel::Full,
        };
        Self::Set { level }
    }
}

impl From<GrantChange> for GivenLevel {
    fn from(change: GrantChange) -> Self {
        match change {
            GrantChange::Set { level } => Some(level).into(),
            GrantChange::Remove => Self::None,
        }
    }
}

/// Gives somebody access to a page or a space, changes their level, or takes it away. Say who it is with exactly one of
/// `user_id`, `group_id`, `email`, `person` and `everyone`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SetAccess {
    /// A member of the workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub user_id: Option<UserId>,
    /// A group of the workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub group_id: Option<GroupId>,
    /// A member, by their email address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub email: Option<EmailAddress>,
    /// A member, by their whole name, in capitals or not. If nobody or more than one is called that, nothing is changed
    /// and the refusal lists who it can be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub person: Option<DisplayName>,
    /// `true` for everybody in the workspace but guests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub everyone: Option<bool>,
    /// What they may do then. `none` takes away what this page or space itself gives them. What they have through a
    /// group or through everyone stays, and the answer says what that is.
    pub level: GivenLevel,
}

/// Who somebody means, before the database has found them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sharee {
    Known(Grantee),
    /// The member with this address.
    Email(EmailAddress),
    /// The one member who is called that.
    Person(DisplayName),
}

/// One change to who can open a page or a space, as somebody asks for it. See [`SetAccess`], which is how a request
/// says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantWish {
    pub who: Sharee,
    pub change: GrantChange,
}

/// The same once it is known who it is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetGrant {
    pub grantee: Grantee,
    pub change: GrantChange,
}

impl From<SetGrant> for GrantWish {
    fn from(grant: SetGrant) -> Self {
        Self {
            who: Sharee::Known(grant.grantee),
            change: grant.change,
        }
    }
}

impl TryFrom<SetAccess> for GrantWish {
    type Error = WrongField;

    fn try_from(said: SetAccess) -> Result<Self, WrongField> {
        let SetAccess {
            user_id,
            group_id,
            email,
            person,
            everyone,
            level,
        } = said;
        let user = user_id.map(|user_id| Sharee::Known(Grantee::User { user_id }));
        let group = group_id.map(|group_id| Sharee::Known(Grantee::Group { group_id }));
        // Somebody who says that it is not everyone has not said who it is.
        let everyone = everyone
            .unwrap_or_default()
            .then_some(Sharee::Known(Grantee::Everyone));
        let said = [
            ("user_id", user),
            ("group_id", group),
            ("email", email.map(Sharee::Email)),
            ("person", person.map(Sharee::Person)),
            ("everyone", everyone),
        ];
        let mut said = said
            .into_iter()
            .filter_map(|(field, who)| Some((field, who?)));
        let (_, who) = said.next().ok_or(WrongField {
            field: "user_id",
            message: "say who it is about, with one of `user_id`, `group_id`, `email`, `person` and `everyone: true`",
        })?;
        if let Some((field, _)) = said.next() {
            return Err(WrongField {
                field,
                message: "say only one of `user_id`, `group_id`, `email`, `person` and `everyone`: one call changes one \
                          line of the list",
            });
        }
        Ok(Self {
            who,
            change: level.into(),
        })
    }
}

/// How a program of ours says it.
impl From<GrantWish> for SetAccess {
    fn from(wish: GrantWish) -> Self {
        let mut said = Self {
            user_id: None,
            group_id: None,
            email: None,
            person: None,
            everyone: None,
            level: wish.change.into(),
        };
        match wish.who {
            Sharee::Known(Grantee::User { user_id }) => said.user_id = Some(user_id),
            Sharee::Known(Grantee::Group { group_id }) => said.group_id = Some(group_id),
            Sharee::Known(Grantee::Everyone) => said.everyone = Some(true),
            Sharee::Email(email) => said.email = Some(email),
            Sharee::Person(name) => said.person = Some(name),
        }
        said
    }
}

/// Somebody whose level has changed, whatever gives it to them: their name on a list, a group, or everyone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangedLevel {
    pub person: Person,
    pub before: GivenLevel,
    pub after: GivenLevel,
}

/// People whose level has changed: the first of them by name, and how many there are beside them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangedPeople {
    /// At most 25.
    pub people: Vec<ChangedLevel>,
    /// How many more there are. A change to a large group or to everyone can touch thousands.
    pub others: u32,
}

impl ChangedPeople {
    /// The most that are named.
    pub const MOST: usize = 25;
}

impl From<Vec<ChangedLevel>> for ChangedPeople {
    fn from(mut people: Vec<ChangedLevel>) -> Self {
        let others = people.len().saturating_sub(Self::MOST);
        people.truncate(Self::MOST);
        Self {
            people,
            others: u32::try_from(others).unwrap_or(u32::MAX),
        }
    }
}

/// Who can do more or less with a page or a space than before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct LevelsChange {
    /// How many people could open it before.
    pub before: u32,
    /// How many can open it now.
    pub after: u32,
    /// Who can do more now. `before` is `none` for whoever could not open it.
    pub more: ChangedPeople,
    /// Who can do less now. `after` is `none` for whoever cannot open it any more.
    pub less: ChangedPeople,
}

/// The page or the space has another access list. That is certain, and what people can do because of it is in `readers`:
/// it can be the same as before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AccessChanged {
    /// Who can do more or less because of it. `null` if you cannot open it any more yourself, and are told nothing
    /// about it.
    pub readers: Option<LevelsChange>,
}

/// The line of somebody on an access list is as it was asked for. What they can do can be more, by another way: a group,
/// everyone, or what is above the page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct LevelSet {
    /// What has become of it. `null` if you cannot open it any more yourself, and are told nothing about it.
    pub now: Option<LevelNow>,
}

/// What a person, a group or everyone can do now that their line on an access list is changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct LevelNow {
    /// The most that whoever it was about can do there now, by every way that they have. If it is more than you asked
    /// for, they have it through a group, through everyone or from above. Of a group it is what being in it gives, and that
    /// can be more than the guests in it have: a guest can do `edit` at most, and has nothing through everyone.
    pub level: GivenLevel,
    /// Who can do more or less because of it.
    pub readers: LevelsChange,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    SetAccess::export_all(config)?;
    AccessChanged::export_all(config)?;
    LevelSet::export_all(config)
}

#[cfg(test)]
#[path = "grant_tests.rs"]
mod tests;
