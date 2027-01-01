//! What an import needs of the properties of the workspace, found out by the analysis. So whoever reads the report is told what
//! would stay out while they can still give a property another name.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection};
use zettel_api::{
    AccessLevel, ImportId, ImportWarning, OptionName, PropertyId, PropertyKind, PropertyName,
    UserId, WarningTotal, WorkspaceId,
};

use super::shared::numbered;
use super::{ImportedColumn, ImportedGroup, ImportedProperties, ImportedProperty, Origin, ValueOf};
use crate::DbError;
use crate::access::{as_person, readable_cte};
use crate::codec::decode;
use crate::imports::existing::existing_cte;
use crate::properties::stored_kind;

/// A property of the workspace that a page names, as it is stored with the page until the import starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Need {
    name: PropertyName,
    kind: String,
    /// It gets another name if this one is taken.
    #[serde(default)]
    yields: bool,
    /// How many columns and values of the page are of it.
    uses: u32,
    /// The options that are named.
    options: Vec<OptionName>,
}

impl Need {
    fn of(property: &ImportedProperty) -> Self {
        let (name, yields) = match property.origin {
            Origin::Workspace => (property.name.clone(), false),
            Origin::Elsewhere { others } => (numbered(&property.name, others), true),
        };
        Self {
            name,
            kind: stored_kind(property.kind.into()).to_owned(),
            yields,
            uses: 0,
            options: Vec::new(),
        }
    }

    fn name_option(&mut self, name: &OptionName) {
        if !self.options.contains(name) {
            self.options.push(name.clone());
        }
    }
}

impl ImportedProperties {
    /// The properties of the workspace that are needed for it.
    #[must_use]
    pub fn needs(&self) -> Vec<Need> {
        let mut needs: BTreeMap<uuid::Uuid, Need> = BTreeMap::new();
        for value in &self.values {
            if let ValueOf::Shared(property) = &value.of {
                let need = needs.entry(property.id.0);
                let need = need.or_insert_with(|| Need::of(property));
                need.uses += 1;
                let options = value.cell.options().iter();
                options.for_each(|option| need.name_option(&option.name));
            }
        }
        let Some(database) = &self.database else {
            return needs.into_values().collect();
        };
        for column in &database.columns {
            if let ImportedColumn::Shared(property) = column {
                let need = needs.entry(property.id.0);
                need.or_insert_with(|| Need::of(property)).uses += 1;
            }
        }
        for view in &database.views {
            let inside = view.setup.filter_groups.iter();
            let inside = inside.flat_map(|group| &group.filters);
            for test in view.setup.filters.iter().chain(inside) {
                let words = test.value.iter().filter_map(|value| value.listed());
                let words = words.flatten().map(String::as_str);
                let property = test.property.as_ref().and_then(|it| it.id());
                name_options(&mut needs, property, words);
            }
            let folded = view.folded.iter().filter_map(|group| match group {
                ImportedGroup::Option(name) => Some(name.as_str()),
                ImportedGroup::Key(_) => None,
            });
            name_options(&mut needs, view.setup.group_by, folded);
        }
        needs.into_values().collect()
    }
}

fn name_options<'a>(
    needs: &mut BTreeMap<uuid::Uuid, Need>,
    property: Option<PropertyId>,
    words: impl Iterator<Item = &'a str>,
) {
    let need = property.and_then(|property| needs.get_mut(&property.0));
    let selects = [PropertyKind::Select, PropertyKind::MultiSelect].map(stored_kind);
    let Some(need) = need.filter(|need| selects.contains(&&*need.kind)) else {
        return;
    };
    for name in words.filter_map(|word| OptionName::try_from(word.to_owned()).ok()) {
        need.name_option(&name);
    }
}

/// What would be told of the pending notes of the import `$5` if `$2` started it now. A page that is there already stays as it
/// is, so nothing is told of it.
const EXPECTED: &str = concat!(
    existing_cte!(),
    ", need AS MATERIALIZED (
       SELECT n.ordinal, it ->> 'name' AS name, it ->> 'kind' AS kind, (it ->> 'yields')::boolean AS yields,
              (it ->> 'uses')::bigint AS uses, it -> 'options' AS options
         FROM import_items n CROSS JOIN LATERAL jsonb_array_elements(n.needs) AS it
        WHERE n.workspace_id = $1 AND n.import_id = $5 AND n.state = 'pending' AND n.needs <> '[]'
          AND n.ordinal NOT IN (SELECT ordinal FROM found)
     ), called AS MATERIALIZED (
       SELECT name, folded(name) AS folded FROM (SELECT DISTINCT name FROM need) named
     ), met AS (
       SELECT need.*, called.folded, t.id AS property_id, t.role IS NULL AND t.type = need.kind AS is_same
         FROM need JOIN called ON called.name = need.name
         LEFT JOIN properties t ON t.workspace_id = $1 AND t.database_id IS NULL AND t.deleted_at IS NULL
               AND folded(t.name) = called.folded
     ), taken AS (
       SELECT sum(uses)::bigint AS times, count(DISTINCT ordinal) AS notes FROM met
        WHERE NOT yields AND (folded = 'tags' OR property_id IS NOT NULL AND NOT is_same)
     ), wanted AS (
       SELECT DISTINCT met.ordinal, met.property_id, lower(option) AS option
         FROM met CROSS JOIN LATERAL jsonb_array_elements_text(met.options) AS option
        WHERE met.is_same
     ), added AS (
       SELECT count(DISTINCT (property_id, option)) AS times, count(DISTINCT ordinal) AS notes FROM wanted
        WHERE NOT EXISTS (SELECT 1 FROM property_options o
                           WHERE o.workspace_id = $1 AND o.property_id = wanted.property_id AND lower(o.name) = wanted.option)
     ) SELECT coalesce(taken.times, 0) AS taken, taken.notes AS taken_notes, added.times AS added, added.notes AS added_notes
         FROM taken, added"
);

/// What the workspace has already as something else, or without what is needed.
#[derive(Debug, Default, FromRow)]
pub(in crate::imports) struct Expected {
    taken: i64,
    taken_notes: i64,
    added: i64,
    added_notes: i64,
}

impl Expected {
    /// Adds it to what the report says already.
    pub(in crate::imports) fn add_to(
        &self,
        warnings: &mut Vec<WarningTotal>,
    ) -> Result<(), DbError> {
        for (warning, count, notes) in [
            (ImportWarning::PropertyTaken, self.taken, self.taken_notes),
            (ImportWarning::OptionAdded, self.added, self.added_notes),
        ] {
            if count > 0 {
                warnings.push(WarningTotal {
                    warning,
                    count: u32::try_from(count).unwrap_or(u32::MAX),
                    notes: decode(notes)?,
                });
            }
        }
        warnings.sort_by_key(|total| total.warning);
        Ok(())
    }
}

pub(in crate::imports) async fn expected(
    conn: &mut PgConnection,
    (workspace, import): (WorkspaceId, ImportId),
    creator: UserId,
) -> Result<Expected, DbError> {
    let expected = as_person::<Expected>(EXPECTED, workspace, creator, AccessLevel::Full);
    Ok(expected.bind(import.0).fetch_one(conn).await?)
}
