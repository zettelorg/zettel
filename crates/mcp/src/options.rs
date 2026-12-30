//! What a client may choose in the address of the endpoint. Nothing here decides what it may read or change:
//! a model can write itself another address.

use url::form_urlencoded;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    pub tools: Shown,
}

/// Which tools a client has in front of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shown {
    /// `core`: the usual ones, those that take a token of more than `write`, and three that find the others and run
    /// them.
    #[default]
    Core,
    /// `all`: every one under its own name, for clients that load the definition of a tool only when they need it.
    /// The tools of a few areas are in no list (`definition::is_listed`): the two that run others are there for those.
    All,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BadOption {
    #[error("there is no option {0:?} here, only `tools`")]
    Name(String),
    #[error("`tools` is `core` or `all`, and not {0:?}")]
    Tools(String),
    #[error("`tools` is there more than once")]
    Twice,
}

impl BadOption {
    /// The name in the query that it is about.
    #[must_use]
    pub fn option(&self) -> &str {
        match self {
            Self::Name(name) => name,
            Self::Tools(_) | Self::Twice => "tools",
        }
    }
}

impl Options {
    /// Reads what comes after the `?`.
    ///
    /// # Errors
    ///
    /// For everything it does not know, so that nobody believes in an option that does nothing.
    pub fn read(query: Option<&str>) -> Result<Self, BadOption> {
        let mut tools = None;
        for (name, value) in form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
            let shown = match (&*name, &*value) {
                ("tools", "core") => Shown::Core,
                ("tools", "all") => Shown::All,
                ("tools", _) => return Err(BadOption::Tools(value.into_owned())),
                _ => return Err(BadOption::Name(name.into_owned())),
            };
            if tools.replace(shown).is_some() {
                return Err(BadOption::Twice);
            }
        }
        Ok(Self {
            tools: tools.unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_only_option_is_how_many_tools_are_shown() {
        for (query, tools) in [
            (None, Shown::Core),
            (Some(""), Shown::Core),
            (Some("tools=core"), Shown::Core),
            (Some("tools=all"), Shown::All),
        ] {
            assert_eq!(Options::read(query), Ok(Options { tools }), "{query:?}");
        }
    }

    #[test]
    fn anything_else_is_an_error() {
        let name = |name: &str| BadOption::Name(name.to_owned());
        let tools = |value: &str| BadOption::Tools(value.to_owned());
        for (query, expected) in [
            ("allow=share", name("allow")),
            ("tools=all&scope=admin", name("scope")),
            ("Tools=all", name("Tools")),
            ("tools", tools("")),
            ("tools=everything", tools("everything")),
            ("tools=al%6C%00", tools("all\0")),
            ("tools=core&tools=all", BadOption::Twice),
        ] {
            assert_eq!(Options::read(Some(query)), Err(expected), "{query}");
        }
    }
}
