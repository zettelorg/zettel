//! What the filters, the sorts and the groups of a view are about, of every row that its reader can open.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::types::Uuid;
use sqlx::types::time::{Date, OffsetDateTime};
use sqlx::{FromRow, PgConnection};
use zettel_api::{Comparison, Day, PageId, PropertyId, RowField};

use crate::access::{as_reader, readable_cte};
use crate::databases::{Operand, Resolved, Subject};
use crate::public::{Visitor, as_visitor, pages_shown, shown_cte};
use crate::{DbError, Scope};

/// Whether a text, folded already, passes the test `t`: it has the words as a part of it, or is just these.
macro_rules! passes {
    ($folded:literal) => {
        concat!(
            "CASE WHEN t.is_part THEN strpos(",
            $folded,
            ", t.words) > 0 ELSE ",
            $folded,
            " = t.words END"
        )
    };
}

/// Every live row of the database `$5`. `$6`, `$7` and `$8` are the tests of titles: their numbers, whether each asks for a
/// part, and the words. `$9` says whether rows are sorted by their titles: a key for that takes some time.
const ROWS: &str = concat!(
    readable_cte!(),
    ", t AS MATERIALIZED (
       SELECT nth, is_part, folded(words) AS words FROM unnest($6::int[], $7::bool[], $8::text[]) AS t (nth, is_part, words)
     )
     SELECT p.id, p.position, p.created_at, p.updated_at, p.created_by, p.title = '' AS is_untitled,
            CASE WHEN $9 THEN sort_key(p.title) END AS title_key,
            CASE WHEN cardinality($6::int[]) > 0
                 THEN ARRAY(SELECT t.nth FROM (SELECT folded(p.title) AS words OFFSET 0) title, t WHERE ",
    passes!("title.words"),
    ") ELSE '{}' END AS hits
       FROM pages p
      WHERE p.workspace_id = $1 AND p.parent_id = $5 AND p.trashed_at IS NULL
        AND (p.access_list_id IN (SELECT id FROM readable)) IS TRUE"
);

/// What those rows have of the properties `$6`. `$7` to `$10` are the tests of texts: their numbers, their properties, whether
/// each asks for a part, and the words. A page that a relation names and the reader cannot open is not there.
///
/// It goes from row to row, so that a property of the workspace that a hundred thousand other pages have a value of costs
/// nothing here.
const VALUES: &str = concat!(
    readable_cte!(),
    ", t AS MATERIALIZED (
       SELECT nth, property, is_part, folded(words) AS words
         FROM unnest($7::int[], $8::uuid[], $9::bool[], $10::text[]) AS t (nth, property, is_part, words)
     )
     SELECT v.page_id, v.property_id, sort_key(v.text_value) AS key, v.number_value, v.first_day, v.last_day,
            coalesce(v.option_id, v.person_id, v.target_page_id) AS thing, v.target_page_id,
            CASE WHEN v.text_value IS NOT NULL AND cardinality($7::int[]) > 0
                 THEN ARRAY(SELECT t.nth FROM t WHERE t.property = v.property_id AND ",
    passes!("v.folded_value"),
    ") ELSE '{}' END AS hits
       FROM (SELECT p.id FROM pages p
              WHERE p.workspace_id = $1 AND p.parent_id = $5 AND p.trashed_at IS NULL
                AND (p.access_list_id IN (SELECT id FROM readable)) IS TRUE OFFSET 0) p
      CROSS JOIN LATERAL (
        SELECT * FROM property_values
         WHERE workspace_id = $1 AND page_id = p.id AND property_id = ANY($6) OFFSET 0) v
      WHERE v.target_page_id IS NULL
         OR (SELECT q.access_list_id IN (SELECT id FROM readable) FROM pages q
              WHERE q.workspace_id = $1 AND q.id = v.target_page_id) IS TRUE"
);

/// [`ROWS`] for somebody with a public link that shows values and the database `$7`: the rows that it shows. Who has made a row is
/// not told to them, so none was made by anybody.
const VISITED_ROWS: &str = concat!(
    shown_cte!("ARRAY[$7::uuid]"),
    ", t AS MATERIALIZED (
       SELECT nth, is_part, folded(words) AS words FROM unnest($8::int[], $9::bool[], $10::text[]) AS t (nth, is_part, words)
     )
     SELECT p.id, p.position, p.created_at, p.updated_at, NULL::uuid AS created_by, p.title = '' AS is_untitled,
            CASE WHEN $11 THEN sort_key(p.title) END AS title_key,
            CASE WHEN cardinality($8::int[]) > 0
                 THEN ARRAY(SELECT t.nth FROM (SELECT folded(p.title) AS words OFFSET 0) title, t WHERE ",
    passes!("title.words"),
    ") ELSE '{}' END AS hits
       FROM shown JOIN link ON link.has_values
       JOIN pages p ON p.workspace_id = $1 AND p.parent_id = shown.id AND p.trashed_at IS NULL
        AND p.access_list_id IN (SELECT id FROM lists)"
);

