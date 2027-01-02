//! What pages have of their properties, with the names of whatever a value names.

use std::collections::BTreeMap;

use sqlx::types::Uuid;
use sqlx::types::time::Date;
use sqlx::{FromRow, PgExecutor};
use zettel_api::{
    CellNumber, LinkHref, NamedValue, OptionId, PageId, PageKind, PageProperty, PagePropertyList,
    Person, Placement, Property, PropertyId, PropertyKind, PropertyList, PropertyOption,
    PropertyValue, RelatedPage, RelatedState, Tag, TagId,
};

use super::known::{Here, KnownProperties};
use super::manage::deleted_of;
use crate::access::{account, as_reader, named, readable_cte};
use crate::codec::{decode, uuids};
use crate::tenancy::person;
use crate::{Db, DbError, PageAccess, Scope};

/// What the pages `$5` have of the properties `$6`, as far as their reader can open the pages. Of a relation, whether it names
/// pages that they cannot open is told, and not which.
const VALUES: &str = concat!(
    readable_cte!(),
    "SELECT v.page_id, v.property_id, v.text_value, v.number_value, v.first_day, v.last_day,
            v.option_id, o.name AS option_name, o.color AS option_color, ",
    account!("v.person_id"),
    " AS person_id, somebody.display_name AS person_name,
            v.person_id IS NOT NULL AS is_person, (v.person_id = $2) IS TRUE AS is_reader,
            v.target_page_id IS NOT NULL AS is_relation,
            CASE WHEN target.is_readable THEN v.target_page_id END AS target_id,
            CASE WHEN target.is_readable THEN target.title END AS target_title,
            CASE WHEN target.is_readable THEN target.icon END AS target_icon,
            (target.is_readable AND target.is_database) IS TRUE AS target_is_database,
            (target.is_readable AND target.trashed_at IS NOT NULL) IS TRUE AS target_is_trashed
       FROM (SELECT id FROM pages
              WHERE workspace_id = $1 AND id = ANY($5) AND (access_list_id IN (SELECT id FROM readable)) IS TRUE
             OFFSET 0) p
       CROSS JOIN LATERAL (
         SELECT * FROM property_values
          WHERE workspace_id = $1 AND page_id = p.id AND property_id = ANY($6) OFFSET 0) v
       LEFT JOIN property_options o
         ON o.workspace_id = $1 AND o.property_id = v.property_id AND o.id = v.option_id
       LEFT JOIN LATERAL (
         SELECT q.title, q.icon, q.trashed_at,
                EXISTS (SELECT 1 FROM databases d WHERE d.workspace_id = $1 AND d.page_id = q.id) AS is_database,
                (q.access_list_id IN (SELECT id FROM readable)) IS TRUE AS is_readable
           FROM pages q WHERE q.workspace_id = $1 AND q.id = v.target_page_id OFFSET 0) target ON TRUE ",
    named!("somebody", "v.person_id"),
    " ORDER BY o.position, o.id, lower(somebody.display_name), v.person_id, lower(target.title), v.target_page_id"
);

/// What a person is called for whoever is told of nobody, with an id that no account has: whoever asks, and everybody else,
/// who is called so in a text as well.
const YOU: &str = "you";
const SOMEONE: &str = "@Someone";

#[derive(FromRow)]
struct ValueRow {
    page_id: Uuid,
    property_id: Uuid,
    text_value: Option<String>,
    number_value: Option<f64>,
    first_day: Option<Date>,
    last_day: Option<Date>,
    option_id: Option<Uuid>,
    option_name: Option<String>,
    option_color: Option<String>,
    person_id: Option<Uuid>,
    person_name: Option<String>,
    is_person: bool,
    /// Whether the person is whoever reads this.
    is_reader: bool,
    is_relation: bool,
    target_id: Option<Uuid>,
    target_title: Option<String>,
    target_icon: Option<String>,
    target_is_database: bool,
    target_is_trashed: bool,
}

