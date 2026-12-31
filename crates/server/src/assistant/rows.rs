//! What a model is told of the properties of a page, and what a database answers it.
//!
//! Every row that is shown is given to the turn first, as every page that was read, and so is every page that a value
//! names. A count and a sum are of all rows that the person can open: their source is the database.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde_json::Value;
use zettel_api::{
    Database, MarkdownBody, PageId, PagePropertyList, Property, PropertyOrNone, PropertyRef,
    PropertyValue, RelatedPage, RowGroup, RowLimit, RowList, RowsGroup, SearchRows,
};
use zettel_db::assistant::Lookup;

use super::ask::{ASK, Asked, Question};
use super::inside::{NotRead, Read, ReadPage, ReadRow, ReadValue};
use super::look::{Looking, MARK, Nothing, Sheet, number, titled};
use super::values::{self, columns, in_words, yes_or_no};

/// The most of the values of one row, in bytes. Whoever wants all of them reads its page.
const ROW: usize = 2_000;
/// What stands for the values that have no room.
const MORE: &str = "There is more, and no room for it.";
/// How many parts of a thousand rows are added up.
const PARTS: usize = 5;

/// What a page is beside its text.
pub(super) struct Beside {
    properties: Option<Read<PagePropertyList>>,
    database: Option<(Read<Database>, u32)>,
}

impl Beside {
    /// Whether what is below the page are rows.
    pub(super) fn is_database(&self) -> bool {
        self.database.is_some()
    }

    /// The pages that its values name.
    pub(super) fn linked(&self) -> impl Iterator<Item = PageId> {
        let values = self.properties.iter().flat_map(Read::values);
        let values = values.filter_map(|(_, value)| value);
        values.flat_map(ReadValue::pages).map(|(page, _)| page.id())
    }
}

/// All rows, or what is left out.
fn rows_of(question: &Question<'_>) -> SearchRows {
    SearchRows {
        fits: Some(question.fits),
        filter_groups: Some(question.filters.clone()),
        sorts: Some(question.sort.clone().into_iter().collect()),
        columns: Some(Vec::new()),
        ..SearchRows::default()
    }
}

/// What rows have together in one column of numbers.
#[derive(Debug, Default)]
struct Sums {
    of_all: Sum,
    /// By the name of the group, as [`group_name`] has it.
    of_groups: BTreeMap<String, Sum>,
    /// Whether there are rows that were not looked at.
    in_part: bool,
}

#[derive(Debug, Default, Clone, Copy)]
struct Sum {
    of: f64,
    /// How many rows have a number.
    rows: usize,
}

impl Sum {
    fn add(&mut self, number: f64) {
        self.of += number;
        self.rows += 1;
    }
}

const WITHOUT: &str = "without a value";

fn group_name(group: &RowsGroup) -> &str {
    match (group.group.group(), &group.name) {
        (RowGroup::Ticked, _) => yes_or_no(true),
        (RowGroup::Unticked, _) => yes_or_no(false),
        (RowGroup::Thing(_), Some(name)) => name,
        (RowGroup::Thing(_), None) | (RowGroup::None, _) => WITHOUT,
    }
}

/// The group that a row with this value is in.
fn group_of(value: Option<ReadValue<'_>>, by: &Property) -> String {
    match value.map(ReadValue::value) {
        Some(PropertyValue::Select { option }) => option.name.as_str().to_owned(),
        Some(PropertyValue::Checkbox { ticked }) => yes_or_no(*ticked).to_owned(),
        // One that is not ticked has no value.
        _ if by.options.is_none() => yes_or_no(false).to_owned(),
        _ => WITHOUT.to_owned(),
    }
}

/// `None` for what is not there.
fn if_there<T>(read: Result<Read<T>, NotRead>) -> Result<Option<Read<T>>, NotRead> {
    match read {
        Ok(read) => Ok(Some(read)),
        Err(NotRead::NotThere) => Ok(None),
        Err(why @ (NotRead::Refused(_) | NotRead::Failed)) => Err(why),
    }
}

/// What a database has answered.
struct Answered {
    rows: Read<RowList>,
    groups: Vec<RowsGroup>,
    sums: Option<Sums>,
}

