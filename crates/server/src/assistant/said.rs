//! The arguments that a model sends to `ask_database`, by their names.

use serde::Deserialize;
use serde_json::{Map, Value};

/// The arguments of the tool, and other words for them that mean nothing else.
const ARGUMENTS: [&str; 9] = [
    "database",
    "filters",
    "match",
    "sort_by",
    "descending",
    "count_by",
    "sum_of",
    "rows",
    "from_row",
];
const ALSO_ARGUMENTS: [(&str, &str); 8] = [
    ("filter", "filters"),
    ("where", "filters"),
    ("sort", "sort_by"),
    ("order_by", "sort_by"),
    ("group_by", "count_by"),
    ("sum", "sum_of"),
    ("limit", "rows"),
    ("page", "database"),
];
const OF_A_FILTER: [&str; 3] = ["column", "is", "values"];
const ALSO_OF_A_FILTER: [(&str, &str); 5] = [
    ("property", "column"),
    ("field", "column"),
    ("operator", "is"),
    ("op", "is"),
    ("value", "values"),
];

/// `said` with its own names. One that is unknown would be left out without a word, and the answer would be about something
/// else than the question: it is refused.
fn named_right(
    said: &Value,
    names: &[&str],
    others: &[(&str, &str)],
) -> Result<Map<String, Value>, String> {
    let right = || {
        let names = names.iter().map(|name| format!("`{name}`"));
        names.collect::<Vec<_>>().join(", ")
    };
    let said = said.as_object();
    let said = said.ok_or_else(|| format!("Say it as an object with {}.", right()))?;
    let mut found = Map::new();
    for (name, value) in said {
        let other = others.iter().find(|(other, _)| other == name);
        let own = other.map_or(name.as_str(), |(_, own)| own);
        if !names.contains(&own) || found.contains_key(own) {
            return Err(format!(
                "There is no `{name}` here, or it is there twice. There are {}.",
                right()
            ));
        }
        found.insert(own.to_owned(), value.clone());
    }
    Ok(found)
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(super) struct SaidFilter {
    pub(super) column: String,
    pub(super) is: String,
    #[serde(default)]
    pub(super) values: Value,
}

impl SaidFilter {
    fn read(said: &Value) -> Result<Self, String> {
        let said = named_right(said, &OF_A_FILTER, &ALSO_OF_A_FILTER)?;
        serde_json::from_value(said.into()).map_err(|error| format!("This is no filter: {error}."))
    }
}

/// What a model has said, as it came.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
pub(super) struct Said {
    pub(super) filters: Value,
    pub(super) r#match: Option<String>,
    pub(super) sort_by: Option<String>,
    pub(super) descending: Option<bool>,
    pub(super) count_by: Option<String>,
    pub(super) sum_of: Option<String>,
    pub(super) rows: Option<u32>,
    pub(super) from_row: Option<u32>,
}

impl Said {
    pub(super) fn read(input: &Value) -> Result<Self, String> {
        let said = named_right(input, &ARGUMENTS, &ALSO_ARGUMENTS)?;
        let said = serde_json::from_value(said.into());
        said.map_err(|error| format!("This is not what the tool takes: {error}."))
    }

    /// One alone is not always in a list.
    pub(super) fn filters(&self) -> Result<Vec<SaidFilter>, String> {
        let filters = match &self.filters {
            Value::Null => &[][..],
            Value::Array(all) => all,
            one @ (Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_)) => {
                std::slice::from_ref(one)
            }
        };
        filters.iter().map(SaidFilter::read).collect()
    }
}
