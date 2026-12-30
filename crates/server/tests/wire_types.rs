//! Enforces the wire-type rule from `crates/api`: every schema in the OpenAPI
//! document has a ts-rs export, and every ts-rs export is a schema in the
//! OpenAPI document. Together with `check:gen` (committed output is fresh),
//! this makes ts-rs the single source of every TypeScript type the UI sees on
//! the wire.
//!
//! It also reads both and refuses what would weaken those types: an id that is
//! not one of the branded `wire_id!` types, an alias of a plain type that no
//! `wire_name!` declares, `bigint` (which `JSON.parse` never produces) and `any`.
//! A name decides what an id is: `id`, `ids`, and anything ending in `_id`,
//! `_ids`, `Id` or `Ids`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use serde_json::Value;
use zettel_api::ID_FORMAT;

/// What `zettel_api::export_typescript` writes, as type name (from the
/// `<Name>.ts` file name) to file content.
fn exported_typescript(test: &str) -> Result<BTreeMap<String, String>> {
    let scratch =
        std::env::temp_dir().join(format!("zettel-wire-types-{test}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&scratch);
    zettel_api::export_typescript(&scratch).context("exporting TypeScript types")?;
    let files = ts_files_in(&scratch);
    fs::remove_dir_all(&scratch)?;
    files
}

fn ts_files_in(dir: &Path) -> Result<BTreeMap<String, String>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let (Some(stem), Some("ts")) = (
            path.file_stem().and_then(|s| s.to_str()),
            path.extension().and_then(|e| e.to_str()),
        ) else {
            bail!(
                "export_typescript wrote an unexpected file: {}",
                path.display()
            );
        };
        files.insert(stem.to_owned(), fs::read_to_string(&path)?);
    }
    Ok(files)
}