/// [`VALUES`] for them. Everybody who is not in the workspace is the same nobody, and which pages a relation names is for
/// [`visited`] to compare with those that the link shows.
const VISITED_VALUES: &str = concat!(
    shown_cte!("ARRAY[$7::uuid]"),
    ", t AS MATERIALIZED (
       SELECT nth, property, is_part, folded(words) AS words
         FROM unnest($9::int[], $10::uuid[], $11::bool[], $12::text[]) AS t (nth, property, is_part, words)
     )
     SELECT v.page_id, v.property_id, sort_key(v.text_value) AS key, v.number_value, v.first_day, v.last_day,
            CASE WHEN v.person_id IS NULL THEN coalesce(v.option_id, v.target_page_id)
                 WHEN (SELECT TRUE FROM memberships m WHERE m.workspace_id = $1 AND m.user_id = v.person_id) THEN v.person_id
                 ELSE '00000000-0000-0000-0000-000000000000'::uuid END AS thing, v.target_page_id,
            CASE WHEN v.text_value IS NOT NULL AND cardinality($9::int[]) > 0
                 THEN ARRAY(SELECT t.nth FROM t WHERE t.property = v.property_id AND ",
    passes!("v.folded_value"),
    ") ELSE '{}' END AS hits
       FROM (SELECT p.id FROM shown JOIN link ON link.has_values
               JOIN pages p ON p.workspace_id = $1 AND p.parent_id = shown.id AND p.trashed_at IS NULL
                AND p.access_list_id IN (SELECT id FROM lists) OFFSET 0) p
      CROSS JOIN LATERAL (
        SELECT * FROM property_values
         WHERE workspace_id = $1 AND page_id = p.id AND property_id = ANY($8) OFFSET 0) v"
);

#[derive(FromRow)]
struct RowRow {
    id: Uuid,
    position: String,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
    created_by: Option<Uuid>,
    is_untitled: bool,
    title_key: Option<String>,
    hits: Vec<i32>,
}

#[derive(FromRow)]
struct FactRow {
    page_id: Uuid,
    property_id: Uuid,
    key: Option<String>,
    number_value: Option<f64>,
    first_day: Option<Date>,
    last_day: Option<Date>,
    thing: Option<Uuid>,
    /// The same, if it is a page.
    target_page_id: Option<Uuid>,
    hits: Vec<i32>,
}

/// What a row has of one property. A property that it has no value of has none of these.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Fact {
    /// By which a text is sorted.
    pub(super) key: Option<String>,
    pub(super) number: Option<f64>,
    /// The first day and the last, which may be the same.
    pub(super) days: Option<(Day, Day)>,
    /// Options, tags, people or pages.
    pub(super) things: BTreeSet<Uuid>,
}

/// One row, as far as it matters.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Facts {
    pub(super) id: PageId,
    pub(super) position: String,
    pub(super) created_at: OffsetDateTime,
    pub(super) updated_at: OffsetDateTime,
    pub(super) created_by: Option<Uuid>,
    pub(super) is_untitled: bool,
    pub(super) title_key: Option<String>,
    /// The numbers of the tests that its texts pass, in the order of [`Resolved::all_tests`].
    pub(super) hits: BTreeSet<usize>,
    pub(super) of: BTreeMap<PropertyId, Fact>,
}

impl From<RowRow> for Facts {
    fn from(row: RowRow) -> Self {
        Self {
            id: PageId(row.id),
            position: row.position,
            created_at: row.created_at,
            updated_at: row.updated_at,
            created_by: row.created_by,
            is_untitled: row.is_untitled,
            title_key: row.title_key,
            hits: numbers(&row.hits),
            of: BTreeMap::new(),
        }
    }
}

fn numbers(hits: &[i32]) -> BTreeSet<usize> {
    hits.iter()
        .filter_map(|nth| usize::try_from(*nth).ok())
        .collect()
}

/// The tests of texts, as columns of a statement.
#[derive(Debug, Default)]
struct TextTests {
    numbers: Vec<i32>,
    properties: Vec<Uuid>,
    are_parts: Vec<bool>,
    words: Vec<String>,
}

impl TextTests {
    fn add(&mut self, nth: usize, property: Uuid, (is, words): (Comparison, &str)) {
        let Ok(nth) = i32::try_from(nth) else {
            return;
        };
        self.numbers.push(nth);
        self.properties.push(property);
        let is_part = matches!(is, Comparison::Contains | Comparison::Lacks);
        self.are_parts.push(is_part);
        self.words.push(words.to_owned());
    }
}

/// What has to be read for a setup.
#[derive(Debug, Default)]
struct Wanted {
    properties: BTreeSet<PropertyId>,
    titles: TextTests,
    texts: TextTests,
    by_title: bool,
}

