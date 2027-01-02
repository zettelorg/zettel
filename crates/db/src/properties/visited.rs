//! What pages have of the columns of their database, for somebody with a public link that shows values.
//!
//! **Every kind is decided about by itself** ([`value`]), so a new one is nothing to a visitor until somebody has thought about it.
//! Nothing here has the id of a person, and a page that the link does not show is no part of a relation: nobody can tell from a
//! value that there is one.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::types::Uuid;
use sqlx::types::time::Date;
use sqlx::{FromRow, PgConnection};
use zettel_api::{
    CellNumber, LinkHref, PageId, Property, PropertyId, PropertyKind, PublicOption, PublicPageRef,
    PublicValue,
};

use crate::DbError;
use crate::codec::{decode, uuids};
use crate::public::{Visitor, as_visitor, pages_shown, shown_cte};

/// What those of the pages `$7` that the link shows have of the properties `$8`. Somebody who is not in the workspace has no name.
const VALUES: &str = concat!(
    shown_cte!("$7::uuid[]"),
    "SELECT v.page_id, v.property_id, v.text_value, v.number_value, v.first_day, v.last_day,
            o.name AS option_name, o.color AS option_color, v.target_page_id, somebody.display_name AS person_name
       FROM shown JOIN link ON link.has_values
      CROSS JOIN LATERAL (
        SELECT * FROM property_values
         WHERE workspace_id = $1 AND page_id = shown.id AND property_id = ANY($8) OFFSET 0) v
       LEFT JOIN property_options o
         ON o.workspace_id = $1 AND o.property_id = v.property_id AND o.id = v.option_id
       LEFT JOIN LATERAL (
         SELECT u.display_name FROM memberships m JOIN users u ON u.id = m.user_id
          WHERE m.workspace_id = $1 AND m.user_id = v.person_id OFFSET 0) somebody ON TRUE
      ORDER BY o.position, o.id, lower(somebody.display_name), v.person_id"
);

#[derive(FromRow)]
struct ValueRow {
    page_id: Uuid,
    property_id: Uuid,
    text_value: Option<String>,
    number_value: Option<f64>,
    first_day: Option<Date>,
    last_day: Option<Date>,
    option_name: Option<String>,
    option_color: Option<String>,
    target_page_id: Option<Uuid>,
    person_name: Option<String>,
}

impl ValueRow {
    fn option(&self) -> Result<Option<PublicOption>, DbError> {
        let (Some(name), Some(color)) = (&self.option_name, &self.option_color) else {
            return Ok(None);
        };
        Ok(Some(PublicOption {
            name: decode(name.clone())?,
            color: decode(color.as_str())?,
        }))
    }
}

/// The pages that the link shows, by id.
type Shown = BTreeMap<PageId, PublicPageRef>;

fn options(rows: &[ValueRow]) -> Result<Vec<PublicOption>, DbError> {
    rows.iter()
        .filter_map(|row| row.option().transpose())
        .collect()
}

/// The one value that these rows are, all of one page and one property. `None` if there is nothing to tell.
fn value(
    kind: PropertyKind,
    rows: &[ValueRow],
    shown: &Shown,
) -> Result<Option<PublicValue>, DbError> {
    let Some(first) = rows.first() else {
        return Ok(None);
    };
    Ok(match kind {
        PropertyKind::Text => {
            let text = first.text_value.clone();
            text.map(|text| PublicValue::Text { text })
        }
        // Whether it leads into this server is asked where the address of the server is known.
        PropertyKind::Url => {
            let url = first.text_value.clone().map(decode::<_, LinkHref>);
            url.transpose()?.map(|url| PublicValue::Url { url })
        }
        PropertyKind::Number => {
            let number = first.number_value.map(decode::<_, CellNumber>);
            number
                .transpose()?
                .map(|number| PublicValue::Number { number })
        }
        PropertyKind::Checkbox => Some(PublicValue::Checkbox { ticked: true }),
        PropertyKind::Date => first.first_day.map(|day| PublicValue::Date {
            day: day.into(),
            last_day: first.last_day.map(Into::into),
        }),
        PropertyKind::Select => first.option()?.map(|option| PublicValue::Select { option }),
        PropertyKind::MultiSelect => Some(options(rows)?)
            .filter(|options| !options.is_empty())
            .map(|options| PublicValue::MultiSelect { options }),
        // Somebody has made the tags a column of this database, beside the others that the link shows. These are the tags of this
        // page: which others there are is not said.
        PropertyKind::Tags => Some(options(rows)?)
            .filter(|tags| !tags.is_empty())
            .map(|tags| PublicValue::Tags { tags }),
        // By name alone, like somebody whom a text mentions.
        PropertyKind::Person => {
            let names = rows
                .iter()
                .map(|row| row.person_name.clone().map(decode).transpose());
            Some(PublicValue::Person {
                people: names.collect::<Result<_, _>>()?,
            })
        }
        PropertyKind::Relation => {
            let targets = rows
                .iter()
                .filter_map(|row| shown.get(&PageId(row.target_page_id?)));
            let mut pages: Vec<PublicPageRef> = targets.cloned().collect();
            pages.sort_by_key(|page| (page.title.as_str().to_lowercase(), page.page_id));
            (!pages.is_empty()).then_some(PublicValue::Relation { pages })
        }
    })
}

/// The values of some pages, by page and property. What is not there has none that a visitor may know of.
#[derive(Debug, Clone, Default)]
pub(crate) struct VisitedValues(BTreeMap<(PageId, PropertyId), PublicValue>);

impl VisitedValues {
    /// What `pages` have of `columns`, which are those of a database that the link shows.
    pub(crate) async fn read<'a>(
        conn: &mut PgConnection,
        visitor: &Visitor,
        pages: &[PageId],
        columns: impl IntoIterator<Item = &'a Property>,
    ) -> Result<Self, DbError> {
        let kinds: BTreeMap<PropertyId, PropertyKind> =
            columns.into_iter().map(|it| (it.id, it.kind)).collect();
        if pages.is_empty() || kinds.is_empty() {
            return Ok(Self::default());
        }
        let asked: Vec<Uuid> = kinds.keys().map(|property| property.0).collect();
        let rows = as_visitor::<ValueRow>(VALUES, visitor)
            .bind(uuids(pages))
            .bind(asked);
        let rows = rows.fetch_all(&mut *conn).await?;
        let related = rows.iter().filter_map(|row| row.target_page_id.map(PageId));
        let related: BTreeSet<PageId> = related.collect();
        let shown = pages_shown(conn, visitor, &related).await?;
        let shown: Shown = shown.into_iter().map(|page| (page.page_id, page)).collect();
        let mut cells: BTreeMap<_, Vec<ValueRow>> = BTreeMap::new();
        for row in rows {
            let cell = (PageId(row.page_id), PropertyId(row.property_id));
            cells.entry(cell).or_default().push(row);
        }
        let mut values = BTreeMap::new();
        for ((page, property), rows) in cells {
            if let Some(kind) = kinds.get(&property)
                && let Some(value) = value(*kind, &rows, &shown)?
            {
                values.insert((page, property), value);
            }
        }
        Ok(Self(values))
    }

    pub(crate) fn get(&self, page: PageId, property: PropertyId) -> Option<&PublicValue> {
        self.0.get(&(page, property))
    }
}
