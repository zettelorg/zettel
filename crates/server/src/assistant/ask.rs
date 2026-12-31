//! What a model says when it asks a database, and the search for rows that is meant by it.
//!
//! A model says few words for how a value is compared, the same for every kind of column, and names columns and options. The
//! route has more words, each for some kinds alone. So a model has to know nothing that it was not shown, and whatever it says
//! wrong is answered with what would be right.

use serde::Deserialize;
use serde_json::{Value, json};
use zettel_ai::chat::Tool;
use zettel_api::{
    CellNumber, Comparison, Day, Direction, FilterGroup, Fits, PageId, Property, PropertyKind,
    PropertyRef, RowField, RowSort, RowTest, SaidValue,
};

use super::values::{can_have, columns, yes_or_no};

pub(super) const ASK: &str = "ask_database";

/// How many rows are shown if the model does not say it, and the most.
const ROWS: u32 = 10;
pub(super) const MOST_ROWS: u32 = 25;
/// How many filters one question has at most. Each can be several tests.
const MOST_FILTERS: usize = 10;

/// What the refusal of a wrong call says of the columns, in bytes.
const COLUMNS: usize = 4_000;

pub(super) fn tool() -> Tool {
    Tool {
        name: ASK,
        about: "Finds the rows of a database by what is in their columns, such as the invoices that are not paid, and \
                counts them. A database is a page: search for it and read it first, which shows its columns. For the unpaid \
                invoices, the next one due first: {\"database\": 3, \"filters\": [{\"column\": \"Status\", \"is\": \"is_not\", \
                \"values\": [\"Paid\"]}], \"sort_by\": \"Due\"}. The answer says how many rows fit in all, and shows the first.",
        input: json!({
            "type": "object",
            "properties": {
                "database": { "type": "integer", "description": "The number in the mark of the database: 3 for [[s3]]." },
                "filters": {
                    "type": "array",
                    "description": "What a row has to fit. Without any it is about all rows.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "column": {
                                "type": "string",
                                "description": "The name of a column. Every row also has Title, Created, Edited and Created by.",
                            },
                            "is": {
                                "type": "string",
                                "enum": Compares::WORDS.map(|(word, _)| word),
                                "description": "`is` one of the values, or `is_not` any of them: for every column. `contains`, \
                                                `contains_not`: a part of a text. `less`, `at_most`, `more`, `at_least`: \
                                                numbers. `before`, `after`, `between`: days. `empty`, `filled`: without values.",
                            },
                            "values": {
                                "type": "array",
                                "items": { "type": "string" },
                                "description": "Names of options or tags; a text; a number such as 99.5; days such as \
                                                2026-12-31, today, today+7 or today-30, and two of them for `between`; yes \
                                                or no; `you` for the person who asks; the number of a page.",
                            },
                        },
                        "required": ["column", "is"],
                        "additionalProperties": false,
                    },
                },
                "match": {
                    "type": "string",
                    "enum": ["all", "any"],
                    "description": "Whether a row has to fit all filters, which is usual, or any one of them.",
                },
                "sort_by": { "type": "string", "description": "The column to sort by. The smallest or oldest comes first." },
                "descending": { "type": "boolean", "description": "The largest or newest first." },
                "count_by": {
                    "type": "string",
                    "description": "Also count the rows for each option of this column, or for yes and no.",
                },
                "sum_of": { "type": "string", "description": "Also add up this column of numbers over all rows that fit." },
                "rows": {
                    "type": "integer",
                    "description": "How many rows to show: 10 if left out, 25 at most, 0 to count alone.",
                },
                "from_row": { "type": "integer", "description": "Where to go on: 11 after the first 10 rows." },
            },
            "required": ["database"],
            "additionalProperties": false,
        }),
    }
}

/// How a model compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Compares {
    Is,
    IsNot,
    Contains,
    ContainsNot,
    Less,
    AtMost,
    More,
    AtLeast,
    Before,
    After,
    Between,
    Empty,
    Filled,
}

