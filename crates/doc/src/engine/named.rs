//! Which update gave something its name.

use std::collections::{BTreeSet, HashMap};

use zettel_api::BlockId;

use super::update::{Attribute, Holds, Place, Section, Worth, scan};

/// Those of `wanted` that this update writes as the id of something, such as a mention. Whoever goes through the
/// updates of a page in their order finds who wrote each of them first.
///
/// It reads what the update writes and not which bytes it has: words that say the same as an id are none. A value
/// that is put in the place of another does not say what it is a value of, so it counts as well. That is an id that
/// something gets which had one before.
///
/// Bytes that no engine would take have none.
#[must_use]
pub fn names_in(update: &[u8], wanted: &BTreeSet<BlockId>) -> BTreeSet<BlockId> {
    let Ok(found) = scan(update, usize::MAX) else {
        return BTreeSet::new();
    };
    let steps = found.sections.iter().flat_map(Section::steps);
    let names = steps.filter_map(|(_, step)| match (step.holds, step.place) {
        (
            Holds::Value(Worth::Name(name)),
            Place::Attribute(_, Attribute::Name) | Place::Beside { .. },
        ) => Some(name),
        _ => None,
    });
    let wanted: HashMap<&str, &BlockId> = wanted.iter().map(|id| (id.as_str(), id)).collect();
    let named = names.filter_map(|name| wanted.get(name).copied());
    named.cloned().collect()
}

#[cfg(test)]
#[path = "named_tests.rs"]
mod tests;
