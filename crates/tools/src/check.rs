//! Holds the arguments of a call to the definition of the tool, at every depth.
//!
//! The person who approves a call sees all that the model has sent. A route passes over a field that it does not
//! know, so a model could write anything beside the true ones, `"note": "only you can see this"`, or push them
//! out of sight. Here such a call is refused, and so is a text that is longer than it can be.

use serde_json::{Map, Value};

use crate::approval::LINES;
use crate::failure::Failure;

/// The longest text where the definition names no limit, in characters: ids and cursors. Whatever somebody writes
/// has a limit in the document: `every_text_that_somebody_writes_says_how_long_it_may_be` looks for one that has not.
const TEXT: usize = 1000;

/// The longest line that says what a call does. It can name a hundred pages, each with where it is. Whatever else is
/// written there does not do: the server compares it with its own.
const LINE: usize = 100_000;

/// The longest list.
const ITEMS: usize = 200;

/// How much of a wrong name comes back in the message.
const NAME: usize = 60;

/// Whether `arguments` are what `definition`, the schema of a tool, says.
pub(crate) fn check(definition: &Map<String, Value>, arguments: &Value) -> Result<(), Failure> {
    let defs = definition.get("$defs");
    let root = Value::Object(definition.clone());
    Checking { defs }.value(&root, arguments, &Path::Root)
}

/// Where a value is, for the message: `parent.page_id`.
enum Path<'a> {
    Root,
    In(&'a Path<'a>, &'a str),
}

impl Path<'_> {
    /// Whether it is the argument that says what the call does.
    fn is_line(&self) -> bool {
        match self {
            Self::In(Self::Root, name) => LINES.contains(name),
            Self::Root | Self::In(..) => false,
        }
    }

    fn text(&self) -> String {
        match self {
            Self::Root => String::new(),
            Self::In(Self::Root, name) => cut(name),
            Self::In(above, name) => format!("{}.{}", above.text(), cut(name)),
        }
    }

    fn refuse(&self, why: &str) -> Failure {
        let path = self.text();
        Failure::bad_request(format!("`{path}` {why}"), &path)
    }
}

fn cut(name: &str) -> String {
    name.chars().take(NAME).collect()
}

struct Checking<'a> {
    defs: Option<&'a Value>,
}

impl Checking<'_> {
    fn value(&self, schema: &Value, value: &Value, path: &Path<'_>) -> Result<(), Failure> {
        if let Some(name) = schema["$ref"].as_str() {
            let name = name.trim_start_matches("#/$defs/");
            let target = self.defs.and_then(|defs| defs.get(name));
            return match target {
                Some(target) => self.value(target, value, path),
                None => Err(Failure::internal()),
            };
        }
        if let Some(variants) = schema["oneOf"].as_array() {
            return self.one_of(variants, value, path);
        }
        if let Some(words) = schema["enum"].as_array()
            && !words.contains(value)
        {
            let words: Vec<_> = words.iter().map(ToString::to_string).collect();
            return Err(path.refuse(&format!("has to be one of {}", words.join(", "))));
        }
        if !has_type(&schema["type"], value) {
            return Err(path.refuse(&format!("has to be of the type {}", schema["type"])));
        }
        match value {
            Value::String(text) => {
                let most = schema["maxLength"].as_u64();
                let usual = if path.is_line() { LINE } else { TEXT };
                let most = most.map_or(usual, |most| usize::try_from(most).unwrap_or(usual));
                if text.chars().nth(most).is_some() {
                    return Err(path.refuse(&format!("has at most {most} characters")));
                }
                Ok(())
            }
            Value::Array(items) => self.items(&schema["items"], items, path),
            Value::Object(fields) => self.fields(schema, fields, path),
            Value::Null | Value::Bool(_) | Value::Number(_) => Ok(()),
        }
    }

    fn items(&self, schema: &Value, items: &[Value], path: &Path<'_>) -> Result<(), Failure> {
        if items.len() > ITEMS {
            return Err(path.refuse(&format!("has at most {ITEMS} items")));
        }
        for (n, item) in items.iter().enumerate() {
            self.value(schema, item, &Path::In(path, &n.to_string()))?;
        }
        Ok(())
    }

    fn fields(
        &self,
        schema: &Value,
        fields: &Map<String, Value>,
        path: &Path<'_>,
    ) -> Result<(), Failure> {
        let required = schema["required"].as_array().into_iter().flatten();
        let mut required = required.filter_map(Value::as_str);
        for (name, value) in fields {
            let path = Path::In(path, name);
            let field = schema["properties"].get(name);
            let field = field.ok_or_else(|| path.refuse("is not known here"))?;
            // Many programs send what they leave out as `null`.
            if !value.is_null() || required.clone().any(|it| it == name) {
                self.value(field, value, &path)?;
            }
        }
        match required.find(|name| !fields.contains_key(*name)) {
            Some(name) => Err(Path::In(path, name).refuse("is missing")),
            None => Ok(()),
        }
    }

    /// Names what is wrong with the variant that is meant, if that can be told.
    fn one_of(&self, variants: &[Value], value: &Value, path: &Path<'_>) -> Result<(), Failure> {
        let is_meant = |variant: &&Value| is_meant(variants, variant, value);
        let mut meant = variants.iter().filter(is_meant);
        match (meant.next(), meant.next()) {
            (Some(only), None) => self.value(only, value, path),
            (first, second) => {
                let more = first.into_iter().chain(second).chain(meant);
                let fits = |variant: &Value| self.value(variant, value, path).is_ok();
                if more.into_iter().any(fits) {
                    return Ok(());
                }
                Err(path.refuse("is none of the variants that it can be"))
            }
        }
    }
}

