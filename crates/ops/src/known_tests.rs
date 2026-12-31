use serde_json::json;

use super::*;
use crate::testing::{document, good, only, parameter, reference, with};

/// An object with these fields, which nobody has to say.
fn object(fields: &Value) -> Value {
    json!({ "type": "object", "properties": fields })
}

fn word(words: &[&str]) -> Value {
    json!({ "type": "string", "enum": words })
}

/// `"type": null` is how a small document says "anything", which the document of the API says without a `type`.
fn types() -> Value {
    let text = json!({ "type": "string" });
    json!({
        "Move": object(&json!({
            "parent_page_id": text, "before_page_id": text, "position": word(&["first", "last"]),
            "reach": { "oneOf": [{ "type": "null" }, reference("Reach")] },
            "blocks": { "type": "array", "items": reference("Block") },
            "notes": { "type": "object" }, "whatever": { "type": null }, "of": { "type": "object", "additionalProperties": text },
        })),
        "Reach": { "oneOf": [
            object(&json!({ "kind": word(&["space"]), "space_id": text })),
            object(&json!({ "kind": word(&["workspace"]), "mcp": text })),
        ] },
        "Block": object(&json!({ "id": text, "content": reference("Content") })),
        "Content": { "oneOf": [
            object(&json!({ "kind": word(&["image"]), "width": text })),
            object(&json!({ "kind": word(&["quote"]), "inside": { "type": "array", "items": reference("Block") } })),
        ] },
        "Nothing": { "type": "object", "additionalProperties": false },
    })
}

/// What the document of these types says about a value of the type `name`.
fn unknown(name: &str, json: &str) -> Option<UnknownName> {
    let document = document(&[], &types());
    let (schemas, problems) = Schemas::read(document.components.as_ref());
    assert_eq!(problems, []);
    let schema = schemas.at(&format!("#/components/schemas/{name}")).unwrap();
    schemas.unknown_name(&schema, &mut serde_json::Deserializer::from_str(json))
}