impl Compares {
    const WORDS: [(&'static str, Self); 13] = [
        ("is", Self::Is),
        ("is_not", Self::IsNot),
        ("contains", Self::Contains),
        ("contains_not", Self::ContainsNot),
        ("less", Self::Less),
        ("at_most", Self::AtMost),
        ("more", Self::More),
        ("at_least", Self::AtLeast),
        ("before", Self::Before),
        ("after", Self::After),
        ("between", Self::Between),
        ("empty", Self::Empty),
        ("filled", Self::Filled),
    ];

    /// The word of the tool, or one that says the same: not every model keeps to the list.
    fn read(word: &str) -> Option<Self> {
        let word = word.trim().to_lowercase().replace([' ', '-'], "_");
        let mut known = Self::WORDS.iter();
        if let Some((_, is)) = known.find(|(known, _)| *known == word) {
            return Some(*is);
        }
        Some(match word.as_str() {
            "equals" | "exactly" | "any_of" | "=" | "==" => Self::Is,
            "not" | "none_of" | "not_equals" | "!=" => Self::IsNot,
            "lacks" | "not_contains" => Self::ContainsNot,
            "less_than" | "below" | "<" => Self::Less,
            "<=" => Self::AtMost,
            "more_than" | "greater_than" | "above" | ">" => Self::More,
            ">=" => Self::AtLeast,
            "within" => Self::Between,
            "is_empty" => Self::Empty,
            "is_not_empty" | "not_empty" => Self::Filled,
            _ => return None,
        })
    }

    /// Whether a row has to fit it for each of several values, and not for one of them.
    fn denies(self) -> bool {
        matches!(self, Self::IsNot | Self::ContainsNot)
    }

    /// Whether it asks for a value at all, and not for one.
    fn presence(self) -> Option<Comparison> {
        if self == Self::Empty {
            return Some(Comparison::Empty);
        }
        (self == Self::Filled).then_some(Comparison::Filled)
    }

    /// The word of the route for it, for a kind of column. `None` if the two do not go together.
    fn on(self, kind: PropertyKind) -> Option<Comparison> {
        use Comparison as C;
        match (kind, self) {
            (_, Self::Empty) => Some(C::Empty),
            (_, Self::Filled) => Some(C::Filled),
            (PropertyKind::Text | PropertyKind::Url, Self::Contains) => Some(C::Contains),
            (PropertyKind::Text | PropertyKind::Url, Self::ContainsNot) => Some(C::Lacks),
            (PropertyKind::Number, Self::Less) => Some(C::Below),
            (PropertyKind::Number, Self::AtMost) => Some(C::AtMost),
            (PropertyKind::Number, Self::More) => Some(C::Above),
            (PropertyKind::Number, Self::AtLeast) => Some(C::AtLeast),
            (PropertyKind::Date, Self::Before | Self::Less) => Some(C::Before),
            (PropertyKind::Date, Self::After | Self::More) => Some(C::After),
            (PropertyKind::Date, Self::Between) => Some(C::Within),
            (
                PropertyKind::Text
                | PropertyKind::Url
                | PropertyKind::Number
                | PropertyKind::Checkbox
                | PropertyKind::Date,
                Self::Is,
            ) => Some(C::Exactly),
            (
                PropertyKind::Text
                | PropertyKind::Url
                | PropertyKind::Number
                | PropertyKind::Checkbox
                | PropertyKind::Date,
                Self::IsNot,
            ) => Some(C::Not),
            (kind, Self::Is | Self::Contains) if names_things(kind) => Some(C::AnyOf),
            (kind, Self::IsNot | Self::ContainsNot) if names_things(kind) => Some(C::NoneOf),
            _ => None,
        }
    }
}

fn names_things(kind: PropertyKind) -> bool {
    match kind {
        PropertyKind::Select
        | PropertyKind::MultiSelect
        | PropertyKind::Tags
        | PropertyKind::Person
        | PropertyKind::Relation => true,
        PropertyKind::Text
        | PropertyKind::Number
        | PropertyKind::Checkbox
        | PropertyKind::Date
        | PropertyKind::Url => false,
    }
}

/// How a column of this kind is filtered.
fn goes_with(kind: PropertyKind) -> &'static str {
    match kind {
        PropertyKind::Text | PropertyKind::Url => {
            "`is`, `is_not`, `contains` or `contains_not` and a text, or `empty` or `filled`"
        }
        PropertyKind::Number => {
            "`is`, `is_not`, `less`, `at_most`, `more` or `at_least` and a number such as 99.5, `between` and two of them, or \
             `empty` or `filled`"
        }
        PropertyKind::Checkbox => "`is` and yes or no",
        PropertyKind::Date => {
            "`is`, `is_not`, `before` or `after` and a day such as 2026-12-31, today or today+7, `between` and two of them, or \
             `empty` or `filled`"
        }
        PropertyKind::Select | PropertyKind::MultiSelect => {
            "`is` or `is_not` and names of its options, or `empty` or `filled`"
        }
        PropertyKind::Tags => "`is` or `is_not` and names of tags, or `empty` or `filled`",
        PropertyKind::Person => "`is` or `is_not` and `you`, or `empty` or `filled`",
        PropertyKind::Relation => {
            "`is` or `is_not` and numbers of pages that you were shown, or `empty` or `filled`"
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
struct SaidFilter {
    column: String,
    is: String,
    #[serde(default, alias = "value")]
    values: Value,
}

/// What a model has said, as it came. A name too many does no harm.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
struct Said {
    filters: Option<Vec<SaidFilter>>,
    r#match: Option<String>,
    sort_by: Option<String>,
    descending: Option<bool>,
    count_by: Option<String>,
    sum_of: Option<String>,
    rows: Option<u32>,
    from_row: Option<u32>,
}

/// What a question is about: a column, or something that every row has.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Subject<'a> {
    Column(&'a Property),
    Field(RowField),
}

impl Subject<'_> {
    fn kind(self) -> PropertyKind {
        match self {
            Self::Column(column) => column.kind,
            Self::Field(RowField::Title) => PropertyKind::Text,
            Self::Field(RowField::CreatedAt | RowField::UpdatedAt) => PropertyKind::Date,
            Self::Field(RowField::CreatedBy) => PropertyKind::Person,
        }
    }

    /// The two fields of a request that say it.
    fn said(self) -> (Option<PropertyRef>, Option<RowField>) {
        match self {
            Self::Column(column) => (Some(column.id.into()), None),
            Self::Field(field) => (None, Some(field)),
        }
    }
}

/// A question for rows, with everything in it found.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Question<'a> {
    pub(super) fits: Fits,
    /// One for each filter.
    pub(super) filters: Vec<FilterGroup>,
    pub(super) sort: Option<RowSort>,
    pub(super) count_by: Option<&'a Property>,
    pub(super) sum_of: Option<&'a Property>,
    /// How many rows to show.
    pub(super) rows: u32,
    /// How many of them come before the first that is shown.
    pub(super) skip: u32,
}

/// The columns of a database, and the pages that the model was shown.
pub(super) struct Asked<'a, 'p> {
    pub(super) columns: &'a [Property],
    pub(super) page: &'p (dyn Fn(&Value) -> Option<PageId> + Sync),
}

impl<'a> Asked<'a, '_> {
    /// What a model means.
    ///
    /// # Errors
    ///
    /// What it has said wrong, and what would be right, in words for it.
    pub(super) fn read(&self, input: &Value) -> Result<Question<'a>, String> {
        let said: Said = serde_json::from_value(input.clone())
            .map_err(|error| self.wrong(&format!("This is not what the tool takes: {error}.")))?;
        let filters = said.filters.unwrap_or_default();
        if filters.len() > MOST_FILTERS {
            return Err(self.wrong(&format!("Use {MOST_FILTERS} filters at most.")));
        }
        let filters = filters.iter().map(|filter| self.filter(filter));
        let fits = match said.r#match.as_deref().map(str::trim) {
            None | Some("" | "all") => Fits::All,
            Some("any") => Fits::Any,
            Some(_) => return Err(self.wrong("`match` is `all` or `any`.")),
        };
        let sort_by = named(said.sort_by.as_deref());
        let sort = sort_by.map(|name| self.sort(name, said.descending.unwrap_or_default()));
        let count_by = named(said.count_by.as_deref()).map(|name| {
            let is_counted = |kind| matches!(kind, PropertyKind::Select | PropertyKind::Checkbox);
            let how = "Rows are counted for each option of a column that has one of them, or for yes and no. For any other \
                       column ask with a filter for one value after the other";
            self.own(name, is_counted, how)
        });
        let sum_of = named(said.sum_of.as_deref()).map(|name| {
            let is_number = |kind| kind == PropertyKind::Number;
            self.own(name, is_number, "Only a column of numbers is added up")
        });
        Ok(Question {
            fits,
            filters: filters.collect::<Result<_, _>>()?,
            sort: sort.transpose()?,
            count_by: count_by.transpose()?,
            sum_of: sum_of.transpose()?,
            rows: said.rows.unwrap_or(ROWS).min(MOST_ROWS),
            skip: said.from_row.unwrap_or(1).saturating_sub(1),
        })
    }

    /// What is wrong, and all columns, so that the next call can be right.
    pub(super) fn wrong(&self, words: &str) -> String {
        let columns = columns(self.columns, COLUMNS);
        format!("{words}\nThe columns are Title, Created, Edited, Created by, and:\n{columns}")
    }

    fn subject(&self, name: &str) -> Result<Subject<'a>, String> {
        let is_called = |known: &str| known.trim().to_lowercase() == name.trim().to_lowercase();
        let mut columns = self.columns.iter();
        if let Some(column) = columns.find(|column| is_called(column.name.as_str())) {
            return Ok(Subject::Column(column));
        }
        let fields = [
            ("title", RowField::Title),
            ("created", RowField::CreatedAt),
            ("edited", RowField::UpdatedAt),
            ("created by", RowField::CreatedBy),
        ];
        let field = fields.into_iter().find(|(known, _)| is_called(known));
        let field = field.map(|(_, field)| Subject::Field(field));
        field.ok_or_else(|| self.wrong(&format!("There is no column \"{name}\".")))
    }

    /// A column of its own kind.
    fn own(
        &self,
        name: &str,
        goes: impl Fn(PropertyKind) -> bool,
        how: &str,
    ) -> Result<&'a Property, String> {
        match self.subject(name)? {
            Subject::Column(column) if goes(column.kind) => Ok(column),
            Subject::Column(_) | Subject::Field(_) => {
                Err(self.wrong(&format!("{how}, and \"{name}\" is another kind.")))
            }
        }
    }

    fn sort(&self, name: &str, is_descending: bool) -> Result<RowSort, String> {
        let subject = self.subject(name)?;
        let has_no_order = names_things(subject.kind()) && subject.kind() != PropertyKind::Select;
        if has_no_order {
            return Err(self.wrong(&format!(
                "Rows cannot be sorted by \"{name}\". Sort by a text, a number, a day, yes or no, or a column with one option."
            )));
        }
        let (property, field) = subject.said();
        Ok(RowSort {
            property,
            field,
            direction: if is_descending {
                Direction::Descending
            } else {
                Direction::Ascending
            },
        })
    }

    fn filter(&self, said: &SaidFilter) -> Result<FilterGroup, String> {
        let subject = self.subject(&said.column)?;
        let kind = subject.kind();
        let refused = |what: &str| {
            let column = &said.column;
            self.wrong(&format!(
                "{what} The column \"{column}\" goes with {}.",
                goes_with(kind)
            ))
        };
        let is = Compares::read(&said.is);
        let is = is.ok_or_else(|| refused(&format!("There is no \"{}\".", said.is)))?;
        let (property, field) = subject.said();
        let test = |is: Comparison, value: Option<SaidValue>| RowTest {
            property: property.clone(),
            field,
            is,
            value,
        };
        if let Some(presence) = is.presence() {
            // One that is not ticked has no value.
            let only = if kind == PropertyKind::Checkbox {
                let is_ticked = SaidValue::Ticked(presence == Comparison::Filled);
                test(Comparison::Exactly, Some(is_ticked))
            } else {
                test(presence, None)
            };
            return Ok(all_of(vec![only]));
        }
        let words = texts(&said.values);
        if words.is_empty() {
            return Err(refused("There are no `values`."));
        }
        let read = words.iter().map(|word| self.value(subject, word));
        let values = read.collect::<Result<Vec<_>, _>>();
        let values = values.map_err(|what| refused(&what))?;
        if kind == PropertyKind::Number && is == Compares::Between {
            let [from, to] = <[SaidValue; 2]>::try_from(values)
                .map_err(|values| refused(&needs_two(values.len())))?;
            return Ok(all_of(vec![
                test(Comparison::AtLeast, Some(from)),
                test(Comparison::AtMost, Some(to)),
            ]));
        }
        let how = is.on(kind);
        let how = how.ok_or_else(|| refused(&format!("`{}` does not go with it.", said.is)))?;
        if how == Comparison::Within {
            let [from, to] =
                <[String; 2]>::try_from(words).map_err(|words| refused(&needs_two(words.len())))?;
            return Ok(all_of(vec![test(
                how,
                Some(SaidValue::Text(format!("{from}/{to}"))),
            )]));
        }
        if names_things(kind) {
            let all = values.iter().filter_map(SaidValue::listed).flatten();
            let all = SaidValue::List(all.cloned().collect());
            return Ok(all_of(vec![test(how, Some(all))]));
        }
        Ok(FilterGroup {
            fits: if is.denies() { Fits::All } else { Fits::Any },
            filters: values
                .into_iter()
                .map(|value| test(how, Some(value)))
                .collect(),
        })
    }

    /// One value as the route takes it. What is wrong about it is said without how it would be right.
    fn value(&self, subject: Subject<'_>, word: &str) -> Result<SaidValue, String> {
        let text = |text: &str| SaidValue::Text(text.to_owned());
        match subject.kind() {
            PropertyKind::Text | PropertyKind::Url | PropertyKind::Tags => Ok(text(word)),
            PropertyKind::Number => {
                let number = word.parse().ok();
                let number = number.and_then(|number: f64| CellNumber::try_from(number).ok());
                let number = number.map(SaidValue::Number);
                number.ok_or_else(|| format!("\"{word}\" is no number."))
            }
            PropertyKind::Checkbox => {
                let is_said = |ticked: &bool| {
                    let word = word.to_lowercase();
                    word == yes_or_no(*ticked) || word == ticked.to_string()
                };
                let ticked = [true, false].into_iter().find(is_said);
                let ticked = ticked.map(SaidValue::Ticked);
                ticked.ok_or_else(|| format!("\"{word}\" is neither yes nor no."))
            }
            PropertyKind::Date if is_day(word) => Ok(text(word)),
            PropertyKind::Date => Err(format!("\"{word}\" is no day.")),
            PropertyKind::Select | PropertyKind::MultiSelect => {
                let Subject::Column(column) = subject else {
                    return Err(format!("\"{word}\" is no option."));
                };
                let mut options = column.options.iter().flatten();
                let wanted = word.to_lowercase();
                let option = options.find(|it| it.name.as_str().to_lowercase() == wanted);
                let option = option.map(|option| text(&option.id.0.to_string()));
                option
                    .ok_or_else(|| format!("\"{word}\" is no option. It has {}.", can_have(column)))
            }
            PropertyKind::Person => {
                let is_asking =
                    ["you", "me", "@you", "@me"].contains(&word.to_lowercase().as_str());
                is_asking.then(|| text("me")).ok_or_else(|| {
                    format!("You are not told who \"{word}\" is. Say so if the question is about somebody else.")
                })
            }
            PropertyKind::Relation => {
                let page = (self.page)(&Value::from(word));
                let page = page.map(SaidValue::from);
                page.ok_or_else(|| {
                    format!("\"{word}\" is no number of a page that you were shown.")
                })
            }
        }
    }
}