/// `source` without its comments. ts-rs writes `//` only for its file header.
fn without_comments(source: &str) -> String {
    let mut code = String::new();
    let mut rest = source;
    while let Some((before, after)) = rest.split_once("/*") {
        code.push_str(before);
        rest = after.split_once("*/").map_or("", |(_, after)| after);
    }
    code.push_str(rest);
    code.lines()
        .filter(|line| !line.starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_id_name(name: &str) -> bool {
    matches!(name, "id" | "ids")
        || ["_id", "_ids", "Id", "Ids"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
}

/// The declaration ts-rs writes for a `wire_id!` type.
fn branded(name: &str) -> String {
    format!("export type {name} = {{ \"__brand\": \"{name}\" }} & string;")
}

/// Exported types that are branded with their own name.
fn branded_names(files: &BTreeMap<String, String>) -> BTreeSet<String> {
    files
        .iter()
        .filter(|(name, source)| without_comments(source).contains(&branded(name)))
        .map(|(name, _)| name.clone())
        .collect()
}

/// `(name, type)` of every field in `code`, the type cut at the comma that ends it.
fn fields(code: &str) -> Vec<(&str, &str)> {
    code.match_indices(": ")
        .filter_map(|(at, _)| {
            let before = code.get(..at)?.trim_end_matches(['?', '"']);
            let name = before.rsplit(|c| !is_word(c)).next()?;
            let after = code.get(at + 2..)?;
            let mut depth = 0_u32;
            let end = after.find(|c| {
                match c {
                    '{' | '<' | '[' | '(' => depth += 1,
                    '}' | '>' | ']' | ')' if depth > 0 => depth -= 1,
                    ',' | ';' | '}' if depth == 0 => return true,
                    _ => {}
                }
                false
            });
            Some((name, after.get(..end.unwrap_or(after.len()))?))
        })
        .collect()
}

/// Everything wrong with one exported file. `ids` are the branded types,
/// `names` the ones `wire_name!` declares.
fn weak_types(
    name: &str,
    source: &str,
    ids: &BTreeSet<String>,
    names: &BTreeSet<String>,
) -> Vec<String> {
    let code = without_comments(source);
    let mut problems = Vec::new();
    // Quotes stay attached, so the string literal `"any"` is not the type `any`.
    let words: BTreeSet<&str> = code.split(|c| !is_word(c) && c != '"').collect();
    if words.contains("bigint") {
        problems.push(format!(
            "{name}: `bigint` (use i32/u32, f64 or a string newtype instead of a 64-bit integer)"
        ));
    }
    if words.contains("any") {
        problems.push(format!("{name}: `any` (give the field a real type)"));
    }
    if is_id_name(name) && !code.contains(&branded(name)) {
        problems.push(format!(
            "{name}: an id that is not branded (declare it with `wire_id!` in crates/api)"
        ));
    } else if ["string", "number"]
        .iter()
        .any(|plain| code.contains(&format!("export type {name} = {plain};")))
        && !names.contains(name)
    {
        problems.push(format!(
            "{name}: an alias of a plain type (declare it with `wire_id!` or `wire_name!`)"
        ));
    }
    for (field, ty) in fields(&code) {
        let is_branded = |word: &str| matches!(word, "Array" | "null") || ids.contains(word);
        let mut parts = ty.split(|c| !is_word(c)).filter(|word| !word.is_empty());
        if is_id_name(field) && !parts.all(is_branded) {
            problems.push(format!(
                "{name}.{field}: an id typed `{ty}` (use a `wire_id!` type, without a \
                 `#[ts(type)]` override)"
            ));
        }
    }
    problems
}

/// Whether every value `schema` allows is a branded id, a list of them or null.
fn is_id_schema(schema: &Value, ids: &BTreeSet<String>) -> bool {
    if let Some(target) = schema["$ref"].as_str() {
        return target
            .strip_prefix("#/components/schemas/")
            .is_some_and(|name| ids.contains(name));
    }
    let any_of = ["oneOf", "anyOf", "allOf"]
        .iter()
        .find_map(|key| schema[key].as_array());
    if let Some(options) = any_of {
        return options
            .iter()
            .all(|option| option["type"] == "null" || is_id_schema(option, ids));
    }
    let is_list = schema["type"] == "array"
        || schema["type"]
            .as_array()
            .is_some_and(|types| types.iter().all(|ty| ty == "array" || ty == "null"));
    is_list && is_id_schema(&schema["items"], ids)
}

/// Every id in an OpenAPI document that is not a reference to a branded one:
/// properties and parameters by their name, and any other schema with
/// the format of an id, or `uuid`. `at` is the JSON path of `node`.
fn weak_ids(node: &Value, at: &str, ids: &BTreeSet<String>) -> Vec<String> {
    let mut problems = Vec::new();
    let component = at.strip_prefix("/components/schemas/");
    let is_id = [ID_FORMAT, "uuid"].iter().any(|it| node["format"] == *it);
    if is_id && !component.is_some_and(|name| ids.contains(name)) {
        problems.push(format!("{at}: an inline id (refer to a `wire_id!` type)"));
    }
    let named = node["properties"].as_object().into_iter().flatten();
    let parameter = node["name"].as_str().zip(node.get("schema"));
    for (name, schema) in named
        .map(|(name, schema)| (name.as_str(), schema))
        .chain(parameter)
    {
        if is_id_name(name) && !is_id_schema(schema, ids) {
            problems.push(format!("{at}: `{name}` is not a `wire_id!` type"));
        }
    }
    let children: Vec<(String, &Value)> = match node {
        Value::Object(map) => map
            .iter()
            .map(|(key, value)| (key.clone(), value))
            .collect(),
        Value::Array(list) => list
            .iter()
            .enumerate()
            .map(|(index, value)| (index.to_string(), value))
            .collect(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => Vec::new(),
    };
    for (key, value) in children {
        problems.extend(weak_ids(value, &format!("{at}/{key}"), ids));
    }
    problems
}

/// Text components that say what they accept: `wire_name!` writes a `pattern`, and the other text
/// types in `crates/api` a `format`.
fn wire_names(doc: &Value) -> BTreeSet<String> {
    doc["components"]["schemas"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, schema)| {
            let format = schema["format"].as_str();
            schema["pattern"].is_string() || format.is_some_and(|format| format != ID_FORMAT)
        })
        .map(|(name, _)| name.clone())
        .collect()
}

fn openapi_schema_names() -> BTreeSet<String> {
    zettel_server::document()
        .components
        .map(|components| components.schemas.into_keys().collect())
        .unwrap_or_default()
}

fn list(names: &BTreeSet<&String>) -> String {
    names
        .iter()
        .map(|name| format!("  - {name}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn every_openapi_schema_has_a_typescript_export_and_vice_versa() -> Result<()> {
    let schemas = openapi_schema_names();
    let exported: BTreeSet<String> = exported_typescript("names")?.into_keys().collect();
    assert!(
        !schemas.is_empty(),
        "the OpenAPI document has no schemas; the comparison would prove nothing"
    );

    let missing_ts: BTreeSet<_> = schemas.difference(&exported).collect();
    let missing_schema: BTreeSet<_> = exported.difference(&schemas).collect();

    let mut problems = Vec::new();
    if !missing_ts.is_empty() {
        problems.push(format!(
            "in the OpenAPI document but not exported to TypeScript:\n{}\n\
             fix: derive `ts_rs::TS` on it in crates/api and add it (or a type that \
             contains it) to `export_typescript`",
            list(&missing_ts)
        ));
    }
    if !missing_schema.is_empty() {
        problems.push(format!(
            "exported to TypeScript but not in the OpenAPI document:\n{}\n\
             fix: reference it from a `#[utoipa::path]` (body/response), or register it \
             under `components(schemas(..))` in `src/openapi.rs`; if it is not a wire type, \
             remove it from `export_typescript`",
            list(&missing_schema)
        ));
    }
    assert!(
        problems.is_empty(),
        "OpenAPI schemas and ts-rs exports have drifted apart.\n\n{}\n\n\
         Every wire type derives serde + ToSchema + TS and is listed in \
         zettel_api::export_typescript (see crates/api/src/lib.rs).",
        problems.join("\n\n")
    );
    Ok(())
}

#[test]
fn exported_types_are_strong() -> Result<()> {
    let files = exported_typescript("strong")?;
    let doc: Value = serde_json::from_str(&zettel_server::openapi_json()?)?;
    let (ids, names) = (branded_names(&files), wire_names(&doc));
    assert!(
        !ids.is_empty() && !names.is_empty(),
        "no id or no name is exported; the check would prove nothing"
    );
    let mut problems: Vec<String> = files
        .iter()
        .flat_map(|(name, source)| weak_types(name, source, &ids, &names))
        .collect();
    problems.extend(weak_ids(&doc, "", &ids));
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    Ok(())
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// `weak_types` in a world with the id `PageId` and the name `PageName`.
fn weak(name: &str, source: &str) -> Vec<String> {
    weak_types(name, source, &set(&["PageId"]), &set(&["PageName"]))
}

#[test]
fn weak_types_are_found() {
    let types = [
        ("PageId", "string", "not branded"),
        ("PageId", "number", "not branded"),
        (
            "PageId",
            r#"{ "__brand": "UserId" } & string"#,
            "not branded",
        ),
        ("PageRef", "string", "alias"),
        ("PageNumber", "number", "alias"),
        ("Page", "{ size: bigint, }", "`bigint`"),
        ("Page", "{ meta: Array<any>, }", "`any`"),
        ("Page", "{ id: string, }", "Page.id"),
        ("Page", "{ id: number, }", "Page.id"),
        ("Page", "{ owner_id?: string | null, }", "Page.owner_id"),
        (
            "Page",
            "{ title: PageName, parentId: string, }",
            "Page.parentId",
        ),
        ("Page", "{ ids: Array<string>, }", "Page.ids"),
        (
            "Page",
            "{ child_ids: Array<string>, n: number, }",
            "Page.child_ids",
        ),
        ("Page", "{ childIds: Array<number>, }", "Page.childIds"),
        ("Page", "{ parent_id: PageRef, }", "Page.parent_id"),
        ("Page", "{ parent_id: PageId | string, }", "Page.parent_id"),
        ("Page", "{ meta: { page_id: string, }, }", "Page.page_id"),
    ];
    for (name, ty, want) in types {
        let problems = weak(name, &format!("export type {name} = {ty};"));
        assert_eq!(problems.len(), 1, "{ty}: {problems:?}");
        assert!(
            problems.iter().all(|p| p.contains(want)),
            "{ty}: {problems:?}"
        );
    }
}

#[test]
fn strong_types_are_not_flagged() {
    let source = "// any bigint in the header\nimport type { PageId } from \"./PageId\";\n\n\
                  /**\n * Holds any bigint, with id: string.\n */\n\
                  export type Page = { id: PageId, parent_id: PageId | null, \
                  child_ids: Array<PageId>, title: string, kind: \"any\" | \"one\", paid: string, };";
    assert_eq!(weak("Page", source), Vec::<String>::new());
    let id = "export type PageId = { \"__brand\": \"PageId\" } & string;";
    assert_eq!(weak("PageId", id), Vec::<String>::new());
    let name = "export type PageName = string;";
    assert_eq!(weak("PageName", name), Vec::<String>::new());
}

#[test]
fn weak_ids_are_found_in_the_openapi_document() {
    let reference =
        |name: &str| serde_json::json!({ "$ref": format!("#/components/schemas/{name}") });
    let text = serde_json::json!({ "type": "string" });
    let number = serde_json::json!({ "type": "integer", "format": "int32" });
    let id = serde_json::json!({ "type": "string", "format": ID_FORMAT });
    let uuid = serde_json::json!({ "type": "string", "format": "uuid" });
    let list = |items: &Value| serde_json::json!({ "type": "array", "items": items });
    let nullable = |schema: &Value| serde_json::json!({ "oneOf": [{ "type": "null" }, schema] });
    let page = reference("PageId");
    let cases = [
        ("id", page.clone(), 0),
        ("parent_id", nullable(&page), 0),
        ("child_ids", list(&page), 0),
        ("title", text.clone(), 0),
        ("id", text.clone(), 1),
        ("parentId", number, 1),
        ("child_ids", list(&text), 1),
        ("parent_id", nullable(&text), 1),
        ("parent_id", reference("PageRef"), 1),
        ("owner", id.clone(), 1),
        ("owners", list(&uuid), 1),
    ];
    for (name, schema, want) in cases {
        let doc = serde_json::json!({ "components": { "schemas": {
            "PageId": id,
            "Page": { "type": "object", "properties": { name: schema } },
        } } });
        let found = weak_ids(&doc, "", &set(&["PageId"]));
        assert_eq!(found.len(), want, "property {name}: {schema}: {found:?}");
        let doc = serde_json::json!({ "paths": { "/api/pages/{id}": { "get": {
            "parameters": [{ "name": name, "in": "path", "schema": schema }],
        } } } });
        let found = weak_ids(&doc, "", &set(&["PageId"]));
        assert_eq!(found.len(), want, "parameter {name}: {schema}: {found:?}");
    }
    let unbranded = serde_json::json!({ "components": { "schemas": { "PageRef": id } } });
    assert_eq!(weak_ids(&unbranded, "", &set(&["PageId"])).len(), 1);
}
