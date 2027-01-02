//! What the columns of a database are called here, and which options they have.

use std::collections::HashSet;

use unicode_normalization::UnicodeNormalization as _;
use zettel_api::PropertyName;

use super::cells::{CellValue, ColumnKind, Find, Raw, read};
use super::tables::Choice;
use crate::vault::folded;

/// How many options a property can have that is made by an import.
pub(super) const MOST_OPTIONS: usize = 100;

/// A name as the database compares those of properties: without its case and its accents. Two columns that differ in nothing else
/// would be one, and the values of the other gone.
fn compared(name: &str) -> String {
    let plain = name.nfkd().filter(|c| !('\u{300}'..='\u{36F}').contains(c));
    // Upper case first: then `ß` is the same as `ss`.
    let upper = plain.flat_map(char::to_uppercase);
    upper.flat_map(char::to_lowercase).collect()
}

/// A name that no other column has.
pub(super) fn unique(name: &str, place: usize, taken: &mut HashSet<String>) -> PropertyName {
    let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = name.chars().take(PropertyName::MAX_CHARS - 6).collect();
    let fallback = format!("Column {}", place + 1);
    let base = match PropertyName::try_from(short.clone()) {
        Ok(_) => short,
        Err(_no_name) => fallback,
    };
    let mut number = 1;
    loop {
        let tried = match number {
            1 => base.clone(),
            number => format!("{base} ({number})"),
        };
        if let Ok(tried) = PropertyName::try_from(tried)
            && taken.insert(compared(tried.as_str()))
        {
            return tried;
        }
        number += 1;
    }
}

pub(super) fn options(cells: &[&Raw], kind: ColumnKind, find: Find<'_>) -> Vec<Choice> {
    let (mut options, mut known) = (Vec::new(), HashSet::new());
    for cell in cells {
        let names = match read(kind, cell, find) {
            Some(CellValue::Select(name)) => vec![name],
            Some(CellValue::MultiSelect(names)) => names,
            _ => Vec::new(),
        };
        for (at, name) in names.into_iter().enumerate() {
            if known.insert(folded(name.as_str())) {
                let color = cell.options.get(at).map(|(_, color)| color.clone());
                options.push(Choice {
                    name,
                    color: color.unwrap_or_default(),
                });
            }
        }
    }
    options
}
