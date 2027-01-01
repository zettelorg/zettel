//! In what order rows come, in what groups, and where a part of them begins. No input and output here.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use anyhow::anyhow;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use sqlx::types::Uuid;
use zettel_api::{
    ApiErrorCode, Direction, OptionId, PageId, PropertyKind, RowField, RowGroup, RowPlace,
};

use super::facts::Facts;
use crate::databases::{Resolved, Subject};
use crate::{DbError, Refusal};

impl Refusal {
    const NO_ROW_PLACE: Self = Self::new(
        ApiErrorCode::BadRequest,
        "this place is from another list: send `after` with the same view, filters, sorts and group as before",
    )
    .in_field("after");
}

/// What a row is sorted by. Nothing comes last, whichever the direction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum Key {
    Whole(i64),
    Number(f64),
    Text(String),
    /// An option, by where it stands among those of its property. Not by its number in that list: with that, another option
    /// which comes or goes would move all rows beside a place that somebody has already.
    Option {
        at: String,
        id: Uuid,
    },
    None(()),
}

impl Key {
    /// Two keys of one sort, which are of one kind, or none.
    fn compare(&self, other: &Self, direction: Direction) -> Ordering {
        let ordering = match (self, other) {
            (Self::None(()), Self::None(())) => return Ordering::Equal,
            (Self::None(()), _) => return Ordering::Greater,
            (_, Self::None(())) => return Ordering::Less,
            (Self::Whole(one), Self::Whole(other)) => one.cmp(other),
            (Self::Number(one), Self::Number(other)) => one.total_cmp(other),
            (Self::Text(one), Self::Text(other)) => one.cmp(other),
            (
                Self::Option { at, id },
                Self::Option {
                    at: other,
                    id: that,
                },
            ) => (at, id).cmp(&(other, that)),
            (Self::Whole(_) | Self::Number(_) | Self::Text(_) | Self::Option { .. }, _) => {
                Ordering::Equal
            }
        };
        match direction {
            Direction::Ascending => ordering,
            Direction::Descending => ordering.reverse(),
        }
    }
}

/// Where a row stands: what it is sorted by, and then its place by hand, which no two rows share.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Standing {
    keys: Vec<Key>,
    position: String,
    id: Uuid,
}

impl Standing {
    pub(super) fn is_of(&self, row: PageId) -> bool {
        self.id == row.0
    }

    /// Whether the other one is sorted by the same values: then only its place by hand can differ.
    pub(super) fn is_beside(&self, other: &Self) -> bool {
        self.keys == other.keys
    }
}

/// How the rows of one setup are sorted.
#[derive(Debug, Clone)]
pub(super) struct Sorting<'a> {
    setup: &'a Resolved,
    /// Where each option stands among those of its property.
    options: BTreeMap<OptionId, String>,
}

fn whole(number: i128) -> Key {
    // A point in time in microseconds, and the place of an option, always are.
    i64::try_from(number).map_or(Key::None(()), Key::Whole)
}

impl<'a> Sorting<'a> {
    pub(super) fn new(setup: &'a Resolved, options: BTreeMap<OptionId, String>) -> Self {
        Self { setup, options }
    }

    fn option(&self, id: Uuid) -> Key {
        let place = self.options.get(&OptionId(id)).cloned();
        place.map_or(Key::None(()), |at| Key::Option { at, id })
    }

    /// Where a row stands now that stood there when somebody read it. An option can have been moved meanwhile, or all of them
    /// have new places in the order that they had. One that was deleted leaves its place behind, between the others.
    pub(super) fn now(&self, before: Standing) -> Standing {
        let keys = before.keys.into_iter().map(|key| {
            let now = if let Key::Option { id, .. } = &key {
                Some(self.option(*id)).filter(|now| *now != Key::None(()))
            } else {
                None
            };
            now.unwrap_or(key)
        });
        Standing {
            keys: keys.collect(),
            ..before
        }
    }

