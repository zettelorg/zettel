//! What the cells of a database say, and of which kind its columns are.
//!
//! HTML says the kind of each column. A CSV has nothing but text, so there the cells decide, and **only if all of them agree**: one
//! that does not fit makes a text of the column, in which nothing is lost. What no cell can be told from becomes text in both, and
//! is reported: a formula, a rollup, and who somebody is.

use zettel_api::{CellText, LinkHref, OptionName, SaidValue};

use super::days::days;
use super::names::in_address;

/// A cell as it was written. HTML has more to say than a text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Raw {
    pub(crate) text: String,
    /// The options in it, each with the name of its colour.
    pub(crate) options: Vec<(String, String)>,
    /// Where its links lead.
    pub(crate) links: Vec<String>,
}

impl Raw {
    pub(super) fn of(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }

    /// How much memory it takes, about.
    pub(super) fn bytes(&self) -> usize {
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

/// A number that is written in the one way that means nothing else. `007`, `1,5` and `+49` are text.
fn number(text: &str) -> Option<f64> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let (whole, part) = digits.split_once('.').unwrap_or((digits, "0"));
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let is_odd = whole.len() > 1 && whole.starts_with('0');
    let is_long = whole.len() > MOST_WHOLE || whole.len() + part.len() > MOST_DIGITS + 1;
    if !is_number(whole) || !is_number(part) || is_odd || is_long {
        return None;
    }
    text.parse().ok()
}

/// The same with a comma for each thousand, as Notion writes a number if somebody has asked for that.
fn grouped(text: &str) -> Option<f64> {
    let (whole, _) = text.split_once('.').unwrap_or((text, ""));
    let mut groups = whole.strip_prefix('-').unwrap_or(whole).split(',');
    let first = groups.next()?;
    let are_groups = (1..=3).contains(&first.len()) && groups.all(|group| group.len() == 3);
    are_groups.then(|| number(&text.replace(',', ""))).flatten()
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
                [] => text.split(',').map(option).collect(),
                options => options.iter().map(|(name, _)| option(name)).collect(),
            };
            CellValue::MultiSelect(options.filter(|all| all.len() <= SaidValue::MAX_IN_A_CELL)?)
        }
        ColumnKind::Relation => {
            let ids = match raw.links.as_slice() {
                [] => related(text)?,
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
    let all = |kind| {
        let mut cells = cells.iter();
        cells.all(|cell| is_unticked(kind, cell) || read(kind, cell, find).is_some())
    };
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
    if let Some(kind) = choices(cells) {
        return kind;
    }
    ColumnKind::Text
}

/// How many options a column has at most that looks like a select, and how long their names are, in characters.
const MOST_CHOICES: usize = 30;
const LONGEST_CHOICE: usize = 40;

/// Whether the cells are names that come again and again: each at least twice, on average.
fn choices(cells: &[&Raw]) -> Option<ColumnKind> {
    let (mut names, mut count, mut is_list) = (std::collections::HashSet::new(), 0, false);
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
    let fits = |kind| {
        let mut cells = cells.iter();
        cells.all(|cell| is_unticked(kind, cell) || read(kind, cell, find).is_some())
    };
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
mod tests {
    use super::*;

    const A: &str = "0123456789abcdef0123456789abcdef";

    fn kind(cells: &[&str]) -> (ColumnKind, bool) {
        let raw: Vec<Raw> = cells
            .iter()
            .map(|cell| Raw::of((*cell).to_owned()))
            .collect();
        let told: Vec<&Raw> = raw.iter().filter(|cell| !cell.is_empty()).collect();
        let find = |id: &str| (id == A).then_some(3);
        kind_of(Hint::Unknown, &told, (cells.len(), &find))
    }

    #[test]
    fn a_column_is_what_all_of_its_cells_are() {
        use ColumnKind as K;
        let relation = format!("Hotel (Places/Hotel%20{A}.md), Inn (Places/Inn%20{A}.md)");
        let gone = "Hotel (Places/Hotel%20ffffffffffffffffffffffffffffffff.md)";
        for (cells, expected) in [
            (vec!["Yes", "No"], K::Checkbox),
            (vec!["Yes", "", "No"], K::Text),
            (vec!["1", "-2.5", "", "0.25", "1000000"], K::Number),
            (vec!["1", "007"], K::Text),
            (vec!["4915112345678"], K::Text),
            (vec!["1,5", "2"], K::Text),
            (vec!["$3"], K::Text),
            (
                vec!["May 4, 2026", "", "May 5, 2026 → May 6, 2026"],
                K::Date,
            ),
            (vec!["May 4, 2026", "May 4, 2026 9:30 AM"], K::Text),
            (vec!["https://example.org/a", "http://example.org"], K::Url),
            (vec!["https://example.org a"], K::Text),
            (vec![&*relation], K::Relation),
            (vec!["Done", "Doing", "Done", "Doing"], K::Select),
            (vec!["Done", "Doing", "To do"], K::Text),
            (vec!["a, b", "a", "b"], K::MultiSelect),
            (vec!["Well, no.", "Well, no.", "Well, no."], K::Text),
            (vec!["", ""], K::Text),
        ] {
            assert_eq!(kind(&cells), (expected, false), "{cells:?}");
        }
        assert_eq!(kind(&[gone, gone]), (K::Text, true));
    }

    #[test]
    fn a_long_relation_is_read_once() {
        let one = format!("Hotel (old) (Places/Hotel%20{A}.md)");
        let all = vec![one; 2_000].join(", ");
        let mut looked_at = 0;
        let ids = related_in(&all, &mut looked_at).unwrap();
        assert_eq!((ids.len(), looked_at), (2_000, 4_000));
        let (none, mut looked_at) = (")".repeat(10_000), 0);
        assert_eq!(related_in(&none, &mut looked_at), None);
        assert_eq!(looked_at, 10_000);
    }

    #[test]
    fn what_html_says_holds_if_the_cells_agree() {
        let cell = |text: &str| Raw::of(text.to_owned());
        let of = |class: &str, text: &str| kind_of(Hint::of(class), &[&cell(text)], (1, &|_| None));
        use ColumnKind as K;
        assert_eq!(
            of("property-row property-row-number", "1,234.5"),
            (K::Number, false)
        );
        assert_eq!(of("typesNumber", "R$67.3"), (K::Text, true));
        assert_eq!(of("typesStatus", "Done"), (K::Select, false));
        assert_eq!(of("typesMultipleSelect", "a, b"), (K::MultiSelect, false));
        assert_eq!(of("typesFormula", "1"), (K::Text, true));
        assert_eq!(of("typesPhoneNumber", "1"), (K::Text, false));
        assert_eq!(
            of("property-row-auto_increment_id", "TASK-1"),
            (K::Text, false)
        );
        assert_eq!(
            of("property-row-auto_increment_id", "1"),
            (K::Number, false)
        );
        assert_eq!(of("typesDate", "May 4, 2026 9:30 AM"), (K::Text, true));
        assert_eq!(of("", "x"), (K::Text, false));
    }
}
