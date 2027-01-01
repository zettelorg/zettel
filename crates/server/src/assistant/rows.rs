//! What a model is told of the properties of a page, and what a database answers it.
//!
//! Every row that is shown is given to the turn first, as every page that was read, and so is every page that a value
//! names. A count and a sum are of all rows that the person can open: their source is the database.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use serde_json::Value;
use zettel_api::{
    Database, MarkdownBody, PageId, PagePropertyList, PropertyKind, PropertyOrNone, RelatedPage,
    RowLimit, RowList, RowsGroup, SearchRows,
};
use zettel_db::assistant::Lookup;

use super::ask::{ASK, Asked, Question};
use super::inside::{Cell, NotRead, Read, ReadPage, ReadRow, ReadValue};
use super::look::{LEAST_TEXT, Looking, MARK, Nothing, Sheet, number, titled};
use super::totals::{self, Totals};
use super::values::{columns, in_words, on_one_line, yes_or_no};

/// The most of the values of one row, in bytes. Whoever wants all of them reads its page.
const ROW: usize = 2_000;
/// What stands for the values that have no room.
const MORE: &str = "There is more, and no room for it.\n";
/// How many parts of a thousand rows are added up.
const PARTS: usize = 5;
/// Of so many rows each is behind what they come to together: one that goes away takes the answer with it.
const FEW: u32 = 25;
/// The names of the columns without a value, in bytes.
const WITHOUT: usize = 200;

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
        let cells = self.properties.iter().flat_map(Read::cells);
        let values = cells.filter_map(|cell| cell.value);
        values.flat_map(ReadValue::pages).map(|(page, _)| page.id())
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
    totals: Totals,
    /// The rows behind all of it, if they are few enough for each to be a source.
    behind: Option<Read<RowList>>,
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
            self.say_cells(properties.cells(), (there, most), &mut lines);
        }
        if let Some((database, rows)) = &beside.database {
            let all = &database.answer().columns;
            let _always_fits = writeln!(
                lines,
                "This page is a database. Rows: {rows}. Ask {ASK} for them. The columns:\n{}",
                columns(all, most.saturating_sub(lines.len() + NOTE)).trim_end()
            );
        }
        if lines.len() + LEAST_TEXT <= sheet.left() {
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
        if let Some(number) = self.give_aside(above, Some(title.as_str())) {
            let title = titled(title.as_str());
            let _always_fits =
                writeln!(lines, "It is a row of the database {title} [[s{number}]].");
        }
    }

    /// Each value with the name of its column, as many as there is room for in `most` bytes, and which columns have none.
    fn say_cells<'v>(
        &mut self,
        cells: impl Iterator<Item = Cell<'v>>,
        (there, most): (&BTreeSet<PageId>, usize),
        lines: &mut String,
    ) {
        let most = most.saturating_sub(MORE.len());
        let mut without = Vec::new();
        for Cell { name, kind, value } in cells {
            let Some(value) = value else {
                if kind != PropertyKind::Checkbox {
                    without.push(name);
                } else if lines.len() + name.len() + MARK <= most {
                    // One that is not ticked has no value.
                    let _always_fits = writeln!(lines, "{name}: {}", yes_or_no(false));
                }
                continue;
            };
            // A page is given only once it is known that its line fits: nothing that was not said is a source.
            let longest = in_words(value, |(_, page)| {
                format!("{}{}", titled(page.title.as_str()), " ".repeat(MARK))
            });
            if lines.len() + name.len() + longest.len() + ": \n".len() > most {
                lines.push_str(MORE);
                return;
            }
            let words = in_words(value, |related| self.called(related, there));
            let _always_fits = writeln!(lines, "{name}: {words}");
        }
        if !without.is_empty() {
            let line = format!(
                "Without a value: {}",
                on_one_line(&without.join(", "), WITHOUT)
            );
            if lines.len() + line.len() < most {
                let _always_fits = writeln!(lines, "{line}");
            }
        }
    }

    /// A page that a value names, by its title and its mark. Nothing of one that is not there for the assistant.
    fn called(
        &mut self,
        (page, related): (ReadPage, &RelatedPage),
        there: &BTreeSet<PageId>,
    ) -> String {
        let given = there
            .contains(&page.id())
            .then(|| self.give_aside(page, Some(related.title.as_str())));
        match given.flatten() {
            Some(number) => format!("{} [[s{number}]]", titled(related.title.as_str())),
            None => "another page".to_owned(),
        }
    }

    /// A page that the model was shown, by its number or by its title.
    fn meant(&self, said: &Value) -> Option<PageId> {
        let by_number = number(said).and_then(|number| self.known(number));
        by_number.or_else(|| self.titles.called(said.as_str()?))
    }

    /// Asks a database.
    pub(super) async fn ask(&mut self, input: &Value) -> Result<String, Nothing> {
        let said = input.get("database").or_else(|| input.get("page"));
        let page = said.and_then(|said| self.meant(said));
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
        let shown = |value: &Value| self.meant(value);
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

    /// All rows that fit, in their order, and none of their values.
    fn all_rows(&self, question: &Question<'_>) -> SearchRows {
        SearchRows {
            fits: Some(question.fits),
            filter_groups: Some(question.filters.clone()),
            sorts: Some(question.sort.clone().into_iter().collect()),
            columns: Some(Vec::new()),
            today: Some(self.today),
            ..SearchRows::default()
        }
    }

    async fn answered(
        &self,
        database: PageId,
        question: &Question<'_>,
    ) -> Result<Answered, NotRead> {
        let (rows, groups, totals) = tokio::try_join!(
            self.shown_rows(database, question),
            self.groups(database, question),
            self.totals(database, question),
        )?;
        let behind = if rows.answer().count <= FEW {
            let few = SearchRows {
                limit: Some(limit(FEW)),
                ..self.all_rows(question)
            };
            Some(self.rows(database, &few).await?)
        } else {
            None
        };
        Ok(Answered {
            rows,
            groups,
            totals,
            behind,
        })
    }

    /// The rows to show, with all of their values.
    async fn shown_rows(
        &self,
        database: PageId,
        question: &Question<'_>,
    ) -> Result<Read<RowList>, NotRead> {
        let mut asked = self.all_rows(question);
        let mut skip = question.skip;
        while skip > 0 {
            let part = limit(skip);
            asked.limit = Some(part);
            let before = self.rows(database, &asked).await?;
            skip = skip.saturating_sub(u32::from(part.get()));
            asked.after.clone_from(&before.answer().next);
            if asked.after.is_none() {
                // Nothing comes after so many. What there is says how many there are.
                return Ok(before);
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
        let Some(by) = question.count_by.filter(|by| !totals::is_by_day(by)) else {
            return Ok(Vec::new());
        };
        let asked = SearchRows {
            group_by: PropertyOrNone::try_from(by.id.0.to_string()).ok(),
            limit: Some(RowLimit::MIN),
            ..self.all_rows(question)
        };
        Ok(self.rows(database, &asked).await?.answer().groups.clone())
    }

    async fn totals(&self, database: PageId, question: &Question<'_>) -> Result<Totals, NotRead> {
        let mut totals = Totals::default();
        if !totals::are_read_for(question) {
            return Ok(totals);
        }
        let columns = question.sum_of.into_iter().chain(question.count_by);
        let mut asked = SearchRows {
            columns: Some(columns.map(|column| column.id.into()).collect()),
            limit: Some(RowLimit::MAX),
            ..self.all_rows(question)
        };
        for _ in 0..PARTS {
            let part = self.rows(database, &asked).await?;
            part.rows().for_each(|row| totals.add(row, question));
            asked.after.clone_from(&part.answer().next);
            if asked.after.is_none() {
                break;
            }
        }
        Ok(totals)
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
        let number = self
            .give(database.page(), title)
            .ok_or_else(Nothing::enough)?;
        let count = answered.rows.answer().count;
        let of = if question.filters.is_empty() {
            "Rows"
        } else {
            "Rows that fit"
        };
        let _always_fits = writeln!(sheet.text, "[[s{number}]] {title}\n{of}: {count}");
        say_totals(question, answered, &mut sheet);
        // Whoever reads "1 row, sum 900" has read that row. So the answer rests on it, whether it is shown or not.
        for row in answered.behind.iter().flat_map(Read::rows) {
            if self.give_aside(row.page(), None).is_none() {
                return Err(Nothing::enough());
            }
        }
        let mut shown = 0_u32;
        for row in rows {
            let mut lines = format!("{}\n", titled(row.title()));
            let most = ROW.min(sheet.left().saturating_sub(MARK + NOTE));
            let cells = all.iter().map(|column| row.cell(column));
            if lines.len() > most {
                break;
            }
            let Some(number) = self.give(row.page(), row.title()) else {
                break;
            };
            self.say_cells(cells, (&there, most), &mut lines);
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

/// What a column of numbers comes to, and then the rows of each group, as far as there is room.
fn say_totals(question: &Question<'_>, answered: &Answered, sheet: &mut Sheet) {
    let Answered { totals, groups, .. } = answered;
    if let Some(of) = question.sum_of {
        sheet.text += &totals.sum_in_words(of);
    }
    let in_part = totals::are_read_for(question)
        .then(|| totals.in_part(answered.rows.answer().count))
        .flatten();
    if let Some(words) = in_part {
        sheet.text += &words;
    }
    match totals::groups_in_words(question, groups, totals) {
        Some(lines) if lines.len() > sheet.left() => sheet.note(
            "There is no room for the counts. Ask with a filter for one value after the other",
        ),
        Some(lines) => sheet.text += &lines,
        None => {}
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
