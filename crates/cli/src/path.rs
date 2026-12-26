//! The path of a request. It is made of checked parts and of nothing else, so it leads to the route that was
//! meant: whoever reads an address drops line breaks, takes `..` for "go up" and decodes `%2e`.

use std::fmt;

use zettel_ops::PathTemplate;

use crate::problem::Problem;

/// One part of a path: ASCII letters, digits, `-`, `_`, `~` and `.`, and not only dots. Every id and every
/// name in an address of the API has this form, and nobody reads it in another way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Segment(String);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum PathError {
    #[error(
        "{0:?} cannot be a part of an address: use only letters, digits, -, _, ~ and ., and not only dots"
    )]
    NotPlain(String),
    #[error("{0:?} is no path of the API: it begins with /api/")]
    NotOfTheApi(String),
    #[error("a query has no control characters, spaces or #: write them as %0A, %20 and %23")]
    NoQuery,
    #[error("the address needs a value for {0}")]
    Missing(String),
}

impl From<PathError> for Problem {
    fn from(error: PathError) -> Self {
        Self::Usage(error.to_string())
    }
}

impl Segment {
    pub(crate) fn new(text: &str) -> Result<Self, PathError> {
        let is_plain =
            |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'~' | b'.');
        if text.bytes().all(is_plain) && text.bytes().any(|byte| byte != b'.') {
            return Ok(Self(text.to_owned()));
        }
        Err(PathError::NotPlain(text.to_owned()))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

/// `/api/groups/0192…`
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ApiPath(Vec<Segment>);

impl ApiPath {
    /// The path of a route with a value for each of its placeholders.
    pub(crate) fn of(
        template: &PathTemplate,
        values: &[(&str, Segment)],
    ) -> Result<Self, PathError> {
        let parts = template.as_str().trim_start_matches('/').split('/');
        let filled = parts.map(|part| {
            let name = part.strip_prefix('{').and_then(|it| it.strip_suffix('}'));
            let Some(name) = name else {
                return Segment::new(part);
            };
            let value = values.iter().find(|(given, _)| *given == name);
            let value = value.map(|(_, value)| value.clone());
            value.ok_or_else(|| PathError::Missing(name.to_owned()))
        });
        filled.collect::<Result<_, _>>().map(Self)
    }

    /// Reads a path that somebody wrote.
    pub(crate) fn parse(path: &str) -> Result<Self, PathError> {
        let Some(rest) = path.strip_prefix("/api/") else {
            return Err(PathError::NotOfTheApi(path.to_owned()));
        };
        let parts = std::iter::once("api").chain(rest.split('/'));
        parts.map(Segment::new).collect::<Result<_, _>>().map(Self)
    }

    pub(crate) fn segments(&self) -> impl ExactSizeIterator<Item = &str> {
        self.0.iter().map(Segment::as_str)
    }
}

impl fmt::Display for ApiPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|part| write!(f, "/{}", part.0))
    }
}

/// A query as somebody wrote it, without its `?`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RawQuery(String);

impl RawQuery {
    pub(crate) fn new(query: &str) -> Result<Self, PathError> {
        if query
            .chars()
            .any(|c| c.is_control() || matches!(c, '#' | ' '))
        {
            return Err(PathError::NoQuery);
        }
        Ok(Self(query.to_owned()))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_plain_or_refused() {
        for plain in [
            "google",
            "a.b-c_d~",
            "..a",
            "0192f3a4-5b6c-7d8e-9f00-112233445566",
        ] {
            assert_eq!(Segment::new(plain).map(|it| it.0), Ok(plain.to_owned()));
        }
        for bad in [
            "", ".", "..", "...", ".\n.", "goo\tgle", "a\r", "%2e%2e", "%2E.", "a/b", "a\\b",
            "a?b", "a#b", "a b", " a", "é", "a\0", "\u{7f}", "a;b", "a:b", "a@b",
        ] {
            assert_eq!(
                Segment::new(bad),
                Err(PathError::NotPlain(bad.to_owned())),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_path_that_somebody_wrote_is_made_of_plain_parts() {
        let good = "/api/workspaces/family/groups";
        assert_eq!(
            ApiPath::parse(good).map(|it| it.to_string()),
            Ok(good.to_owned())
        );
        for bad in [
            "/api/groups/../../G2",
            "/api/./x",
            "/api/%2e%2e/x",
            "/api/x/",
            "/api//x",
            "/api/",
            "/api/x\n",
            "/api/.\t./x",
        ] {
            assert!(
                matches!(ApiPath::parse(bad), Err(PathError::NotPlain(_))),
                "{bad:?}"
            );
        }
        for elsewhere in [
            "//evil.example/api/x",
            "/\\evil.example",
            "https://evil.example/api/x",
            "/api",
            "api/x",
            "",
        ] {
            assert!(
                matches!(ApiPath::parse(elsewhere), Err(PathError::NotOfTheApi(_))),
                "{elsewhere:?}"
            );
        }
        assert!(RawQuery::new("a=b&c=%20/é").is_ok());
        for bad in ["a\tb", "a\n", "a#b", "a b"] {
            assert_eq!(RawQuery::new(bad), Err(PathError::NoQuery), "{bad:?}");
        }
    }
}
