//! Who can do what with a page.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::words::UnknownWord;
use crate::{
    AccessListId, GroupId, GroupName, GuestLevel, InviteLabel, InviteLifetime, PageId, PageTitle,
    Person, SpaceId, SpaceName, TakeoverReason, UserId,
};

/// What someone may do with a page, from least to most: `view`, `comment`, `edit` and `full`. Each level
/// includes the ones before it. `full` also shares, restricts and deletes for good.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum AccessLevel {
    View,
    Comment,
    Edit,
    Full,
}

impl AccessLevel {
    /// Every level, from least to most.
    pub const ALL: [Self; 4] = [Self::View, Self::Comment, Self::Edit, Self::Full];

    /// The number stored in the database, where levels are compared.
    #[must_use]
    pub const fn as_i16(self) -> i16 {
        match self {
            Self::View => 10,
            Self::Comment => 20,
            Self::Edit => 30,
            Self::Full => 40,
        }
    }
}

impl TryFrom<i16> for AccessLevel {
    type Error = UnknownWord;

    fn try_from(stored: i16) -> Result<Self, Self::Error> {
        Self::ALL
            .into_iter()
            .find(|level| level.as_i16() == stored)
            .ok_or_else(|| UnknownWord {
                what: "AccessLevel",
                word: stored.to_string(),
            })
    }
}

/// Who a page or a space is shared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Grantee {
    /// Every member of the workspace who is not a guest.
    Everyone,
    User {
        user_id: UserId,
    },
    Group {
        group_id: GroupId,
    },
}

/// Which access list decides about a page. `inherited`: the nearest one above it. `extended`: its own,
/// which adds to the one above. `restricted`: its own alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum SharingMode {
    Inherited,
    Extended,
    Restricted,
}

/// What gives somebody their level on a page or a space. For somebody whom a list names, it is where that
/// list is: `here`, or above. `group` and `everyone` are for a level that they have through another line,
/// which says in turn where it comes from. In a space there is only `here`, `group` and `everyone`,
/// because nothing is above it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "from", rename_all = "snake_case")]
pub enum AccessSource {
    /// Given to them by name, on this page or this space itself.
    Here,
    /// Given to them by name on a page above.
    Page { page_id: PageId, title: PageTitle },
    /// Given to them by name on a page above that the reader may not see. Neither its id nor its title is
    /// sent.
    HiddenPage,
    /// Given to them by name on the space that the page is in.
    Space { space_id: SpaceId, name: SpaceName },
    /// The same for a space that the reader may not open. Neither its id nor its name is sent.
    HiddenSpace,
    /// Through a group they are in.
    Group { group_id: GroupId, name: GroupName },
    /// Because everyone in the workspace but guests has it.
    Everyone,
}

/// What somebody can do, and because of what.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AccessStanding {
    pub level: AccessLevel,
    pub source: AccessSource,
}

/// What a page or a space itself gives to somebody, and what happens when that is taken away.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct DirectGrant {
    pub level: AccessLevel,
    /// What they keep without it; `null` if they could not open it any more.
    pub without: Option<AccessStanding>,
    /// What the reader keeps without it; `null` if they could not open it any more. For most lines that
    /// is what they have now.
    pub mine_without: Option<AccessLevel>,
}

/// One line of a share dialog: somebody who is on a list that counts for a page or a space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AccessEntry {
    pub grantee: Grantee,
    /// What to call them; for everyone, the name of the workspace.
    pub name: String,
    /// What they can really do, whatever gives it to them: a list by their name, a group, or everyone. For
    /// a group it is the most that somebody in it can do.
    pub level: AccessLevel,
    /// What gives them `level`.
    pub source: AccessSource,
    /// Whether they were given more than `level`, and do not have it because no guest has more than
    /// `edit`. For a group: because there are only guests in it.
    pub is_capped: bool,
    /// What this page or space itself gives them, which may be less than `level`. `null` if all they have
    /// comes from above.
    pub direct: Option<DirectGrant>,
}

/// Who can open a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PageSharing {
    pub mode: SharingMode,
    /// What the reader can do. They need not have a line of their own.
    pub mine: AccessStanding,
    pub entries: Vec<AccessEntry>,
}

/// Who can open a space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SpaceSharing {
    /// What the reader can do. They need not have a line of their own.
    pub mine: AccessStanding,
    pub entries: Vec<AccessEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum GrantChange {
    Set { level: AccessLevel },
    Remove,
}

/// One change to who can open a page or a space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SetGrant {
    pub grantee: Grantee,
    pub change: GrantChange,
}

/// Who keeps access when a page gets a list that stands alone: `only_me`, or `current_people`, who are
/// everyone who can open it now, with the level they have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum RestrictKeep {
    OnlyMe,
    CurrentPeople,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct RestrictPage {
    pub keep: RestrictKeep,
}

/// An invite for a guest, to one page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewGuestInvite {
    pub level: GuestLevel,
    pub label: InviteLabel,
    pub lifetime: InviteLifetime,
}

/// What an access list belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OrphanPlace {
    Page { page_id: PageId },
    Space { space_id: SpaceId },
}

/// Content that nobody has full access to. It is shown without a title or a name, because the admin
/// who reads this may not open it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct OrphanedAccess {
    pub access_list_id: AccessListId,
    pub place: OrphanPlace,
    /// `null` when it is not known, or once that account is deleted.
    pub last_owner: Option<Person>,
    /// How many pages open with it, those in the trash included. Pages in a space that stand alone are
    /// not among them. 0 for a space without any others.
    pub page_count: u32,
}

/// Taking over orphaned content. The reason is written to the audit log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Takeover {
    pub reason: TakeoverReason,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    PageSharing::export_all(config)?;
    SpaceSharing::export_all(config)?;
    SetGrant::export_all(config)?;
    RestrictPage::export_all(config)?;
    NewGuestInvite::export_all(config)?;
    OrphanedAccess::export_all(config)?;
    Takeover::export_all(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_sorts_like_its_number() {
        let levels = [10, 20, 30, 40].map(|stored| AccessLevel::try_from(stored).unwrap());
        assert_eq!(levels, AccessLevel::ALL);
        assert!(levels.is_sorted());
        assert_eq!(levels.map(AccessLevel::as_i16), [10, 20, 30, 40]);
        for unknown in [0, 15, 50, -10] {
            assert!(AccessLevel::try_from(unknown).is_err(), "{unknown}");
        }
    }

    #[test]
    fn a_grant_names_who_and_what() {
        let user = UserId::generate();
        let json = serde_json::json!({
            "grantee": { "kind": "user", "user_id": user },
            "change": { "change": "set", "level": "edit" },
        });
        let grant = SetGrant {
            grantee: Grantee::User { user_id: user },
            change: GrantChange::Set {
                level: AccessLevel::Edit,
            },
        };
        assert_eq!(serde_json::to_value(grant).unwrap(), json);
        assert_eq!(serde_json::from_value::<SetGrant>(json).unwrap(), grant);
    }

    #[test]
    fn a_hidden_source_says_nothing_but_that() {
        for (source, written) in [
            (AccessSource::HiddenPage, r#"{"from":"hidden_page"}"#),
            (AccessSource::HiddenSpace, r#"{"from":"hidden_space"}"#),
        ] {
            assert_eq!(serde_json::to_string(&source).unwrap(), written);
        }
    }
}
