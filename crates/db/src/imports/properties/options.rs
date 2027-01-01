//! The options that an import names, found by their names in their property, or added after those that are there.

use std::collections::{BTreeSet, HashMap};

use sqlx::PgConnection;
use sqlx::types::Uuid;
use zettel_api::{OptionId, Position, PropertyId, WorkspaceId};

use super::ImportedOption;
use crate::DbError;
use crate::codec::decode;
use crate::properties::MOST_OPTIONS;
use crate::tree::position::between;

/// Where the option with a name is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Placed {
    There(OptionId),
    Added(OptionId),
    /// The property has as many as it can have, or whoever imports it may not change it.
    Refused,
}

impl Placed {
    pub(super) fn id(self) -> Option<OptionId> {
        match self {
            Self::There(id) | Self::Added(id) => Some(id),
            Self::Refused => None,
        }
    }
}

#[derive(Debug, Default)]
struct Select {
    by_name: HashMap<String, OptionId>,
    is_closed: bool,
    last: Option<Position>,
}

/// The options of some properties, with those that are to be stored.
#[derive(Debug)]
pub(super) struct Selects {
    /// Names as the key of the table compares them.
    lowered: HashMap<String, String>,
    selects: HashMap<PropertyId, Select>,
    new: Vec<(PropertyId, OptionId, ImportedOption, Position)>,
}

impl Selects {
    /// For properties that have none yet.
    pub(super) async fn none(
        conn: &mut PgConnection,
        named: &[&ImportedOption],
    ) -> Result<Self, DbError> {
        let mut names: Vec<&str> = named.iter().map(|option| option.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        let lowered = match names.is_empty() {
            true => Vec::new(),
            false => {
                let lowered = "SELECT name, lower(name) FROM unnest($1::text[]) AS name";
                let lowered = sqlx::query_as(lowered).bind(names);
                lowered.fetch_all(&mut *conn).await?
            }
        };
        Ok(Self {
            lowered: lowered.into_iter().collect(),
            selects: HashMap::new(),
            new: Vec::new(),
        })
    }

    /// With the options that these properties have. Every option that is asked for later has to be `named` here.
    pub(super) async fn read(
        (conn, workspace): (&mut PgConnection, WorkspaceId),
        properties: &[Uuid],
        named: &[&ImportedOption],
    ) -> Result<Self, DbError> {
        let mut selects = Self::none(&mut *conn, named).await?;
        if selects.lowered.is_empty() {
            return Ok(selects);
        }
        let rows: Vec<(Uuid, Uuid, String, String)> = sqlx::query_as(
            "SELECT property_id, id, lower(name), position FROM property_options
              WHERE workspace_id = $1 AND property_id = ANY($2) ORDER BY property_id, position",
        )
        .bind(workspace.0)
        .bind(properties)
        .fetch_all(&mut *conn)
        .await?;
        for (property, id, name, position) in rows {
            let select = selects.selects.entry(PropertyId(property)).or_default();
            select.by_name.insert(name, OptionId(id));
            select.last = Some(decode(position)?);
        }
        Ok(selects)
    }

    /// From now on the property gets no option more.
    pub(super) fn close(&mut self, property: PropertyId) {
        self.selects.entry(property).or_default().is_closed = true;
    }

    pub(super) fn find_or_add(
        &mut self,
        property: PropertyId,
        option: &ImportedOption,
    ) -> Result<Placed, DbError> {
        let Some(name) = self.lowered.get(option.name.as_str()) else {
            let error = anyhow::anyhow!("an option of an import was not announced");
            return Err(DbError::Internal(error));
        };
        let select = self.selects.entry(property).or_default();
        if let Some(id) = select.by_name.get(name) {
            return Ok(Placed::There(*id));
        }
        if select.is_closed || select.by_name.len() >= MOST_OPTIONS {
            return Ok(Placed::Refused);
        }
        let id = OptionId::generate();
        let position = between(select.last.as_ref(), None)?;
        select.last = Some(position.clone());
        select.by_name.insert(name.clone(), id);
        self.new.push((property, id, option.clone(), position));
        Ok(Placed::Added(id))
    }

    /// Stores those that were added. Says which properties have got one.
    pub(super) async fn store(
        self,
        conn: &mut PgConnection,
        workspace: WorkspaceId,
    ) -> Result<BTreeSet<PropertyId>, DbError> {
        if self.new.is_empty() {
            return Ok(BTreeSet::new());
        }
        let new = &self.new;
        sqlx::query(
            "INSERT INTO property_options (workspace_id, property_id, id, name, color, position)
             SELECT $1, * FROM unnest($2::uuid[], $3::uuid[], $4::text[], $5::text[], $6::text[])",
        )
        .bind(workspace.0)
        .bind(
            new.iter()
                .map(|(property, ..)| property.0)
                .collect::<Vec<_>>(),
        )
        .bind(new.iter().map(|(_, id, ..)| id.0).collect::<Vec<_>>())
        .bind(
            new.iter()
                .map(|(_, _, it, _)| it.name.as_str())
                .collect::<Vec<_>>(),
        )
        .bind(
            new.iter()
                .map(|(_, _, it, _)| it.color.as_str())
                .collect::<Vec<_>>(),
        )
        .bind(new.iter().map(|(.., at)| at.as_str()).collect::<Vec<_>>())
        .execute(&mut *conn)
        .await?;
        Ok(new.iter().map(|(property, ..)| *property).collect())
    }
}
