//! Answers for people: `name: value` for one thing, a table for several.

use unicode_width::UnicodeWidthStr as _;

use crate::text::Clean;
use crate::value::Json;

/// Shown for null, so that a column is never empty without a reason.
const NOTHING: &str = "-";

/// The answer as lines, each with its line break. A value that is text from somebody else stays on its
/// line, so it cannot look like another field or another row.
pub(crate) fn shown(value: &Json) -> String {
    match value {
        Json::List(items) if items.iter().any(is_object) => table(items),
        Json::List(items) => items.iter().map(|item| cell(item) + "\n").collect(),
        Json::Object(_) => lines(value),
        Json::Null | Json::Plain(_) | Json::Text(_) => cell(value) + "\n",
    }
}

fn is_object(value: &Json) -> bool {
    matches!(value, Json::Object(_))
}

fn lines(object: &Json) -> String {
    let mut all = String::new();
    for (name, value) in flat(object) {
        match value {
            Json::List(items) if items.iter().any(is_object) => {
                all.push_str(&format!("{name}:\n{}", indented(&table(items))));
            }
            Json::Null | Json::Plain(_) | Json::Text(_) | Json::List(_) | Json::Object(_) => {
                all.push_str(&format!("{name}: {}\n", cell(value)));
            }
        }
    }
    all
}

fn indented(text: &str) -> String {
    text.lines().map(|line| format!("  {line}\n")).collect()
}

/// The fields of an object, with those of an object in it under `outer.inner`.
fn flat(object: &Json) -> Vec<(String, &Json)> {
    let Json::Object(fields) = object else {
        return Vec::new();
    };
    let mut all = Vec::new();
    for (name, value) in fields {
        let name = Clean::line(name).as_str().to_owned();
        if is_object(value) {
            let inner = flat(value).into_iter();
            all.extend(inner.map(|(inside, value)| (format!("{name}.{inside}"), value)));
        } else {
            all.push((name, value));
        }
    }
    all
}

/// One value on one line.
fn cell(value: &Json) -> String {
    match value {
        Json::Null => NOTHING.to_owned(),
        Json::Plain(text) => text.clone(),
        Json::Text(text) => Clean::line(text).as_str().to_owned(),
        Json::List(items) if items.is_empty() => NOTHING.to_owned(),
        Json::List(items) => joined(items.iter().map(cell), ", "),
        Json::Object(_) => {
            let fields = flat(value).into_iter();
            joined(
                fields.map(|(name, value)| format!("{name}={}", cell(value))),
                " ",
            )
        }
    }
}

fn joined(parts: impl Iterator<Item = String>, between: &str) -> String {
    parts.collect::<Vec<_>>().join(between)
}

fn table(items: &[Json]) -> String {
    let rows: Vec<_> = items.iter().map(flat).collect();
    let mut names: Vec<&str> = Vec::new();
    for (name, _) in rows.iter().flatten() {
        if !names.contains(&name.as_str()) {
            names.push(name);
        }
    }
    let mut columns: Vec<Vec<String>> =
        names.iter().map(|name| vec![name.to_uppercase()]).collect();
    for row in &rows {
        for (name, column) in names.iter().zip(&mut columns) {
            let value = row.iter().find(|(field, _)| field == name);
            column.push(value.map_or_else(|| NOTHING.to_owned(), |(_, value)| cell(value)));
        }
    }
    let widths: Vec<usize> = columns.iter().map(|column| width(column)).collect();
    (0..=rows.len())
        .map(|at| {
            let cells = columns.iter().zip(&widths);
            let cells = cells.map(|(column, width)| padded(&column[at], *width));
            joined(cells, "  ").trim_end().to_owned() + "\n"
        })
        .collect()
}

fn width(column: &[String]) -> usize {
    column.iter().map(|cell| cell.width()).max().unwrap_or(0)
}

fn padded(cell: &str, width: usize) -> String {
    let missing = width.saturating_sub(cell.width());
    format!("{cell}{}", " ".repeat(missing))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(json: &str) -> String {
        shown(&serde_json::from_str(json).unwrap())
    }

    #[test]
    fn one_thing_is_written_in_lines() {
        assert_eq!(
            text(
                r#"{ "name": "Family", "icon": null, "reach": { "kind": "space", "id": 7 },
                     "tags": ["a", "b"], "none": [], "people": [{ "id": 1, "name": "Ana" }] }"#
            ),
            "name: Family\nicon: -\nreach.kind: space\nreach.id: 7\ntags: a, b\nnone: -\n\
             people:\n  ID  NAME\n  1   Ana\n"
        );
    }

    #[test]
    fn several_things_are_a_table_whose_columns_line_up() {
        assert_eq!(
            text(
                r#"[{ "icon": "🌳", "title": "Garden", "in": [{ "id": 1, "n": "x" }] },
                    { "icon": "é", "title": "日本", "extra": true }]"#
            ),
            "ICON  TITLE   IN        EXTRA\n\
             🌳    Garden  id=1 n=x  -\n\
             é     日本    -         true\n"
        );
        assert_eq!(text("[]"), "");
        assert_eq!(text(r#"["a", 2]"#), "a\n2\n");
    }

    #[test]
    fn a_name_cannot_pretend_to_be_another_field_or_row() {
        let forged = r#"{ "name": "x\nrole: owner", "note\nrole": "\u001b[31m\u202e" }"#;
        assert_eq!(text(forged), "name: x role: owner\nnote role: [31m\n");
        assert_eq!(text(&format!("[{forged}]")).lines().count(), 2);
    }
}