impl ValueRow {
    fn option(&self) -> Result<Option<PropertyOption>, DbError> {
        let (Some(id), Some(name), Some(color)) =
            (self.option_id, &self.option_name, &self.option_color)
        else {
            return Ok(None);
        };
        Ok(Some(PropertyOption {
            id: OptionId(id),
            name: decode(name.clone())?,
            color: decode(color.as_str())?,
        }))
    }

    /// Somebody whose account is gone is nobody. The assistant is told of nobody by name, and it has to know that there is
    /// somebody: or it would say that nobody is in charge of what somebody has in hand.
    fn somebody(&self, scope: &Scope) -> Result<Option<Person>, DbError> {
        if self.is_person && !scope.names_people() {
            let word = if self.is_reader { YOU } else { SOMEONE };
            return person(Some(Uuid::nil()), Some(word.to_owned()));
        }
        person(self.person_id, self.person_name.clone())
    }

    fn target(&self) -> Result<Option<RelatedPage>, DbError> {
        let (Some(id), Some(title)) = (self.target_id, &self.target_title) else {
            return Ok(None);
        };
        Ok(Some(RelatedPage {
            id: PageId(id),
            title: decode(title.clone())?,
            icon: self.target_icon.clone().map(decode).transpose()?,
            kind: PageKind::new(self.target_is_database),
            state: if self.target_is_trashed {
                RelatedState::Trashed
            } else {
                RelatedState::Live
            },
        }))
    }
}

/// Every one of `rows`, as `of` reads it, without those of which there is nothing to say.
fn all<T>(
    rows: &[ValueRow],
    of: impl Fn(&ValueRow) -> Result<Option<T>, DbError>,
) -> Result<Vec<T>, DbError> {
    rows.iter().filter_map(|row| of(row).transpose()).collect()
}

/// The one value that these rows are, all of one page and one property. `None` for people who are all gone.
fn value(
    scope: &Scope,
    kind: PropertyKind,
    rows: &[ValueRow],
) -> Result<Option<PropertyValue>, DbError> {
    let Some(first) = rows.first() else {
        return Ok(None);
    };
    Ok(match kind {
        PropertyKind::Text => {
            let text = first.text_value.clone().map(decode).transpose()?;
            text.map(|text| PropertyValue::Text { text })
        }
        PropertyKind::Url => {
            let url = first.text_value.clone().map(decode::<_, LinkHref>);
            url.transpose()?.map(|url| PropertyValue::Url { url })
        }
        PropertyKind::Number => {
            let number = first.number_value.map(decode::<_, CellNumber>);
            let number = number.transpose()?;
            number.map(|number| PropertyValue::Number { number })
        }
        PropertyKind::Checkbox => Some(PropertyValue::Checkbox { ticked: true }),
        PropertyKind::Date => first.first_day.map(|day| PropertyValue::Date {
            day: day.into(),
            last_day: first.last_day.map(Into::into),
        }),
        PropertyKind::Select => first
            .option()?
            .map(|option| PropertyValue::Select { option }),
        PropertyKind::MultiSelect => Some(PropertyValue::MultiSelect {
            options: all(rows, ValueRow::option)?,
        }),
        PropertyKind::Tags => {
            let tags = all(rows, |row| {
                let tag = row.option()?.map(|option| {
                    let name = decode(String::from(option.name))?;
                    let (id, color) = (TagId(option.id.0), option.color);
                    Ok(Tag { id, name, color })
                });
                tag.transpose()
            })?;
            Some(PropertyValue::Tags { tags })
        }
        PropertyKind::Person => {
            let people = all(rows, |row| row.somebody(scope))?;
            (!people.is_empty()).then_some(PropertyValue::Person { people })
        }
        PropertyKind::Relation => Some(PropertyValue::Relation {
            has_hidden: rows
                .iter()
                .any(|row| row.is_relation && row.target_id.is_none()),
            pages: all(rows, ValueRow::target)?,
        }),
    })
}

