//! What a command line and an AI client are made from: the name of every operation, one sentence on what
//! it does, and what it does to things. The rules are in `zettel-ops`.

use anyhow::{Context as _, Result};
use serde_json::Value;
use zettel_ops::{Answer, Catalog, Effect, outdated};

#[test]
fn every_operation_can_be_a_command() -> Result<()> {
    let document = zettel_server::document();
    let catalog = Catalog::read(&document)?;
    let json: Value = serde_json::from_str(&zettel_server::openapi_json()?)?;
    let paths = json["paths"].as_object().context("no paths")?;
    let all = paths.values().filter_map(Value::as_object).flatten();
    let ours = all.filter(|(_, operation)| operation["x-audience"] != "provider");
    assert_eq!(catalog.operations().len(), ours.count(), "one is missing");

    let outdated = outdated(&document);
    assert!(
        outdated.is_empty(),
        "take these out of NOT_YET in crates/ops/src/not_yet.rs:\n{}",
        outdated.join("\n")
    );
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

/// The rule finds these routes by their path, so it must still find them.
#[test]
fn a_change_of_access_answers_without_the_new_state() -> Result<()> {
    let catalog = Catalog::read(&zettel_server::document())?;
    let changes = catalog.operations().iter().filter(|operation| {
        let path = operation.path.as_str();
        operation.effect != Effect::Read && (path.ends_with("/access") || path.contains("/access/"))
    });
    let answers: Vec<_> = changes.map(|operation| &operation.answer).collect();
    assert_eq!(answers, [&Answer::Nothing; 4]);
    Ok(())
}
