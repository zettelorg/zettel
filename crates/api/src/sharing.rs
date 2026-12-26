//! Who can do what with a page.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::words::UnknownWord;
use crate::{
    AccessListId, GroupId, GuestLevel, InviteLabel, InviteLifetime, PageId, PageTitle, Person,
    SpaceId, SpaceName, TakeoverReason, UserId,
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

/// Where a line of the share dialog comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "from", rename_all = "snake_case")]
pub enum AccessSource {
    ThisPage,
    /// A page above.
    Page {
        page_id: PageId,
        title: PageTitle,
    },
    /// A page above that the reader may not see. Neither its id nor its title is sent.
    HiddenPage,
    Space {
        space_id: SpaceId,
        name: SpaceName,
    },
    /// The space, which the reader may not open. Neither its id nor its name is sent.
    HiddenSpace,
}

/// One line of the share dialog of a page: someone who has access.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AccessEntry {
    pub grantee: Grantee,
    /// What to call them; for everyone, the name of the workspace.
    pub name: String,
    /// What applies to them here.
    pub level: AccessLevel,
    /// Where `level` comes from.
    pub source: AccessSource,
    /// What this page itself grants them.
    pub direct: Option<AccessLevel>,
}

/// Who can open a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PageSharing {
    pub mode: SharingMode,
    pub entries: Vec<AccessEntry>,
}

/// Who can open a space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SpaceSharing {
    pub entries: Vec<SpaceAccessEntry>,
}

/// One line of the share dialog of a space: someone who has access. Nothing is above a space, so
/// all of it is granted here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SpaceAccessEntry {
    pub grantee: Grantee,
    /// What to call them; for everyone, the name of the workspace.
    pub name: String,
    pub level: AccessLevel,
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
