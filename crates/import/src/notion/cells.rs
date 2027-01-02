//! What the cells of a database say, and of which kind its columns are.
//!
//! HTML says the kind of each column. A CSV has nothing but text, so there the cells decide, and **only if all of them agree**: one
//! that does not fit makes a text of the column, in which nothing is lost. What no cell can be told from becomes text in both, and
//! is reported: a formula, a rollup, and who somebody is.

use std::collections::{HashMap, HashSet};

use zettel_api::{CellText, LinkHref, OptionName, SaidValue};

use super::days::days;
use super::names::in_address;
use crate::vault::folded;

/// A cell as it was written. HTML has more to say than a text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Raw {
    pub(crate) text: String,
    /// The options in it, each with the name of its colour.
    pub(crate) options: Vec<(String, String)>,
    /// Where its links lead.
    pub(crate) links: Vec<String>,
    /// There are words beside its links.
    pub(crate) has_more: bool,
}

impl Raw {
    pub(super) fn of(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }

    /// How much memory it takes, about.
    pub(crate) fn bytes(&self) -> usize {
        let options = self
            .options
            .iter()
            .map(|(name, color)| name.len() + color.len() + 64);
        let links = self.links.iter().map(|link| link.len() + 32);
        size_of::<Self>() + 16 + self.text.len() + options.sum::<usize>() + links.sum::<usize>()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.options.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnKind {
    Text,
    Number,
    Checkbox,
    Date,
    Select,
    MultiSelect,
    Url,
    Relation,
}

/// What a file says of the kind of a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Hint {
    /// The name of the row.
    Title,
    Is(ColumnKind),
    /// A number with letters before it, or without.
    Numbered,
    /// A kind that there is none of here.
    Other,
    /// Nothing.
    Unknown,
}

impl Hint {
    /// By the class that an export in HTML gives its column: `typesMultipleSelect` in a table, and `property-row-multi_select` on a
    /// page.
    pub(super) fn of(class: &str) -> Self {
        let mut name = String::new();
        for word in class.split_ascii_whitespace() {
            let known = word.strip_prefix("types");
            let known = known.or_else(|| word.strip_prefix("property-row-"));
            if let Some(known) = known {
                name = known.to_ascii_lowercase().replace('_', "");
            }
        }
        match &*name {
            "" => Self::Unknown,
            "title" => Self::Title,
            "text" | "email" | "phonenumber" => Self::Is(ColumnKind::Text),
            "number" => Self::Is(ColumnKind::Number),
            "checkbox" => Self::Is(ColumnKind::Checkbox),
            "date" | "createdtime" | "createdat" | "lasteditedtime" | "updatedat" => {
                Self::Is(ColumnKind::Date)
            }
            "select" | "status" => Self::Is(ColumnKind::Select),
            "multiselect" | "multipleselect" => Self::Is(ColumnKind::MultiSelect),
            "url" => Self::Is(ColumnKind::Url),
            "relation" => Self::Is(ColumnKind::Relation),
            "autoincrementid" | "uniqueid" => Self::Numbered,
            _ => Self::Other,
        }
    }
}

/// What a row has in a column.
#[derive(Debug, Clone, PartialEq)]
pub enum CellValue {
    Text(CellText),
    Url(LinkHref),
    Number(f64),
    Ticked,
    /// A day, or the first and the last of some.
    Days(time::Date, Option<time::Date>),
    Select(OptionName),
    MultiSelect(Vec<OptionName>),
    /// The pages that a relation leads to, by their places.
    Pages(Vec<usize>),
}

/// Finds a page by its id.
pub(super) type Find<'a> = &'a dyn Fn(&str) -> Option<usize>;

/// The most digits before the point. More are a number of a telephone or of an account rather than one to count with, and behind
/// 15 in all a number is not exact any more.
const MOST_WHOLE: usize = 12;
const MOST_DIGITS: usize = 15;

/// A number that is written in the one way that means nothing else, and that is written the same way from what is stored. `007`,
/// `1,5`, `+49` and `1.10` are text.
fn number(text: &str) -> Option<f64> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let (whole, part) = digits.split_once('.').unwrap_or((digits, ""));
    let is_long = whole.len() > MOST_WHOLE || whole.len() + part.len() > MOST_DIGITS;
    let is_number = digits
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'.');
    if is_long || !is_number {
        return None;
    }
    let number: f64 = text.parse().ok()?;
    // Below zero there is no nothing.
    (number.to_string() == text && text != "-0").then_some(number)
}