    fn key(&self, subject: Subject, row: &Facts) -> Key {
        let (id, kind) = match subject {
            Subject::Field(RowField::Title) if row.is_untitled => return Key::None(()),
            Subject::Field(RowField::Title) => {
                return row.title_key.clone().map_or(Key::None(()), Key::Text);
            }
            Subject::Field(RowField::CreatedAt) => {
                return whole(row.created_at.unix_timestamp_nanos() / 1000);
            }
            Subject::Field(RowField::UpdatedAt) => {
                return whole(row.updated_at.unix_timestamp_nanos() / 1000);
            }
            Subject::Field(RowField::CreatedBy) => return Key::None(()),
            Subject::Property(id, kind) => (id, kind),
        };
        let fact = row.of.get(&id);
        if kind == PropertyKind::Checkbox {
            return Key::Whole(i64::from(fact.is_some()));
        }
        let Some(fact) = fact else {
            return Key::None(());
        };
        if let Some(number) = fact.number {
            return Key::Number(number);
        }
        if let Some((first, _)) = fact.days {
            return Key::Text(first.to_string());
        }
        if let Some(option) = fact.things.first() {
            return self.option(*option);
        }
        fact.key.clone().map_or(Key::None(()), Key::Text)
    }

    pub(super) fn standing(&self, row: &Facts) -> Standing {
        let sorts = self.setup.sorts.iter();
        Standing {
            keys: sorts.map(|(subject, _)| self.key(*subject, row)).collect(),
            position: row.position.clone(),
            id: row.id.0,
        }
    }

    pub(super) fn compare(&self, one: &Standing, other: &Standing) -> Ordering {
        let keys = one.keys.iter().zip(&other.keys);
        let mut keys = keys.zip(&self.setup.sorts);
        let by_key = keys.find_map(|((one, other), (_, direction))| {
            Some(one.compare(other, *direction)).filter(|it| it.is_ne())
        });
        by_key.unwrap_or_else(|| (&one.position, one.id).cmp(&(&other.position, other.id)))
    }
}

/// What a row is under. One with several people is under each of them.
pub(super) fn groups_of(setup: &Resolved, row: &Facts) -> Vec<RowGroup> {
    let Some((property, kind)) = setup.group_by else {
        return Vec::new();
    };
    let fact = row.of.get(&property);
    if super::judge::is_tick(kind) {
        return vec![if fact.is_some() {
            RowGroup::Ticked
        } else {
            RowGroup::Unticked
        }];
    }
    let things = fact.map(|fact| fact.things.iter().copied().map(RowGroup::Thing));
    let things: Vec<RowGroup> = things.into_iter().flatten().collect();
    if things.is_empty() {
        return vec![RowGroup::None];
    }
    things
}

/// A list of rows, told apart from every other one: a place in one is none in another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ListName(String);

impl ListName {
    pub(super) fn new(
        setup: &Resolved,
        group: Option<RowGroup>,
        days: impl std::fmt::Debug,
    ) -> Result<Self, DbError> {
        let said = setup.said();
        // How something is shown makes no other list.
        let of = (
            said.group_by,
            &said.fits,
            &said.filters,
            &said.filter_groups,
            &said.sorts,
        );
        let json = serde_json::to_string(&of).map_err(|error| DbError::Internal(error.into()))?;
        let digest = Sha256::digest(format!("{json} {group:?} {days:?}"));
        Ok(Self(hex::encode(&digest[..8])))
    }

    /// The place right after a row.
    pub(super) fn after(&self, standing: &Standing) -> Result<RowPlace, DbError> {
        let json = serde_json::to_vec(&(&self.0, standing));
        let json = json.map_err(|error| DbError::Internal(error.into()))?;
        let place = RowPlace::try_from(URL_SAFE_NO_PAD.encode(json));
        place.map_err(|error| DbError::Internal(anyhow!(error)))
    }

    /// What a place in this list stands for.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_ROW_PLACE`] for one from another list, or that nobody has made here.
    pub(super) fn read(&self, place: &RowPlace, sorts: usize) -> Result<Standing, DbError> {
        let read = || {
            let json = URL_SAFE_NO_PAD.decode(place.as_str()).ok()?;
            let (name, standing): (String, Standing) = serde_json::from_slice(&json).ok()?;
            (name == self.0 && standing.keys.len() == sorts).then_some(standing)
        };
        read().ok_or_else(|| Refusal::NO_ROW_PLACE.into())
    }
}

#[cfg(test)]
#[path = "order_tests.rs"]
mod tests;
