//! JSON objects of the provider, read field by field. A mistake is reported by the field's name and
//! never by its value, because these objects hold tokens and personal data.

use serde_json::{Map, Value};

use crate::Error;

pub(crate) struct Object {
    /// What it is, for errors: "an ID token".
    what: &'static str,
    fields: Map<String, Value>,
}

impl Object {
    pub(crate) fn read(what: &'static str, bytes: &[u8]) -> Result<Self, Error> {
        let fields =
            serde_json::from_slice(bytes).map_err(|error| Error::malformed(what, &error))?;
        Ok(Self { what, fields })
    }

    /// `None` if it is something else than an object.
    pub(crate) fn from_value(what: &'static str, value: &Value) -> Option<Self> {
        let fields = value.as_object()?.clone();
        Some(Self { what, fields })
    }

    pub(crate) fn unusable(&self, name: &str) -> Error {
        Error::Invalid(format!("{} has no usable {name:?}", self.what))
    }

    /// The field, unless it is missing or `null`, which mean the same.
    pub(crate) fn get(&self, name: &str) -> Option<&Value> {
        self.fields.get(name).filter(|value| !value.is_null())
    }

    /// Whether the field is there at all, `null` included.
    pub(crate) fn names(&self, name: &str) -> bool {
        self.fields.contains_key(name)
    }

    /// Text that must be there.
    pub(crate) fn text(&self, name: &str) -> Result<&str, Error> {
        self.optional_text(name)?.ok_or_else(|| self.unusable(name))
    }

    /// Text that may be missing, but must be text when it is there.
    pub(crate) fn optional_text(&self, name: &str) -> Result<Option<&str>, Error> {
        self.get(name)
            .map(|value| value.as_str().ok_or_else(|| self.unusable(name)))
            .transpose()
    }

    /// A list of texts that may be missing.
    pub(crate) fn optional_texts(&self, name: &str) -> Result<Option<Vec<&str>>, Error> {
        self.get(name)
            .map(|value| texts(value).ok_or_else(|| self.unusable(name)))
            .transpose()
    }

    /// Seconds since 1970 that must be there.
    pub(crate) fn time(&self, name: &str) -> Result<i64, Error> {
        self.optional_time(name)?.ok_or_else(|| self.unusable(name))
    }

    pub(crate) fn optional_time(&self, name: &str) -> Result<Option<i64>, Error> {
        self.get(name)
            .map(|value| value.as_i64().ok_or_else(|| self.unusable(name)))
            .transpose()
    }
}

/// All of a list, or `None` if any of it is not text.
pub(crate) fn texts(value: &Value) -> Option<Vec<&str>> {
    value.as_array()?.iter().map(Value::as_str).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(text: &str) -> Object {
        Object::read("a thing", text.as_bytes()).unwrap()
    }

    #[test]
    fn fields_have_the_type_they_should_have_or_are_named_in_the_error() {
        let it = object(r#"{"a": "x", "n": 7, "l": ["p", "q"], "m": ["p", 1], "z": null}"#);
        assert_eq!(it.text("a"), Ok("x"));
        assert_eq!(it.time("n"), Ok(7));
        assert_eq!(it.optional_texts("l"), Ok(Some(vec!["p", "q"])));
        assert_eq!(it.optional_text("z"), Ok(None));
        assert_eq!(it.optional_time("none"), Ok(None));
        assert!(it.names("z") && !it.names("none"));

        let unusable = Err(Error::invalid(r#"a thing has no usable "n""#));
        assert_eq!(it.text("n"), unusable);
        assert!(it.text("none").is_err());
        assert!(it.time("a").is_err());
        assert!(it.time("none").is_err());
        assert!(it.optional_texts("m").is_err());
        assert!(it.optional_texts("a").is_err());
    }

    #[test]
    fn anything_but_an_object_is_refused() {
        for text in ["", "[]", "null", "{", r#""secret-text""#] {
            let error = Object::read("a thing", text.as_bytes()).err().unwrap();
            assert!(!error.to_string().contains("secret"), "{error}");
        }
    }
}