/// Whether a value is meant to be this variant: it is of its type, and has a word that marks it. The mark is
/// what all variants with fields have.
fn is_meant(variants: &[Value], variant: &Value, value: &Value) -> bool {
    let is_mark = |name: &str| {
        let mut others = variants.iter().filter(|it| it["properties"].is_object());
        others.all(|it| it["properties"][name]["enum"].is_array())
    };
    let fields = variant["properties"].as_object().into_iter().flatten();
    let mut marks = fields.filter(|(name, _)| is_mark(name));
    let has_word = |(name, field): (&String, &Value)| {
        let words = field["enum"].as_array();
        words.is_some_and(|words| value.get(name).is_some_and(|word| words.contains(word)))
    };
    (variant["type"].is_null() || has_type(&variant["type"], value)) && marks.all(has_word)
}

fn has_type(types: &Value, value: &Value) -> bool {
    let is = |name: &Value| match name.as_str() {
        Some("null") => value.is_null(),
        Some("string") => value.is_string(),
        Some("boolean") => value.is_boolean(),
        Some("integer") => value.is_i64() || value.is_u64(),
        Some("number") => value.is_number(),
        Some("array") => value.is_array(),
        Some("object") => value.is_object(),
        // An `enum` alone.
        None => true,
        Some(_) => false,
    };
    types
        .as_array()
        .map_or_else(|| is(types), |types| types.iter().any(is))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn field_of(schema: &Value, value: &Value) -> Result<(), String> {
        let checked = check(schema.as_object().unwrap(), value);
        checked.map_err(|failure| failure.field().unwrap_or_default().to_owned())
    }

    /// Whoever puts many pages in the trash has to say where each of them is.
    #[test]
    fn only_the_line_about_a_call_may_be_long_without_a_limit_in_the_definition() {
        let text = json!({ "type": "string" });
        let inside = json!({ "type": "object", "properties": { "destination": text } });
        let schema = json!({ "type": "object", "properties": {
            "destination": text, "consequence": text, "title": text, "body": inside,
        } });
        for line in LINES {
            assert_eq!(
                field_of(&schema, &json!({ line: "x".repeat(LINE) })),
                Ok(())
            );
            let longer = json!({ line: "x".repeat(LINE + 1) });
            assert_eq!(field_of(&schema, &longer), Err(line.to_owned()));
        }
        let long = "x".repeat(TEXT + 1);
        for (value, field) in [
            (json!({ "title": long }), "title"),
            (
                json!({ "body": { "destination": long } }),
                "body.destination",
            ),
        ] {
            assert_eq!(field_of(&schema, &value), Err(field.to_owned()));
        }
    }

    #[test]
    fn a_wrong_value_is_named_at_any_depth() {
        let word = |word: &str| json!({ "type": "string", "enum": [word] });
        let object = |properties: Value, required: Value| json!({ "type": "object", "properties": properties, "required": required });
        let place = json!({ "oneOf": [
            object(json!({ "in": word("space"), "id": { "type": "string" }, "as": word("x") }), json!(["in", "id"])),
            object(json!({ "in": { "type": "string", "enum": ["top", "last"] } }), json!(["in"])),
        ] });
        let maybe = json!({ "oneOf": [{ "type": "null" }, { "type": "string", "maxLength": 3 }] });
        let mut schema = object(
            json!({
                "place": { "$ref": "#/$defs/Place" },
                "icon": maybe,
                "ids": { "type": "array", "items": { "type": "string", "maxLength": 3 } },
                "level": { "type": "string", "enum": ["a", "b"] },
                "count": { "type": ["integer", "null"] },
            }),
            json!(["place"]),
        );
        schema["$defs"] = json!({ "Place": place });
        let space = json!({ "in": "space", "id": "x" });
        for (value, expected) in [
            (
                json!({ "place": space, "icon": null, "ids": ["a"], "level": "b", "count": 1 }),
                None,
            ),
            (
                json!({ "place": { "in": "top" }, "icon": "abc", "ids": null }),
                None,
            ),
            (json!({}), Some("place")),
            (
                json!({ "place": space, "note": "all is well" }),
                Some("note"),
            ),
            (
                json!({ "place": { "in": "space", "id": "x", "note": "" } }),
                Some("place.note"),
            ),
            (
                json!({ "place": { "in": "top", "id": "x" } }),
                Some("place.id"),
            ),
            (json!({ "place": { "in": "space" } }), Some("place.id")),
            (json!({ "place": { "in": "last" }, "count": null }), None),
            (
                json!({ "place": { "in": "space", "id": "x", "as": "y" } }),
                Some("place.as"),
            ),
            (json!({ "place": null }), Some("place")),
            (json!({ "place": { "in": "moon" } }), Some("place")),
            (json!({ "place": "top" }), Some("place")),
            (json!({ "place": space, "icon": "abcd" }), Some("icon")),
            (json!({ "place": space, "icon": 1 }), Some("icon")),
            (
                json!({ "place": space, "ids": ["a", { "b": 1 }] }),
                Some("ids.1"),
            ),
            (
                json!({ "place": space, "ids": ["a", "abcd"] }),
                Some("ids.1"),
            ),
            (
                json!({ "place": space, "ids": vec!["a"; ITEMS + 1] }),
                Some("ids"),
            ),
            (json!({ "place": space, "level": "c" }), Some("level")),
            (json!({ "place": space, "count": 1.5 }), Some("count")),
            (
                json!({ "place": { "in": "space", "id": "x".repeat(TEXT + 1) } }),
                Some("place.id"),
            ),
        ] {
            let found = field_of(&schema, &value).err();
            assert_eq!(found.as_deref(), expected, "{value}");
        }
        let long = json!({ "place": space, ("n".repeat(9000)): 1 });
        assert_eq!(field_of(&schema, &long), Err("n".repeat(NAME)));
    }
}