fn all_of(filters: Vec<RowTest>) -> FilterGroup {
    FilterGroup {
        fits: Fits::All,
        filters,
    }
}

fn needs_two(there: usize) -> String {
    format!("`between` takes two values, the first and the last, and not {there}.")
}

fn named(name: Option<&str>) -> Option<&str> {
    name.map(str::trim).filter(|name| !name.is_empty())
}

/// The values as texts, however a model writes them: a list, or one alone, and a number as one.
fn texts(values: &Value) -> Vec<String> {
    let one = |value: &Value| match value {
        Value::String(text) => Some(text.trim().to_owned()).filter(|text| !text.is_empty()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(ticked) => Some(ticked.to_string()),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    };
    match values.as_array() {
        Some(all) => all.iter().filter_map(one).collect(),
        None => one(values).into_iter().collect(),
    }
}

/// `2026-12-31`, `today`, or so many days beside it.
fn is_day(word: &str) -> bool {
    let is_moving = word.strip_prefix("today").is_some_and(|days| {
        let is_signed = days.starts_with(['+', '-']);
        days.is_empty() || (is_signed && days[1..].parse::<u16>().is_ok())
    });
    is_moving || Day::read(word).is_some()
}

#[cfg(test)]
#[path = "ask_tests.rs"]
mod tests;
