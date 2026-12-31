use serde_json::json;
use zettel_tools::Tools;

use super::*;
use crate::testing::catalog_of_the_api;

/// Every name that a schema has for an argument or a field, at any depth.
fn names(schema: &Value, found: &mut Vec<String>) {
    for (name, field) in schema["properties"].as_object().into_iter().flatten() {
        found.push(name.clone());
        names(field, found);
    }
    let variants = schema["oneOf"].as_array().into_iter().flatten();
    for inner in variants.chain(schema.get("items")) {
        names(inner, found);
    }
    for (_, def) in schema["$defs"].as_object().into_iter().flatten() {
        names(def, found);
    }
}

/// A call is made of what the list says, and held to what the tool says.
#[test]
fn a_tool_is_shown_with_all_of_its_arguments_and_no_limit() {
    let tools = Tools::read(&catalog_of_the_api()).unwrap();
    let mut count = 0;
    for tool in tools.all().iter().filter(|tool| tool.is_core()) {
        let name = tool.name();
        let (text, schema) = whole(tool);
        assert!(tool.text().starts_with(&text), "{name}");
        let known = Value::Object(tool.schema().as_ref().clone());
        let schema = Value::Object(schema.as_ref().clone());
        let required = |of: &Value| of["required"].as_array().cloned().unwrap_or_default();
        assert_eq!(required(&schema), required(&known), "{name}");
        assert_eq!(schema["type"], "object", "{name}");
        let [mut shown, mut all] = [Vec::new(), Vec::new()];
        names(&schema, &mut shown);
        names(&known, &mut all);
        assert_eq!(shown, all, "{name}");
        count += 1;
    }
    assert!(count > 10, "{count}");
}

/// A model knows of each argument what it is, and where its value comes from.
#[test]
fn every_argument_is_described() {
    fn look(schema: &Value, at: &str) {
        for (name, field) in schema["properties"].as_object().into_iter().flatten() {
            let at = format!("{at}/{name}");
            let about = field["description"].as_str().unwrap_or_default();
            assert!(about.len() > 5, "{at} says nothing");
            // What the document has for people who write programs is not for a model.
            assert!(!about.contains("[`"), "{at}: {about}");
            look(field, &at);
            look(&field["items"], &at);
        }
    }
    let tools = Tools::read(&catalog_of_the_api()).unwrap();
    for tool in tools.all().iter().filter(|tool| tool.is_core()) {
        let (_, schema) = whole(tool);
        look(&Value::Object(schema.as_ref().clone()), tool.name());
    }
}

#[test]
fn a_field_that_is_called_like_a_limit_stays() {
    let text = json!({ "type": "string", "maxLength": 9, "description": "A name." });
    let list = json!({ "type": "array", "items": text, "maxItems": 3, "description": "Names." });
    let bare = json!({ "type": "array", "items": text });
    let schema = json!({ "properties": { "format": text, "names": list, "more": bare }, "required": ["format"] });
    let mut schema = schema.as_object().unwrap().clone();
    without_limits_in(&mut schema);
    let text = json!({ "type": "string", "description": "A name." });
    let list = json!({ "type": "array", "items": { "type": "string" }, "description": "Names." });
    let bare = json!({ "type": "array", "items": text });
    let expected = json!({ "properties": { "format": text, "names": list, "more": bare }, "required": ["format"] });
    assert_eq!(Value::Object(schema), expected);
}
