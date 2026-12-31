//! Properties, their options, and what pages have of them.
//!
//! A tag is an option of the one property of a workspace that has the role `tags`: what is known of those is
//! in `truth.rs`, as before. Everything else is here.

use anyhow::{Context as _, Result, ensure};
use serde::Deserialize;
use uuid::Uuid;
use zettel_test_support::TestDb;

use super::known::{Known, marks};
use super::people::Caller;
use super::truth::{FULL, Truth};

const STATE: &str = "SELECT json_build_object(
  'properties', (SELECT coalesce(json_agg(json_build_object('workspace', workspace_id, 'id', id, 'name', name,
      'home', database_id, 'is_deleted', deleted_at IS NOT NULL, 'is_tags', role IS NOT NULL, 'kind', type) ORDER BY id), '[]')
      FROM properties),
  'options', (SELECT coalesce(json_agg(json_build_object('property', property_id, 'id', id, 'name', name) ORDER BY id), '[]')
      FROM property_options),
  'columns', (SELECT coalesce(json_agg(json_build_array(property_id, database_id) ORDER BY property_id, database_id), '[]')
      FROM database_columns),
  'values', (SELECT coalesce(json_agg(json_build_object('property', property_id, 'page', page_id, 'text', text_value)
      ORDER BY page_id, property_id, slot), '[]') FROM property_values),
  'rows', (SELECT coalesce(json_agg(row ORDER BY row), '[]') FROM (
      SELECT 'properties ' || to_jsonb(p)::text FROM properties p
      UNION ALL SELECT 'property_options ' || to_jsonb(o)::text FROM property_options o
      UNION ALL SELECT 'property_values ' || to_jsonb(v)::text FROM property_values v) AS all_of (row)))::text";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Property {
    workspace: Uuid,
    pub(super) id: Uuid,
    pub(super) name: String,
    /// The word of the table for what it holds.
    pub(super) kind: String,
    /// The database that it belongs to; the workspace otherwise.
    home: Option<Uuid>,
    is_deleted: bool,
    is_tags: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Choice {
    pub(super) property: Uuid,
    pub(super) id: Uuid,
    pub(super) name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Value {
    property: Uuid,
    page: Uuid,
    text: Option<String>,
}

/// What is stored of properties, at one moment.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub(super) struct Stored {
    pub(super) properties: Vec<Property>,
    pub(super) options: Vec<Choice>,
    /// Each property with a database that has a column of it.
    columns: Vec<(Uuid, Uuid)>,
    values: Vec<Value>,
    /// Every row of their tables as it is, so that a change of any of them is one of the truth.
    rows: Vec<String>,
}

impl Stored {
    pub(super) async fn read(db: &TestDb) -> Result<Self> {
        let rows = db.texts(STATE, &[]).await?;
        let row = rows.into_iter().flatten().next().context("no rows")?;
        Ok(serde_json::from_str(&row)?)
    }

    /// Fails if there is not one of each kind with a name that is a mark: then nothing here could be told to
    /// anybody, and the test would say nothing.
    pub(super) fn is_marked(&self) -> Result<()> {
        for mark in ["PROP-", "OPTION-", "CELL-", "TAG-"] {
            let has = self.rows.iter().any(|row| row.contains(mark));
            ensure!(has, "nothing is called {mark}");
        }
        Ok(())
    }

    /// Whether somebody knows of a property: a member who is no guest of every one of the workspace, whoever can open a
    /// database of its columns, and whoever can read a page of whatever it has a value of. One that was deleted is known to
    /// whoever can bring it back, and to nobody else.
    fn knows(&self, truth: &Truth, caller: &Caller, property: &Property) -> bool {
        let level = |page: Uuid| {
            let page = truth.page(page);
            page.map_or(0, |page| truth.on_page(caller, page))
        };
        if property.is_deleted {
            return match property.home {
                Some(database) => level(database) == FULL,
                None => {
                    let role = truth.role(property.workspace, caller.user);
                    truth.is_full_member(property.workspace, caller)
                        && matches!(role, Some("admin" | "owner"))
                }
            };
        }
        let columns = self.columns.iter().filter(|(id, _)| *id == property.id);
        let mut values = self.values.iter().filter(|it| it.property == property.id);
        (property.home.is_none() && truth.is_full_member(property.workspace, caller))
            || columns
                .map(|(_, database)| *database)
                .any(|database| level(database) > 0)
            || values.any(|value| level(value.page) > 0)
    }

    /// Whether `id` is one of these that `caller` may not know of.
    pub(super) fn hides(&self, truth: &Truth, workspace: Uuid, caller: &Caller, id: Uuid) -> bool {
        let option = self.options.iter().find(|option| option.id == id);
        let property = option.map_or(id, |option| option.property);
        let property = self.properties.iter().find(|it| it.id == property);
        property.is_some_and(|it| it.workspace != workspace || !self.knows(truth, caller, it))
    }

    /// What an answer may name of the properties in a workspace, their options, and the values that pages
    /// have. The options that are tags are in `truth.rs`.
    pub(super) fn known_in(&self, truth: &Truth, workspace: Uuid, caller: &Caller) -> Known {
        let mut known = Known::default();
        if !truth.is_signed_in(caller) {
            return known;
        }
        let here = self
            .properties
            .iter()
            .filter(|it| it.workspace == workspace);
        for property in here.filter(|it| self.knows(truth, caller, it)) {
            known.ids.insert(property.id);
            known.marks.extend(marks(&property.name));
            if property.is_deleted || property.is_tags {
                continue;
            }
            for option in self.options.iter().filter(|it| it.property == property.id) {
                known.ids.insert(option.id);
                known.marks.extend(marks(&option.name));
            }
            for value in self.values.iter().filter(|it| it.property == property.id) {
                let page = truth.page(value.page);
                if page.is_some_and(|page| truth.on_page(caller, page) > 0) {
                    let text = value.text.as_deref().unwrap_or_default();
                    known.marks.extend(marks(text));
                }
            }
        }
        known
    }
}