/// The values of some pages, by page and property. What is not there has none.
#[derive(Debug, Clone, Default)]
pub(crate) struct Values(BTreeMap<(PageId, PropertyId), PropertyValue>);

impl Values {
    /// What `pages` have of `properties`, for somebody who knows these.
    pub(crate) async fn read<'a>(
        conn: impl PgExecutor<'_>,
        scope: &Scope,
        pages: &[PageId],
        properties: impl IntoIterator<Item = &'a Property>,
    ) -> Result<Self, DbError> {
        let kinds: BTreeMap<PropertyId, PropertyKind> =
            properties.into_iter().map(|it| (it.id, it.kind)).collect();
        if pages.is_empty() || kinds.is_empty() {
            return Ok(Self::default());
        }
        let asked: Vec<Uuid> = kinds.keys().map(|property| property.0).collect();
        let rows = as_reader::<ValueRow>(VALUES, scope)
            .bind(uuids(pages))
            .bind(asked);
        let mut cells: BTreeMap<_, Vec<ValueRow>> = BTreeMap::new();
        for row in rows.fetch_all(conn).await? {
            let cell = (PageId(row.page_id), PropertyId(row.property_id));
            cells.entry(cell).or_default().push(row);
        }
        let mut values = BTreeMap::new();
        for ((page, property), rows) in cells {
            let Some(kind) = kinds.get(&property) else {
                continue;
            };
            if let Some(value) = value(scope, *kind, &rows)? {
                values.insert((page, property), value);
            }
        }
        Ok(Self(values))
    }

    pub(crate) fn get(&self, page: PageId, property: PropertyId) -> Option<&PropertyValue> {
        self.0.get(&(page, property))
    }

    /// The values that a page has, in the order of the properties.
    pub(crate) fn of_page<'a>(
        &self,
        page: PageId,
        properties: impl IntoIterator<Item = &'a Property>,
    ) -> Vec<NamedValue> {
        let values = properties.into_iter().filter_map(|property| {
            let value = self.get(page, property.id)?.clone();
            Some(NamedValue {
                property_id: property.id,
                name: property.name.clone(),
                value: Some(value),
            })
        });
        values.collect()
    }
}

impl Db {
    /// The properties of the workspace that the caller knows, by name, and for an admin those that can be brought back.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn properties(&self, scope: &Scope) -> Result<PropertyList, DbError> {
        let known = KnownProperties::of_workspace(&self.pool, scope);
        let deleted = deleted_of(&self.pool, scope, None);
        let (known, deleted) = tokio::try_join!(known, deleted)?;
        Ok(PropertyList {
            deleted,
            items: known.into_properties(),
            next: zettel_api::NoNext,
        })
    }

    /// The properties of a page with their values: the columns of the database that it is a row of, and whatever else it
    /// has a value of. Its tags are not among them.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn page_properties(&self, page: &PageAccess) -> Result<PagePropertyList, DbError> {
        let (scope, id) = (page.scope(), page.page_id());
        let pages = [id];
        let database = match page.placement() {
            Placement::Child { parent_id } => Some(parent_id),
            Placement::Root | Placement::Detached => None,
        };
        let here = Here {
            database,
            pages: &pages,
            and_others: false,
        };
        let known = KnownProperties::here(&self.pool, scope, here).await?;
        let is_no_tag = |property: &&Property| property.kind != PropertyKind::Tags;
        let shown: Vec<&Property> = known.iter().filter(is_no_tag).collect();
        let values = Values::read(&self.pool, scope, &pages, shown.iter().copied()).await?;
        let shown = shown.into_iter().map(|property| {
            let value = values.get(id, property.id).cloned();
            PageProperty::of(property.clone(), value)
        });
        Ok(PagePropertyList::from(shown.collect::<Vec<_>>()))
    }
}
