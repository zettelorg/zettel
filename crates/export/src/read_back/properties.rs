//! What the file of a page says of properties: the values that the page has, and the columns and views of a database.
//!
//! One of them that cannot be read, such as a property of a kind that only a later version knows, is left out and counted, and
//! the rest of the page is read all the same.

use std::fmt;

use serde::Deserialize;
use serde::de::{DeserializeOwned, DeserializeSeed, Deserializer, MapAccess, Visitor};
use serde_json::value::RawValue;
use zettel_api::{PageProperty, Property, PropertyId, View};

use super::meter::{Cost, GROWN, Skipped};
use super::{Each, Field, PagePieces};

/// What a database is made of, as far as it can be read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DatabasePieces {
    pub columns: Vec<Property>,
    pub views: Vec<View>,
    /// How many columns and views the file has beside those.
    pub left_out: usize,
}

/// Something of a list, or nothing if it is not what it should be. Its JSON is taken as it is first: the reader cannot
/// go on after what does not fit.
struct IfRead<T>(Option<T>);

impl<'de, T: DeserializeOwned> Deserialize<'de> for IfRead<T> {
    fn deserialize<D: Deserializer<'de>>(json: D) -> Result<Self, D::Error> {
        let found = Box::<RawValue>::deserialize(json)?;
        Ok(Self(serde_json::from_str(found.get()).ok()))
    }
}

/// How many times its JSON something takes once it is there. The shortest names in a view are three bytes, with room for a
/// text beside each.
const PROPERTY: usize = 3;
const VIEW: usize = 24;

/// Reads a list, and leaves out what cannot be read of it.
struct Those<'a, T> {
    to: &'a mut Vec<T>,
    cost: &'a Cost,
    takes: fn(&IfRead<T>, usize) -> usize,
}

fn takes<T, const TIMES: usize>(_item: &IfRead<T>, bytes: usize) -> usize {
    bytes.saturating_mul(TIMES) + GROWN * size_of::<T>()
}

impl<'de, T: DeserializeOwned> DeserializeSeed<'de> for Those<'_, T> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, json: D) -> Result<(), D::Error> {
        let mut found: Vec<IfRead<T>> = Vec::new();
        let each = Each {
            to: &mut found,
            cost: self.cost,
            takes: self.takes,
        };
        // What was there before the damage is given as well.
        let read = each.deserialize(json);
        self.to.extend(found.into_iter().filter_map(|item| item.0));
        read
    }
}

/// Reads one of the two fields.
pub(super) fn read<'de, A: MapAccess<'de>>(
    map: &mut A,
    field: Field,
    (pieces, cost): (&mut PagePieces, &Cost),
) -> Result<(), A::Error> {
    match field {
        Field::Properties => map.next_value_seed(Those::<PageProperty> {
            to: &mut pieces.properties,
            cost,
            takes: takes::<PageProperty, PROPERTY>,
        }),
        Field::Database => map.next_value_seed(DatabaseOf {
            to: &mut pieces.database,
            cost,
        }),
        Field::Content | Field::Threads | Field::Other => map.next_value_seed(Skipped(cost)),
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(field_identifier, rename_all = "snake_case")]
enum DatabaseField {
    Columns,
    Views,
    #[serde(other)]
    Other,
}

struct DatabaseOf<'a> {
    to: &'a mut Option<DatabasePieces>,
    cost: &'a Cost,
}

impl<'de> DeserializeSeed<'de> for DatabaseOf<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, json: D) -> Result<(), D::Error> {
        json.deserialize_option(self)
    }
}

impl<'de> Visitor<'de> for DatabaseOf<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the columns and the views of a database")
    }

    fn visit_none<E>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_some<D: Deserializer<'de>>(self, json: D) -> Result<(), D::Error> {
        json.deserialize_map(self)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let pieces = self.to.get_or_insert_default();
        while let Some(field) = map.next_key()? {
            match field {
                DatabaseField::Columns => map.next_value_seed(Those {
                    to: &mut pieces.columns,
                    cost: self.cost,
                    takes: takes::<Property, PROPERTY>,
                })?,
                DatabaseField::Views => map.next_value_seed(Those {
                    to: &mut pieces.views,
                    cost: self.cost,
                    takes: takes::<View, VIEW>,
                })?,
                DatabaseField::Other => map.next_value_seed(Skipped(self.cost))?,
            }
        }
        Ok(())
    }
}

/// A column of a database, without what it holds.
#[derive(Debug, Deserialize)]
struct ColumnHead {
    id: PropertyId,
    home: String,
}

/// Reads which properties belong to a database: [`PageHead::database`](super::PageHead::database).
pub(super) struct OwnColumns<'a>(pub(super) &'a Cost);

impl<'de> DeserializeSeed<'de> for OwnColumns<'_> {
    type Value = Option<Vec<PropertyId>>;

    fn deserialize<D: Deserializer<'de>>(self, json: D) -> Result<Self::Value, D::Error> {
        json.deserialize_option(self)
    }
}

impl<'de> Visitor<'de> for OwnColumns<'_> {
    type Value = Option<Vec<PropertyId>>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the columns of a database")
    }

    fn visit_none<E>(self) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_some<D: Deserializer<'de>>(self, json: D) -> Result<Self::Value, D::Error> {
        json.deserialize_map(self)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut columns: Vec<ColumnHead> = Vec::new();
        while let Some(field) = map.next_key()? {
            match field {
                DatabaseField::Columns => map.next_value_seed(Each {
                    to: &mut columns,
                    cost: self.0,
                    takes: |column: &ColumnHead, _bytes| {
                        column.home.len() + GROWN * size_of::<ColumnHead>()
                    },
                })?,
                DatabaseField::Views | DatabaseField::Other => {
                    map.next_value_seed(Skipped(self.0))?;
                }
            }
        }
        let own = columns.into_iter().filter(|it| it.home == "database");
        Ok(Some(own.map(|column| column.id).collect()))
    }
}
