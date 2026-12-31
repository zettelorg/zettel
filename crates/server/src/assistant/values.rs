//! Properties and what pages have of them, in words for a model.

use std::fmt::Write as _;

use zettel_api::{Property, PropertyKind, PropertyValue, RelatedPage};

use super::inside::{ReadPage, ReadValue};

/// How many options of one column are named.
const MOST_OPTIONS: usize = 40;
/// The most of one value, in bytes.
const MOST_OF_ONE: usize = 300;

/// `text` on one line, and no more of it than so many bytes.
fn on_one_line(text: &str, most: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.len() <= most {
        return line;
    }
    format!("{}…", &line[..line.floor_char_boundary(most)])
}

/// A number as a person writes it. What adding up parts of a cent leaves behind is no part of it.
pub(super) fn number(number: f64) -> String {
    let rounded = (number * 1e6).round() / 1e6;
    if rounded.is_finite() {
        rounded.to_string()
    } else {
        number.to_string()
    }
}

pub(super) fn yes_or_no(ticked: bool) -> &'static str {
    if ticked { "yes" } else { "no" }
}

/// What a value is, on one line. `about` says what a page is called that it names.
pub(super) fn in_words(
    read: ReadValue<'_>,
    about: impl FnMut((ReadPage, &RelatedPage)) -> String,
) -> String {
    let listed = |names: Vec<&str>| on_one_line(&names.join(", "), MOST_OF_ONE);
    match read.value() {
        PropertyValue::Text { text } => on_one_line(text.as_str(), MOST_OF_ONE),
        PropertyValue::Url { url } => on_one_line(url.as_str(), MOST_OF_ONE),
        PropertyValue::Number { number: found } => number(f64::from(*found)),
        PropertyValue::Checkbox { ticked } => yes_or_no(*ticked).to_owned(),
        PropertyValue::Date { day, last_day } => match last_day {
            Some(last) => format!("{day} to {last}"),
            None => day.to_string(),
        },
        PropertyValue::Select { option } => option.name.as_str().to_owned(),
        PropertyValue::MultiSelect { options } => {
            listed(options.iter().map(|it| it.name.as_str()).collect())
        }
        PropertyValue::Tags { tags } => listed(tags.iter().map(|it| it.name.as_str()).collect()),
        PropertyValue::Person { people } => {
            listed(people.iter().map(|it| it.display_name.as_str()).collect())
        }
        // Cut nowhere: the mark of a page belongs to its title.
        PropertyValue::Relation { has_hidden, .. } => {
            let mut names: Vec<String> = read.pages().map(about).collect();
            if *has_hidden {
                names.push("pages that you are not told of".to_owned());
            }
            names.join(", ")
        }
    }
}

/// What a column can have, for whoever filters by it.
pub(super) fn can_have(column: &Property) -> String {
    let what = match column.kind {
        PropertyKind::Text => "a text",
        PropertyKind::Url => "an address on the web",
        PropertyKind::Number => "a number",
        PropertyKind::Checkbox => "yes or no",
        PropertyKind::Date => "a day, or several",
        PropertyKind::Select => "one of",
        PropertyKind::MultiSelect => "any of",
        PropertyKind::Tags => "tags",
        PropertyKind::Person => {
            "people, of whom you are told only whether it is you or @Someone: \
             the person who asks is `you`"
        }
        PropertyKind::Relation => "other pages",
    };
    let Some(options) = &column.options else {
        return what.to_owned();
    };
    if options.is_empty() {
        return format!("{what} no options so far");
    }
    let names = options.iter().take(MOST_OPTIONS);
    let names: Vec<_> = names.map(|option| option.name.as_str()).collect();
    let more = match options.len().saturating_sub(MOST_OPTIONS) {
        0 => String::new(),
        more => format!(", and {more} more"),
    };
    format!("{what}: {}{more}", names.join(", "))
}

/// The columns of a database, one on each line, with at most so many bytes.
pub(super) fn columns(all: &[Property], most: usize) -> String {
    let mut lines = String::new();
    for (shown, column) in all.iter().enumerate() {
        let line = format!("- {}: {}\n", column.name.as_str(), can_have(column));
        if lines.len() + line.len() > most {
            let _always_fits = writeln!(lines, "- and {} more columns", all.len() - shown);
            break;
        }
        lines += &line;
    }
    lines
}

#[cfg(test)]
#[path = "values_tests.rs"]
mod tests;