/// A number in a column of numbers, where Notion can write a comma for each thousand, and as many digits behind the point as somebody
/// has asked for.
fn grouped(text: &str) -> Option<f64> {
    let (whole, part) = match text.split_once('.') {
        Some((_, "")) => return None,
        Some((whole, part)) => (whole, part.trim_end_matches('0')),
        None => (text, ""),
    };
    let mut groups = whole.strip_prefix('-').unwrap_or(whole).split(',');
    let first = groups.next()?;
    let has_groups = whole.contains(',');
    let are_groups =
        !has_groups || (1..=3).contains(&first.len()) && groups.all(|group| group.len() == 3);
    // A comma behind the point is that of another way to write numbers.
    let plain = match part {
        "" => whole.replace(',', ""),
        part => format!("{}.{part}", whole.replace(',', "")),
    };
    are_groups.then(|| number(&plain)).flatten()
}

/// The ids of the pages in the cell of a CSV that is a relation: `Hotel (Places/Hotel%200123….md), Museum (…)`.
fn related(text: &str) -> Option<Vec<String>> {
    related_in(text, &mut 0)
}

/// The same, which counts the brackets that it looks at: a cell can be as long as a file, so each is looked at once.
fn related_in(text: &str, looked_at: &mut usize) -> Option<Vec<String>> {
    let mut ids = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let mut ends = rest.match_indices(')').map(|(at, _)| at);
        let end = ends.find(|at| {
            *looked_at += 1;
            let before = rest.get(..*at).unwrap_or_default();
            let endings = [".md", ".html", ".csv"];
            endings.iter().any(|ending| before.ends_with(ending))
        })?;
        let (one, after) = rest.split_at(end + 1);
        let (_title, address) = one.strip_suffix(')')?.rsplit_once(" (")?;
        ids.push(in_address(&address.replace("%20", " "))?);
        rest = match after.trim_start() {
            "" => "",
            after => after.strip_prefix(',')?.trim_start(),
        };
    }
    (!ids.is_empty()).then_some(ids)
}

fn option(name: &str) -> Option<OptionName> {
    OptionName::try_from(name.trim().to_owned()).ok()
}

/// The options in a text, if it is what stands there when they are written one after the other: each once.
fn listed(text: &str) -> Option<Vec<OptionName>> {
    let names: Vec<&str> = text.split(", ").collect();
    let is_once = names.iter().collect::<HashSet<_>>().len() == names.len();
    let is_one = |name: &&str| !name.contains(',') && name.trim() == *name;
    let are_names = is_once && names.iter().all(is_one);
    are_names.then(|| names.into_iter().map(option).collect())?
}

/// Whether no two options of these cells differ in case only. They would be one here, and a row would say something else.
fn are_apart(cells: &[&Raw], kind: ColumnKind) -> bool {
    if !matches!(kind, ColumnKind::Select | ColumnKind::MultiSelect) {
        return true;
    }
    let mut known: HashMap<String, OptionName> = HashMap::new();
    let mut names = cells
        .iter()
        .flat_map(|cell| match read(kind, cell, &|_| None) {
            Some(CellValue::Select(name)) => vec![name],
            Some(CellValue::MultiSelect(names)) => names,
            _ => Vec::new(),
        });
    names.all(|name| {
        let first = known.entry(folded(name.as_str()));
        *first.or_insert_with(|| name.clone()) == name
    })
}

/// Whether each of these cells is read as what stands in it.
fn fit(kind: ColumnKind, cells: &[&Raw], find: Find<'_>) -> bool {
    let mut each = cells.iter();
    each.all(|cell| is_unticked(kind, cell) || read(kind, cell, find).is_some())
        && are_apart(cells, kind)
}