impl Looking<'_> {
    /// What a page is beside its text. A page that is no database is none, and one that has gone since has nothing.
    pub(super) async fn beside(&self, page: PageId) -> Result<Beside, NotRead> {
        let values = format!("/pages/{}/properties", page.0);
        let (properties, database) = tokio::join!(
            self.person.get(self.workspace, &values),
            self.database(page),
        );
        let database = match if_there(database)? {
            None => None,
            Some(database) => {
                let all = SearchRows {
                    columns: Some(Vec::new()),
                    limit: Some(RowLimit::MIN),
                    ..SearchRows::default()
                };
                let rows = if_there(self.rows(page, &all).await)?;
                rows.map(|rows| (database, rows.answer().count))
            }
        };
        Ok(Beside {
            properties: if_there(properties)?,
            database,
        })
    }

    async fn database(&self, page: PageId) -> Result<Read<Database>, NotRead> {
        let path = format!("/databases/{}", page.0);
        self.person.get(self.workspace, &path).await
    }

    async fn rows(&self, database: PageId, asked: &SearchRows) -> Result<Read<RowList>, NotRead> {
        let path = format!("/databases/{}/search", database.0);
        let asked = serde_json::to_value(asked).map_err(|error| {
            tracing::error!(%error, "a question for rows cannot be written");
            NotRead::Failed
        })?;
        self.person.search(self.workspace, &path, &asked).await
    }

    /// The properties of a page, and what it is as a database, in at most half of the room that there is.
    pub(super) fn say_beside(
        &mut self,
        body: &Read<MarkdownBody>,
        beside: &Beside,
        there: &BTreeSet<PageId>,
        sheet: &mut Sheet,
    ) {
        let most = sheet.left() / 2;
        let mut lines = String::new();
        if let Some(properties) = &beside.properties {
            self.say_database_above(body, properties, there, &mut lines);
            let values = properties.values();
            self.say_values(values, (there, most, "\n"), &mut lines);
            let without = properties.values().filter(|(_, value)| value.is_none());
            let without: Vec<_> = without.map(|(name, _)| name).collect();
            if !without.is_empty() {
                let line = format!("Without a value: {}\n", without.join(", "));
                if lines.len() + line.len() <= most {
                    lines += &line;
                }
            }
        }
        if let Some((database, rows)) = &beside.database {
            let all = &database.answer().columns;
            let _always_fits = writeln!(
                lines,
                "This page is a database. Rows: {rows}. Ask {ASK} for them. The columns:\n{}",
                columns(all, most.saturating_sub(lines.len() + NOTE)).trim_end()
            );
        }
        if lines.len() <= sheet.left() {
            sheet.text += &lines;
        }
    }

    /// Of which database the page is a row, if one of its properties belongs to the page that it is in.
    fn say_database_above(
        &mut self,
        body: &Read<MarkdownBody>,
        properties: &Read<PagePropertyList>,
        there: &BTreeSet<PageId>,
        lines: &mut String,
    ) {
        let Some((above, title)) = body.above() else {
            return;
        };
        let mut all = properties.answer().items.iter();
        let is_row = all.any(|property| property.database_id == Some(above.id()));
        if !is_row || !there.contains(&above.id()) {
            return;
        }
        if let Some(number) = self.give_aside(above) {
            let title = titled(title.as_str());
            let _always_fits =
                writeln!(lines, "It is a row of the database {title} [[s{number}]].");
        }
    }

    /// Each value with the name of its column, as many as there is room for in `most` bytes.
    fn say_values<'v>(
        &mut self,
        values: impl Iterator<Item = (&'v str, Option<ReadValue<'v>>)>,
        (there, most, between): (&BTreeSet<PageId>, usize, &str),
        lines: &mut String,
    ) {
        let values = values.filter_map(|(name, value)| Some((name, value?)));
        for (name, value) in values {
            // A page is given only once it is known that its line fits: nothing that was not said is a source.
            let longest = in_words(value, |(_, page)| {
                format!("{}{}", titled(page.title.as_str()), " ".repeat(MARK))
            });
            let line = name.len() + longest.len() + between.len() + ": ".len();
            if lines.len() + line + MORE.len() > most {
                lines.push_str(MORE);
                lines.push_str(between);
                break;
            }
            let words = in_words(value, |related| self.called(related, there));
            let _always_fits = write!(lines, "{name}: {words}{between}");
        }
    }

    /// A page that a value names, by its title and its mark. Nothing of one that is not there for the assistant.
    fn called(
        &mut self,
        (page, related): (ReadPage, &RelatedPage),
        there: &BTreeSet<PageId>,
    ) -> String {
        let given = there.contains(&page.id()).then(|| self.give_aside(page));
        match given.flatten() {
            Some(number) => format!("{} [[s{number}]]", titled(related.title.as_str())),
            None => "another page".to_owned(),
        }
    }

    /// Asks a database.
    pub(super) async fn ask(&mut self, input: &Value) -> Result<String, Nothing> {
        let page = number(&input["database"]).and_then(|number| self.known(number));
        let page = page.ok_or_else(|| {
            Nothing::says(
                "No page has this number here. A database is a page: search for it first, and take the number from its mark.",
            )
        })?;
        self.turn.look_up(Lookup::Page { page });
        let database = self.database(page).await.map_err(|why| match why {
            NotRead::NotThere => Nothing::says(
                "This page is no database, or it is not there any more. A page that is one says so when you read it, and a \
                 row says which database it belongs to.",
            ),
            why @ (NotRead::Refused(_) | NotRead::Failed) => why.into(),
        })?;
        let shown = |value: &Value| number(value).and_then(|number| self.known(number));
        let asked = Asked {
            columns: &database.answer().columns,
            page: &shown,
        };
        let question = asked.read(input).map_err(Nothing)?;
        let answered = self.answered(page, &question).await;
        let answered = answered.map_err(|why| match why {
            NotRead::Refused(words) => Nothing(asked.wrong(&words)),
            why @ (NotRead::NotThere | NotRead::Failed) => why.into(),
        })?;
        self.say_answer(&database, &question, &answered).await
    }

    async fn answered(
        &self,
        database: PageId,
        question: &Question<'_>,
    ) -> Result<Answered, NotRead> {
        let (rows, groups, sums) = tokio::try_join!(
            self.shown_rows(database, question),
            self.groups(database, question),
            self.sums(database, question),
        )?;
        Ok(Answered { rows, groups, sums })
    }

    /// The rows to show, with all of their values.
    async fn shown_rows(
        &self,
        database: PageId,
        question: &Question<'_>,
    ) -> Result<Read<RowList>, NotRead> {
        let mut asked = rows_of(question);
        if question.skip > 0 {
            asked.limit = Some(limit(question.skip));
            let before = self.rows(database, &asked).await?;
            asked.after.clone_from(&before.answer().next);
            if asked.after.is_none() {
                // Nothing comes after so many. What there is says how many there are.
                asked.limit = Some(RowLimit::MIN);
                return self.rows(database, &asked).await;
            }
        }
        asked.limit = Some(limit(question.rows));
        // As the database has them.
        asked.columns = None;
        self.rows(database, &asked).await
    }

    async fn groups(
        &self,
        database: PageId,
        question: &Question<'_>,
    ) -> Result<Vec<RowsGroup>, NotRead> {
        let Some(by) = question.count_by else {
            return Ok(Vec::new());
        };
        let asked = SearchRows {
            group_by: PropertyOrNone::try_from(by.id.0.to_string()).ok(),
            limit: Some(RowLimit::MIN),
            ..rows_of(question)
        };
        Ok(self.rows(database, &asked).await?.answer().groups.clone())
    }

    async fn sums(
        &self,
        database: PageId,
        question: &Question<'_>,
    ) -> Result<Option<Sums>, NotRead> {
        let Some(of) = question.sum_of else {
            return Ok(None);
        };
        let wanted = [Some(of), question.count_by].into_iter().flatten();
        let wanted = wanted.map(|column| PropertyRef::from(column.id));
        let mut asked = SearchRows {
            columns: Some(wanted.collect()),
            limit: Some(RowLimit::MAX),
            ..rows_of(question)
        };
        let mut sums = Sums::default();
        for _ in 0..PARTS {
            let part = self.rows(database, &asked).await?;
            for row in part.rows() {
                let Some(PropertyValue::Number { number }) = row.value(of).map(ReadValue::value)
                else {
                    continue;
                };
                let number = f64::from(*number);
                sums.of_all.add(number);
                if let Some(by) = question.count_by {
                    let group = group_of(row.value(by), by);
                    sums.of_groups.entry(group).or_default().add(number);
                }
            }
            asked.after.clone_from(&part.answer().next);
            sums.in_part = asked.after.is_some();
            if !sums.in_part {
                break;
            }
        }
        Ok(Some(sums))
    }

    async fn say_answer(
        &mut self,
        database: &Read<Database>,
        question: &Question<'_>,
        answered: &Answered,
    ) -> Result<String, Nothing> {
        let all = &database.answer().columns;
        let is_shown = answered.rows.answer().count > question.skip && question.rows > 0;
        let rows: Vec<ReadRow<'_>> = answered.rows.rows().filter(|_| is_shown).collect();
        let named = rows.iter().flat_map(|row| {
            let values = all.iter().filter_map(|column| row.value(column));
            values.flat_map(ReadValue::pages).map(|(page, _)| page.id())
        });
        let there = self.there(&named.collect()).await?;
        let mut sheet = Sheet::new(self.most);
        let title = titled(database.answer().title.as_str());
        if title.len() + MARK + NOTE > sheet.left() {
            return Err(Nothing::no_room());
        }
        let number = self.give(database.page()).ok_or_else(Nothing::enough)?;
        let count = answered.rows.answer().count;
        let of = if question.filters.is_empty() {
            "Rows"
        } else {
            "Rows that fit"
        };
        let _always_fits = writeln!(sheet.text, "[[s{number}]] {title}\n{of}: {count}");
        say_totals(question, answered, &mut sheet);
        let mut shown = 0_u32;
        for row in rows {
            let mut lines = format!("{}\n", titled(row.title()));
            let most = ROW.min(sheet.left().saturating_sub(MARK + NOTE));
            let values = all
                .iter()
                .map(|column| (column.name.as_str(), row.value(column)));
            if lines.len() > most {
                break;
            }
            let Some(number) = self.give(row.page()) else {
                break;
            };
            self.say_values(values, (&there, most, "\n"), &mut lines);
            shown += 1;
            let _always_fits = write!(sheet.text, "\n[[s{number}]] {lines}");
        }
        if let Some(words) = rest(question, count, shown) {
            sheet.note(&words);
        }
        Ok(sheet.text)
    }
}

