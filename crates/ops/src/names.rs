//! What an operation is called: its id, which is also the name of its MCP tool, and its command.

use std::fmt;

/// `<verb>_<object>`: the name of the handler, unique in the whole API.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct OperationId(String);

/// The tag of an operation, and the first word of its command.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Group(String);

impl OperationId {
    pub(crate) fn new(id: &str) -> Self {
        Self(id.to_owned())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Group {
    pub(crate) fn new(tag: &str) -> Self {
        Self(tag.to_owned())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// `entry` for `entries`, `page` for `pages`, and `audit` for `audit`.
    fn singular(&self) -> String {
        match self.0.strip_suffix("ies") {
            Some(stem) => format!("{stem}y"),
            None => self.0.strip_suffix('s').unwrap_or(&self.0).to_owned(),
        }
    }
}

impl fmt::Display for OperationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Display for Group {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The command after the word of the group: `add_group_member` in `groups` is `add-member`, and
/// `get_health` in `server` is `health`.
pub(crate) fn command(id: &OperationId, group: &Group) -> String {
    let singular = group.singular();
    let mut words: Vec<&str> = id.as_str().split('_').collect();
    let is_group = |word: &&str| *word == group.as_str() || *word == singular;
    if let Some(at) = words.iter().skip(1).position(is_group) {
        words.remove(at + 1);
    }
    if words.len() > 1 && words.first() == Some(&"get") {
        words.remove(0);
    }
    words.join("-")
}

#[cfg(test)]
#[path = "names_tests.rs"]
mod tests;