/// What a cell says in a column of this kind. `None` if it says something else. Nobody asks about an empty one.
pub(super) fn read(kind: ColumnKind, raw: &Raw, find: Find<'_>) -> Option<CellValue> {
    let text = raw.text.trim();
    Some(match kind {
        ColumnKind::Text => CellValue::Text(CellText::try_from(text.to_owned()).ok()?),
        ColumnKind::Number => CellValue::Number(number(text).or_else(|| grouped(text))?),
        // One that is not ticked has no value: see `is_unticked`.
        ColumnKind::Checkbox => match text {
            "Yes" => CellValue::Ticked,
            _ => return None,
        },
        ColumnKind::Date => match days(text)? {
            (first, last)
                if first.time.is_none() && last.is_none_or(|last| last.time.is_none()) =>
            {
                let last = last.map(|last| last.day).filter(|last| *last > first.day);
                CellValue::Days(first.day, last)
            }
            _ => return None,
        },
        ColumnKind::Url => {
            let is_web = ["http://", "https://"]
                .iter()
                .any(|web| text.starts_with(web));
            let is_one = is_web && !text.contains(char::is_whitespace);
            CellValue::Url(LinkHref::parse(text).ok().filter(|_| is_one)?)
        }
        ColumnKind::Select => CellValue::Select(match raw.options.as_slice() {
            [] => option(text)?,
            [(name, _)] => option(name)?,
            _ => return None,
        }),
        ColumnKind::MultiSelect => {
            let options: Option<Vec<_>> = match raw.options.as_slice() {
                [] => listed(text),
                options => options.iter().map(|(name, _)| option(name)).collect(),
            };
            CellValue::MultiSelect(options.filter(|all| all.len() <= SaidValue::MAX_IN_A_CELL)?)
        }
        ColumnKind::Relation => {
            let ids = match raw.links.as_slice() {
                [] => related(text)?,
                _ if raw.has_more => return None,
                links => {
                    let ids = links
                        .iter()
                        .map(|link| in_address(&link.replace("%20", " ")));
                    ids.collect::<Option<Vec<_>>>()?
                }
            };
            let pages: Option<Vec<_>> = ids.iter().map(|id| find(id)).collect();
            CellValue::Pages(pages.filter(|all| all.len() <= SaidValue::MAX_IN_A_CELL)?)
        }
    })
}

/// Whether it is a checkbox that is not ticked, which is as good as none.
pub(super) fn is_unticked(kind: ColumnKind, raw: &Raw) -> bool {
    kind == ColumnKind::Checkbox && raw.text.trim() == "No"
}

/// The kind of a column that says nothing of it, by its cells. `of_rows` is how many rows there are.
fn guessed(cells: &[&Raw], of_rows: usize, find: Find<'_>) -> ColumnKind {
    let all = |kind| fit(kind, cells, find);
    // Notion writes `No` for every one that is not ticked, so an empty cell says that it is something else.
    if cells.len() == of_rows && all(ColumnKind::Checkbox) {
        return ColumnKind::Checkbox;
    }
    if cells.iter().all(|cell| number(cell.text.trim()).is_some()) {
        return ColumnKind::Number;
    }
    for kind in [ColumnKind::Date, ColumnKind::Url, ColumnKind::Relation] {
        if all(kind) {
            return kind;
        }
    }
    if let Some(kind) = choices(cells).filter(|kind| all(*kind)) {
        return kind;
    }
    ColumnKind::Text
}

/// How many options a column has at most that looks like a select, and how long their names are, in characters.
const MOST_CHOICES: usize = 30;
const LONGEST_CHOICE: usize = 40;

/// Whether the cells are names that come again and again: each at least twice, on average.
fn choices(cells: &[&Raw]) -> Option<ColumnKind> {
    let (mut names, mut count, mut is_list) = (HashSet::new(), 0, false);
    for cell in cells {
        let text = cell.text.trim();
        is_list |= text.contains(',');
        for name in text.split(',') {
            let name = name.trim();
            let is_sentence = name.contains('\n') || name.ends_with(['.', '!', '?', ':', ';']);
            if is_sentence || name.chars().count() > LONGEST_CHOICE || option(name).is_none() {
                return None;
            }
            names.insert(name);
            count += 1;
            if names.len() > MOST_CHOICES {
                return None;
            }
        }
    }
    let repeats = count >= 2 * names.len() && count >= 4;
    repeats.then_some(match is_list {
        true => ColumnKind::MultiSelect,
        false => ColumnKind::Select,
    })
}

/// The kind that a column gets, and whether it was another one that is only text here.
pub(super) fn kind_of(
    hint: Hint,
    cells: &[&Raw],
    (of_rows, find): (usize, Find<'_>),
) -> (ColumnKind, bool) {
    let fits = |kind| fit(kind, cells, find);
    match hint {
        // A long text is on the page instead: see `super::tables`.
        Hint::Title | Hint::Is(ColumnKind::Text) => (ColumnKind::Text, false),
        Hint::Is(kind) if fits(kind) => (kind, false),
        Hint::Numbered if !cells.is_empty() && fits(ColumnKind::Number) => {
            (ColumnKind::Number, false)
        }
        Hint::Numbered => (ColumnKind::Text, false),
        Hint::Is(_) | Hint::Other => (ColumnKind::Text, !cells.is_empty()),
        Hint::Unknown if cells.is_empty() => (ColumnKind::Text, false),
        Hint::Unknown => {
            let kind = guessed(cells, of_rows, find);
            // It was a relation, and leads to something that the export does not have.
            let is_lost = || cells.iter().all(|cell| related(&cell.text).is_some());
            (kind, kind == ColumnKind::Text && is_lost())
        }
    }
}

#[cfg(test)]
mod tests;