#[test]
fn an_unknown_name_is_found_at_any_depth_and_says_where_it_is() {
    for (json, field) in [
        (r#"{ "parent_page_id": "x", "position": "first" }"#, None),
        (r#"{ "parent_pageid": "x" }"#, Some("parent_pageid")),
        (r#"{ "parent_page_id": null, "x": null }"#, Some("x")),
        (
            r#"{ "blocks": [{ "id": "a" }, { "id": "b", "indnt": 1 }] }"#,
            Some("blocks[1].indnt"),
        ),
        (
            r#"{ "blocks": [{ "content": { "kind": "quote", "inside": [{ "content": { "kind": "image", "x": 1 } }] } }] }"#,
            Some("blocks[0].content.inside[0].content.x"),
        ),
        // The first one is told.
        (r#"{ "one": 1, "two": 2 }"#, Some("one")),
        // A name that is written in another way is the same name.
        (r#"{ "\u0070osition": "last" }"#, None),
    ] {
        let found = unknown("Move", json);
        assert_eq!(found.as_ref().map(UnknownName::field), field, "{json}");
    }
}

/// What does not belong to the variant that is meant is as unknown as a name that nothing has, before its word and after
/// it.
#[test]
fn a_name_of_another_variant_is_unknown() {
    for (reach, field) in [
        (r#"{ "kind": "space", "space_id": "x" }"#, None),
        (
            r#"{ "kind": "workspace", "space_id": "x" }"#,
            Some("reach.space_id"),
        ),
        (
            r#"{ "space_id": "x", "kind": "workspace" }"#,
            Some("reach.space_id"),
        ),
        // Which one is meant is not to be told, so whoever reads it says what is wrong.
        (r#"{ "space_id": "x" }"#, None),
        (r#"{ "kind": "moon", "space_id": "x" }"#, None),
        (r#"{ "kind": "moon", "x": 1 }"#, Some("reach.x")),
        // One that says nothing does no harm, wherever it is from. One that nothing has is a mistake all the same.
        (r#"{ "kind": "workspace", "space_id": null }"#, None),
        (r#"{ "space_id": null, "kind": "workspace" }"#, None),
        (r#"{ "kind": "workspace", "x": null }"#, Some("reach.x")),
        ("null", None),
        ("7", None),
    ] {
        let found = unknown("Move", &format!(r#"{{ "reach": {reach} }}"#));
        assert_eq!(found.as_ref().map(UnknownName::field), field, "{reach}");
    }
}

/// A field that an older program still sends is taken, and nobody who asks what there is hears of it.
#[test]
fn a_deprecated_field_is_known_and_not_told() {
    let schema = object(&json!({
        "title": { "type": "string" }, "edit": { "type": "string", "deprecated": true },
    }));
    assert_eq!(unknown_name(&schema, &json!({ "edit": "set_title" })), None);
    let unknown = unknown_name(&schema, &json!({ "edits": 1 })).unwrap();
    assert_eq!(
        unknown.to_string(),
        "`edits` is not known here. There are `title`"
    );
}

#[test]
fn what_may_have_any_name_is_not_looked_into() {
    let json = r#"{ "notes": { "a": { "b": 1 } }, "whatever": { "a": 1 }, "of": { "a": "x" } }"#;
    assert_eq!(unknown("Move", json), None);
    let nothing = unknown("Nothing", r#"{ "a": 1 }"#).unwrap();
    assert_eq!(
        nothing.to_string(),
        "`a` is not known here. There is nothing to say in its place"
    );
}

/// The words are for whoever has to write the request again, which is often a model.
#[test]
fn the_name_that_was_meant_is_told_with_all_that_there_are() {
    let told = |json: &str| unknown("Move", json).unwrap().to_string();
    let all = "`before_page_id`, `blocks`, `notes`, `of`, `parent_page_id`, `position`, `reach`, `whatever`";
    for near in ["parent_pageid", "parentPageId", "parent_id", "parent"] {
        assert_eq!(
            told(&format!(r#"{{ "{near}": 1 }}"#)),
            format!("`{near}` is not known here, did you mean `parent_page_id`? There are {all}")
        );
    }
    let far = told(r#"{ "zzz": 1 }"#);
    assert_eq!(far, format!("`zzz` is not known here. There are {all}"));
    let of_the_variant = told(r#"{ "reach": { "kind": "space", "x": 1 } }"#);
    assert!(of_the_variant.ends_with("There are `kind`, `space_id`"));
    // Nobody gets back a name of any length.
    let long = unknown("Move", &format!(r#"{{ "{}": 1 }}"#, "n".repeat(9000)));
    assert_eq!(long.unwrap().field(), "n".repeat(MOST_OF_A_NAME));
}

/// Whoever is sent to the wrong field tries that one next.
#[test]
fn a_name_is_only_told_as_meant_if_it_can_be() {
    let text = json!({ "type": "string" });
    let schema = object(&json!({
        "title": text, "parent_page_id": text, "space_id": text, "before_page_id": text, "after_page_id": text,
        "icon": text, "markdown": text, "of": text,
    }));
    for (name, meant) in [
        ("content", None),
        ("page_id", Some("parent_page_id")),
        ("space", Some("space_id")),
        ("titel", Some("title")),
        ("afterPageId", Some("after_page_id")),
        ("markdwon", Some("markdown")),
        ("id", None),
        ("on", None),
        ("page", Some("parent_page_id")),
    ] {
        let mut json = serde_json::Map::new();
        json.insert(name.to_owned(), 1.into());
        let unknown = unknown_name(&schema, &Value::Object(json)).unwrap();
        assert_eq!(unknown.meant.as_deref(), meant, "{name}");
    }
}

/// Whoever reads the value finds that again, and says it better.
#[test]
fn nothing_is_said_about_json_that_is_broken_or_of_another_type() {
    for json in [
        "",
        "{",
        r#"{ "position": "#,
        "[]",
        "7",
        r#"{ "blocks": 7 }"#,
    ] {
        assert_eq!(unknown("Move", json), None, "{json}");
    }
}

/// The arguments of a tool are checked by its own definition, which has its types beside it.
#[test]
fn a_schema_can_have_its_types_beside_it() {
    let schema = json!({
        "type": "object",
        "properties": { "reach": { "$ref": "#/$defs/Reach" }, "limit": { "type": "integer" } },
        "$defs": { "Reach": object(&json!({ "space_id": { "type": "string" } })) },
    });
    let field = |json: &Value| unknown_name(&schema, json).map(|it| it.field().to_owned());
    assert_eq!(
        field(&json!({ "limit": 1, "reach": { "space_id": "x" } })),
        None
    );
    assert_eq!(
        field(&json!({ "reach": { "space": "x" } })).unwrap(),
        "reach.space"
    );
    assert_eq!(field(&json!({ "$defs": 1 })).unwrap(), "$defs");
}

#[test]
fn a_query_has_the_names_that_the_route_takes() {
    let changes = json!({
        "operationId": "get_page", "x-token": "read", "x-effect": null, "requestBody": null,
        "parameters": [
            parameter("path", "page_id", true, &reference("PageId")),
            parameter("query", "after", false, &reference("PageId")),
        ],
    });
    let route = only("get /api/pages/{page_id}", with(good(), &changes));
    assert_eq!(route.unknown_in_query(["after"].into_iter()), None);
    let unknown = route
        .unknown_in_query(["after", "afer"].into_iter())
        .unwrap();
    assert_eq!(unknown.field(), "afer");
    assert_eq!(
        unknown.to_string(),
        "`afer` is not known here, did you mean `after`? There are `after`"
    );
    // One of the path is none of the query.
    assert!(route.unknown_in_query(["page_id"].into_iter()).is_some());
}
