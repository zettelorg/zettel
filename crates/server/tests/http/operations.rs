//! What a command line and an AI client are made from: the name of every operation, one sentence on what
//! it does, and what it does to things. The rules are in `zettel-ops`.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result};
use serde_json::Value;
use zettel_ops::{Answer, Body, Catalog, Effect};

#[test]
fn every_operation_can_be_a_command() -> Result<()> {
    let document = zettel_server::document();
    let catalog = Catalog::read(&document)?;
    let json: Value = serde_json::from_str(&zettel_server::openapi_json()?)?;
    let paths = json["paths"].as_object().context("no paths")?;
    let all = paths.values().filter_map(Value::as_object).flatten();
    let ours = all.filter(|(_, operation)| operation["x-audience"] != "provider");
    assert_eq!(catalog.operations().len(), ours.count(), "one is missing");
    Ok(())
}

/// The command line reads the document from a file, and the server has it in memory.
#[test]
fn the_document_says_the_same_from_a_file() -> Result<()> {
    let file = serde_json::from_str(&zettel_server::openapi_json()?)?;
    let from_file = Catalog::read(&file)?;
    let from_memory = Catalog::read(&zettel_server::document())?;
    assert_eq!(from_file.operations(), from_memory.operations());
    assert!(from_file == from_memory, "the types differ");
    Ok(())
}

/// Every object in this schema, with where it is, and whatever else can have fields.
fn objects_in<'a>(schema: &'a Value, at: &str, found: &mut Vec<(String, &'a Value)>) {
    let has_fields = ["properties", "additionalProperties", "allOf", "anyOf"];
    if schema["type"] == "object" || has_fields.iter().any(|it| !schema[*it].is_null()) {
        found.push((at.to_owned(), schema));
    }
    for (name, field) in schema["properties"].as_object().into_iter().flatten() {
        objects_in(field, &format!("{at}.{name}"), found);
    }
    for variant in schema["oneOf"].as_array().into_iter().flatten() {
        objects_in(variant, at, found);
    }
    if schema["items"].is_object() {
        objects_in(&schema["items"], &format!("{at}[]"), found);
    }
}

/// What the document says about a name that it does not have, and what the server does with one, is the same for the body
/// of every operation, at any depth. The sweep sends such a name to each route.
#[test]
fn every_body_says_that_it_has_no_other_names() -> Result<()> {
    let catalog = Catalog::read(&zettel_server::document())?;
    let json: Value = serde_json::from_str(&zettel_server::openapi_json()?)?;
    let types = &json["components"]["schemas"];
    let strange = serde_json::json!({ "no_such_name": 1 });
    let mut count = 0;
    for operation in catalog.operations() {
        let Body::Json(body) = &operation.body else {
            continue;
        };
        let id = operation.id.as_str();
        for schema in catalog.schemas().reachable(body) {
            let mut objects = Vec::new();
            objects_in(&types[schema.name()], schema.name(), &mut objects);
            for (at, object) in objects {
                // A map: its names are those that people gave to their properties, and nobody else knows them.
                if object["properties"].is_null() && object["additionalProperties"].is_object() {
                    continue;
                }
                assert_eq!(object["additionalProperties"], false, "{id}: {at}");
                for unknown in ["allOf", "anyOf"] {
                    assert!(object[unknown].is_null(), "{id}: {at} has {unknown}");
                }
                count += 1;
            }
        }
        let refused = catalog.schemas().unknown_name(body, &strange);
        let refused = refused.with_context(|| format!("{id} takes any name"))?;
        assert_eq!(refused.field(), "no_such_name", "{id}");
    }
    assert!(count > 100, "{count}");
    Ok(())
}

/// Everywhere else `null` says the same as nothing. Here it says something, so it has to be there. Do not add to this: a
/// program that sends `null` for what it leaves out would do something that nobody asked for.
#[test]
fn few_fields_have_a_null_that_says_something() -> Result<()> {
    let catalog = Catalog::read(&zettel_server::document())?;
    let json: Value = serde_json::from_str(&zettel_server::openapi_json()?)?;
    let types = &json["components"]["schemas"];
    let mut found = BTreeSet::new();
    for operation in catalog.operations() {
        let Body::Json(body) = &operation.body else {
            continue;
        };
        for schema in catalog.schemas().reachable(body) {
            let mut objects = Vec::new();
            objects_in(&types[schema.name()], schema.name(), &mut objects);
            for (at, object) in objects {
                let required = object["required"].as_array().into_iter().flatten();
                for name in required.filter_map(Value::as_str) {
                    let field = &object["properties"][name];
                    let is_null = |it: &Value| it == "null" || it["type"] == "null";
                    let mut said = [&field["type"], &field["oneOf"]]
                        .into_iter()
                        .filter_map(Value::as_array)
                        .flatten();
                    if said.any(is_null) {
                        found.insert(format!("{at}.{name}"));
                    }
                }
            }
        }
    }
    let expected = [
        "AiCheckInput.model",
        "AiSettingsInput.choice",
        "PublicLinkSettings.ends_at",
        "PublicLinkSettings.name",
        "RecoverBody.from",
    ];
    assert_eq!(found, BTreeSet::from(expected.map(str::to_owned)));
    Ok(())
}

/// The rule finds these routes by their path, so it must still find them.
#[test]
fn a_change_of_access_answers_only_what_somebody_without_access_may_be_told() -> Result<()> {
    let catalog = Catalog::read(&zettel_server::document())?;
    let changes = catalog.operations().iter().filter(|operation| {
        let path = operation.path.as_str();
        operation.effect != Effect::Read && (path.ends_with("/access") || path.contains("/access/"))
    });
    let answers = changes.map(|operation| match &operation.answer {
        Answer::Json(shape) => (operation.id.as_str(), Some(shape.schema().name())),
        Answer::Nothing
        | Answer::Bytes(_)
        | Answer::Events(_)
        | Answer::Socket
        | Answer::Redirect => (operation.id.as_str(), None),
    });
    let answers: BTreeMap<_, _> = answers.collect();
    // Whoever changes one line of a list is told what that has come to.
    let expected = [
        ("inherit_page_access", Some("AccessChanged")),
        ("restrict_page", Some("AccessChanged")),
        ("set_page_access", Some("LevelSet")),
        ("set_space_access", Some("LevelSet")),
    ];
    assert_eq!(answers, BTreeMap::from(expected));
    Ok(())
}