/// What is kept free beside a title and beside columns.
const NOTE: usize = 200;

/// `rows` as a limit: one row at least.
fn limit(rows: u32) -> RowLimit {
    let rows = u16::try_from(rows).unwrap_or(u16::MAX);
    RowLimit::try_from(rows.max(1)).unwrap_or(RowLimit::MAX)
}

/// The rows of each group, and what a column of numbers comes to.
fn say_totals(question: &Question<'_>, answered: &Answered, sheet: &mut Sheet) {
    let mut lines = String::new();
    let sum_of = question.sum_of.zip(answered.sums.as_ref());
    if let Some((column, sums)) = sum_of {
        let _always_fits = writeln!(
            lines,
            "Sum of {}: {} (of the {} rows that have one)",
            column.name.as_str(),
            values::number(sums.of_all.of),
            sums.of_all.rows
        );
        if sums.in_part {
            let _always_fits = writeln!(
                lines,
                "There are too many rows to add up: this is the sum of the first {} alone. Ask with a filter.",
                PARTS * usize::from(RowLimit::MAX.get())
            );
        }
    }
    if let Some(by) = question.count_by {
        let _always_fits = writeln!(lines, "By {}:", by.name.as_str());
        for group in &answered.groups {
            let name = group_name(group);
            let _always_fits = write!(lines, "- {name}: {} rows", group.count);
            if let Some((_, sums)) = sum_of {
                let sum = sums.of_groups.get(name).copied().unwrap_or_default();
                let _always_fits = write!(lines, ", sum {}", values::number(sum.of));
            }
            lines.push('\n');
        }
    }
    if lines.len() <= sheet.left() {
        sheet.text += &lines;
    } else {
        sheet.note("There is no room for the counts. Ask for them with `rows` 0, or with a filter");
    }
}

/// What is to say of the rows that are not shown.
fn rest(question: &Question<'_>, count: u32, shown: u32) -> Option<String> {
    if count == 0 {
        return Some(if question.filters.is_empty() {
            "The database has no rows.".to_owned()
        } else {
            "No row fits. Look at the filters again before you say that there is none: the word can be another one."
                .to_owned()
        });
    }
    if question.skip >= count {
        return Some(format!(
            "There are only {count} rows, and none from there on."
        ));
    }
    if question.rows == 0 {
        return None;
    }
    let last = question.skip + shown;
    if last >= count {
        return None;
    }
    Some(if shown == 0 {
        "There is no room for a row. Ask for fewer at once, or answer with what you have."
            .to_owned()
    } else {
        format!(
            "These are the rows {} to {last} of {count}. For the next ones ask the same with `from_row` {}. For how many \
             there are, use the count above.",
            question.skip + 1,
            last + 1
        )
    })
}
