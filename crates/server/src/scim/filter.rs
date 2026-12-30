//! The one kind of question that a provider asks: which resource has this name (RFC 7644, 3.4.2.2). Anything else is
//! refused, so that nobody takes a list of everything for the answer.

/// `attribute eq "value"`, with the attribute in small letters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Filter {
    pub(super) attribute: String,
    pub(super) value: String,
}

impl Filter {
    /// `None` if it asks for anything else.
    pub(super) fn read(text: &str) -> Option<Self> {
        let (attribute, rest) = text.trim().split_once(char::is_whitespace)?;
        let (operator, value) = rest.trim_start().split_once(char::is_whitespace)?;
        let is_name =
            |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | ':' | '_' | '-' | '$');
        if !operator.eq_ignore_ascii_case("eq") || !attribute.chars().all(is_name) {
            return None;
        }
        // With the rules of JSON for what is in the quotes. What comes after them is an error there too.
        let value: String = serde_json::from_str(value.trim()).ok()?;
        if value.chars().any(char::is_control) {
            // Nothing is called that, and Postgres cannot even look for one of them.
            return None;
        }
        Some(Self {
            attribute: attribute.to_ascii_lowercase(),
            value,
        })
    }
}

/// `members[value eq "…"]` and the like: the attribute, what it is chosen by, and what comes after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Path {
    /// In small letters.
    pub(super) attribute: String,
    pub(super) chosen: Option<Filter>,
    /// In small letters, such as `value` in `emails[type eq "work"].value`, or `formatted` in `name.formatted`.
    pub(super) part: Option<String>,
}

/// The long form of an attribute has the name of its schema before it. One of another schema is another attribute, however it
/// is called: it keeps its long name, and is nothing that is known here.
fn short(text: &str) -> &str {
    let schemas = [
        "urn:ietf:params:scim:schemas:core:2.0:User:",
        "urn:ietf:params:scim:schemas:core:2.0:Group:",
    ];
    let is_one = |schema: &&str| {
        let before = text.get(..schema.len());
        before.is_some_and(|before| before.eq_ignore_ascii_case(schema))
    };
    let schema = schemas.into_iter().find(is_one).map_or(0, |it| it.len());
    text.get(schema..).unwrap_or(text)
}

impl Path {
    /// `None` if it is none.
    pub(super) fn read(text: &str) -> Option<Self> {
        let text = short(text.trim());
        let lower = |text: &str| {
            let is_word = !text.is_empty()
                && text
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '$' | '-' | '_'));
            is_word.then(|| text.to_ascii_lowercase())
        };
        if let Some((attribute, rest)) = text.split_once('[') {
            let (inner, after) = rest.rsplit_once(']')?;
            let part = match after.strip_prefix('.') {
                Some(part) => Some(lower(part)?),
                None if after.is_empty() => None,
                None => return None,
            };
            return Some(Self {
                attribute: lower(attribute)?,
                chosen: Some(Filter::read(inner)?),
                part,
            });
        }
        let (attribute, part) = match text.split_once('.') {
            Some((attribute, part)) => (attribute, Some(lower(part)?)),
            None => (text, None),
        };
        Some(Self {
            attribute: lower(attribute)?,
            chosen: None,
            part,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(attribute: &str, value: &str) -> Option<Filter> {
        Some(Filter {
            attribute: attribute.to_owned(),
            value: value.to_owned(),
        })
    }

    #[test]
    fn only_the_question_for_one_name_is_understood() {
        assert_eq!(
            Filter::read(r#"userName eq "ana""#),
            filter("username", "ana")
        );
        assert_eq!(
            Filter::read(r#" externalId  EQ  "a \"b\" c" "#),
            filter("externalid", r#"a "b" c"#)
        );
        for other in [
            "",
            "userName",
            "userName eq",
            "userName eq ana",
            r#"userName sw "a""#,
            r#"userName eq "a" or userName eq "b""#,
            r#"not (userName eq "a")"#,
            r#"userName eq "a"#,
            "userName eq 1",
            r#"userName eq "a\u0000""#,
        ] {
            assert_eq!(Filter::read(other), None, "{other}");
        }
    }

    #[test]
    fn a_path_leads_to_an_attribute_a_part_of_it_or_one_of_several() {
        let path = |attribute: &str, chosen: Option<Filter>, part: Option<&str>| {
            Some(Path {
                attribute: attribute.to_owned(),
                chosen,
                part: part.map(str::to_owned),
            })
        };
        assert_eq!(Path::read("active"), path("active", None, None));
        assert_eq!(
            Path::read("name.givenName"),
            path("name", None, Some("givenname"))
        );
        assert_eq!(
            Path::read(r#"members[value eq "1"]"#),
            path("members", filter("value", "1"), None)
        );
        assert_eq!(
            Path::read(r#"emails[type eq "work"].value"#),
            path("emails", filter("type", "work"), Some("value"))
        );
        let long = "urn:ietf:params:scim:schemas:core:2.0:User:userName";
        assert_eq!(Path::read(long), path("username", None, None));
        assert_eq!(
            Path::read("cost_center-2"),
            path("cost_center-2", None, None)
        );
        // It is not the `active` that is kept here.
        assert_eq!(Path::read("urn:example:2.0:User:active"), None);
        for other in [
            "",
            "a b",
            "members[",
            "members[]",
            "members[value]",
            "a.b.c",
            "a[x eq \"1\"]b",
        ] {
            assert_eq!(Path::read(other), None, "{other}");
        }
    }
}