impl Wanted {
    fn of(setup: &Resolved) -> Self {
        let mut wanted = Self::default();
        for (nth, test) in setup.all_tests().enumerate() {
            match (test.subject, &test.with) {
                (Subject::Field(RowField::Title), Operand::Text(words)) => {
                    wanted.titles.add(nth, Uuid::nil(), (test.is, words));
                }
                (Subject::Property(property, _), Operand::Text(words)) => {
                    wanted.texts.add(nth, property.0, (test.is, words));
                    wanted.properties.insert(property);
                }
                (Subject::Property(property, _), _) => {
                    wanted.properties.insert(property);
                }
                (Subject::Field(_), _) => {}
            }
        }
        for (subject, _) in &setup.sorts {
            match subject {
                Subject::Property(property, _) => {
                    wanted.properties.insert(*property);
                }
                Subject::Field(field) => wanted.by_title |= *field == RowField::Title,
            }
        }
        let by = setup.group_by.map(|(property, _)| property);
        wanted
            .properties
            .extend(by.into_iter().chain(setup.date_property));
        wanted
    }
}

/// Every row of a database that `scope` can open, in no order, with what the setup asks of it.
pub(super) async fn read(
    conn: &mut PgConnection,
    scope: &Scope,
    database: PageId,
    setup: &Resolved,
) -> Result<Vec<Facts>, DbError> {
    let Wanted {
        properties,
        titles,
        texts,
        by_title,
    } = Wanted::of(setup);
    let rows = as_reader::<RowRow>(ROWS, scope)
        .bind(database.0)
        .bind(titles.numbers)
        .bind(titles.are_parts)
        .bind(titles.words)
        .bind(by_title);
    let rows = rows.fetch_all(&mut *conn).await?;
    let mut rows: Vec<Facts> = rows.into_iter().map(Facts::from).collect();
    if properties.is_empty() || rows.is_empty() {
        return Ok(rows);
    }
    let asked: Vec<Uuid> = properties.iter().map(|property| property.0).collect();
    let facts = as_reader::<FactRow>(VALUES, scope)
        .bind(database.0)
        .bind(asked)
        .bind(texts.numbers)
        .bind(texts.properties)
        .bind(texts.are_parts)
        .bind(texts.words);
    let facts = facts.fetch_all(conn).await?;
    put(&mut rows, facts);
    Ok(rows)
}

/// The same for somebody with a public link: every row that it shows, with what they may know of each.
pub(super) async fn visited(
    conn: &mut PgConnection,
    visitor: &Visitor,
    database: PageId,
    setup: &Resolved,
) -> Result<Vec<Facts>, DbError> {
    let Wanted {
        properties,
        titles,
        texts,
        by_title,
    } = Wanted::of(setup);
    let rows = as_visitor::<RowRow>(VISITED_ROWS, visitor)
        .bind(database.0)
        .bind(titles.numbers)
        .bind(titles.are_parts)
        .bind(titles.words)
        .bind(by_title);
    let rows = rows.fetch_all(&mut *conn).await?;
    let mut rows: Vec<Facts> = rows.into_iter().map(Facts::from).collect();
    if properties.is_empty() || rows.is_empty() {
        return Ok(rows);
    }
    let asked: Vec<Uuid> = properties.iter().map(|property| property.0).collect();
    let facts = as_visitor::<FactRow>(VISITED_VALUES, visitor)
        .bind(database.0)
        .bind(asked)
        .bind(texts.numbers)
        .bind(texts.properties)
        .bind(texts.are_parts)
        .bind(texts.words);
    let mut facts = facts.fetch_all(&mut *conn).await?;
    // A page that no test asks about makes no difference, whether or not the link shows it.
    facts.retain(|fact| match fact.target_page_id {
        Some(page) => setup.asks_about(PropertyId(fact.property_id), page),
        None => true,
    });
    let related = facts.iter().filter_map(|fact| fact.target_page_id);
    let related: BTreeSet<PageId> = related.map(PageId).collect();
    let shown = pages_shown(conn, visitor, &related).await?;
    let shown: BTreeSet<Uuid> = shown.into_iter().map(|page| page.page_id.0).collect();
    facts.retain(|fact| fact.target_page_id.is_none_or(|page| shown.contains(&page)));
    put(&mut rows, facts);
    Ok(rows)
}

/// Gives each row what it has.
fn put(rows: &mut [Facts], facts: Vec<FactRow>) {
    rows.sort_unstable_by_key(|row| row.id);
    for fact in facts {
        let at = rows.binary_search_by_key(&PageId(fact.page_id), |row| row.id);
        if let Some(row) = at.ok().and_then(|at| rows.get_mut(at)) {
            row.hits.extend(numbers(&fact.hits));
            let of = row.of.entry(PropertyId(fact.property_id)).or_default();
            of.key = fact.key.or(of.key.take());
            of.number = fact.number_value.or(of.number);
            let last = fact.last_day.or(fact.first_day);
            let days = fact.first_day.zip(last);
            of.days = days
                .map(|(first, last)| (first.into(), last.into()))
                .or(of.days);
            of.things.extend(fact.thing);
        }
    }
}
