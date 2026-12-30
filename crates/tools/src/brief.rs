//! A schema in fewer words that mean the same: a model has the list of tools before it all the time.

use serde_json::{Value, json};
use zettel_api::ID_FORMAT;

pub(crate) fn shorten(schema: &mut Value) {
    match schema {
        Value::Object(fields) => fields.values_mut().for_each(shorten),
        Value::Array(items) => items.iter_mut().for_each(shorten),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => return,
    }
    let required = schema.get("required").cloned().unwrap_or_default();
    let is_required = |name: &str| {
        let mut required = required.as_array().into_iter().flatten();
        required.any(|it| it == name)
    };
    let fields = schema.get_mut("properties").and_then(Value::as_object_mut);
    for (name, field) in fields.into_iter().flatten() {
        leave_out_what_the_name_says(name, field);
        if !is_required(name) {
            leave_out_null(field);
        }
    }
    merge_variants(schema);
    leave_out_that_there_is_no_more(schema);
}

/// An object with fields has no others, and `check` holds a call to that. Only the arguments themselves say so in words.
fn leave_out_that_there_is_no_more(schema: &mut Value) {
    if let Some(schema) = schema.as_object_mut()
        && schema.contains_key("properties")
        && schema.get("additionalProperties") == Some(&Value::Bool(false))
    {
        schema.remove("additionalProperties");
    }
}

/// `page_id` needs nobody to say that it is a page, and an id. The route reads it as one, whatever is here.
fn leave_out_what_the_name_says(name: &str, field: &mut Value) {
    if let Some(field) = field.as_object_mut()
        && name.ends_with("_id")
        && field.get("format").is_some_and(|it| it == ID_FORMAT)
    {
        field.remove("description");
        field.remove("format");
    }
}

/// What may be left out needs no second way to say nothing. It is understood all the same: see `check`.
fn leave_out_null(field: &mut Value) {
    if let Some([value, null]) = field
        .get_mut("oneOf")
        .and_then(Value::as_array_mut)
        .map(Vec::as_mut_slice)
        && *null == json!({ "type": "null" })
    {
        *field = value.take();
    }
}

/// Puts variants together that only differ in the word that marks them: `first` and `last` have no fields,
/// and `before` and `after` have the same ones.
fn merge_variants(schema: &mut Value) {
    let Some(variants) = schema.get_mut("oneOf").and_then(Value::as_array_mut) else {
        return;
    };
    let mut merged: Vec<Value> = Vec::new();
    for variant in variants.drain(..) {
        let same = merged
            .iter_mut()
            .find_map(|earlier| words(earlier, &variant));
        match same {
            Some((words, more)) => words.extend(more),
            None => merged.push(variant),
        }
    }
    *variants = merged;
}

/// The words that mark `earlier`, and those to add to them, if nothing else tells the two apart.
fn words<'a>(earlier: &'a mut Value, later: &Value) -> Option<(&'a mut Vec<Value>, Vec<Value>)> {
    let mark = mark(later)?.to_owned();
    let more = later["properties"][&mark]["enum"].as_array()?.clone();
    let mut same = later.clone();
    same["properties"][&mark]["enum"] = earlier["properties"][&mark]["enum"].clone();
    if same != *earlier {
        return None;
    }
    let words = earlier["properties"][&mark]["enum"].as_array_mut()?;
    Some((words, more))
}

/// The field that says which variant it is.
fn mark(variant: &Value) -> Option<&str> {
    let required = variant["required"].as_array()?;
    let mut fields = variant["properties"].as_object()?.iter();
    let is_mark = |(name, field): &(&String, &Value)| {
        field["enum"].is_array() && required.iter().any(|it| it == name.as_str())
    };
    fields.find(is_mark).map(|(name, _)| name.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_variants_with_the_same_fields_are_put_together() {
        let variant = |words: &[&str], more: Value| {
            let mut variant = json!({
                "type": "object",
                "properties": { "to": { "type": "string", "enum": words } },
                "required": ["to"],
            });
            for (name, schema) in more.as_object().unwrap() {
                variant["properties"][name] = schema.clone();
            }
            variant
        };
        let id = json!({ "id": { "type": "string" } });
        let count = json!({ "id": { "type": "integer" } });
        let mut schema = json!({ "properties": { "order": { "oneOf": [
            variant(&["first"], json!({})),
            variant(&["last"], json!({})),
            variant(&["before"], id.clone()),
            variant(&["number"], count.clone()),
            variant(&["after"], id.clone()),
            { "type": "null" },
        ] } } });
        shorten(&mut schema);
        let expected = json!([
            variant(&["first", "last"], json!({})),
            variant(&["before", "after"], id),
            variant(&["number"], count),
            { "type": "null" },
        ]);
        assert_eq!(schema["properties"]["order"]["oneOf"], expected);
    }

    #[test]
    fn an_id_is_not_described_by_what_it_is_called() {
        let id = json!({ "type": "string", "format": ID_FORMAT, "description": "A page." });
        let mut schema = json!({ "properties": { "page_id": id, "after": id } });
        shorten(&mut schema);
        let bare = json!({ "type": "string" });
        assert_eq!(
            schema,
            json!({ "properties": { "page_id": bare, "after": id } })
        );
    }

    #[test]
    fn only_what_is_required_can_be_null() {
        let text = json!({ "type": "string" });
        let maybe = json!({ "oneOf": [text, { "type": "null" }] });
        let mut schema =
            json!({ "properties": { "icon": maybe, "expected": maybe }, "required": ["expected"] });
        shorten(&mut schema);
        assert_eq!(
            schema["properties"],
            json!({ "icon": text, "expected": maybe })
        );
    }
}
