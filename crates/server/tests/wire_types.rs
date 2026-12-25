//! Enforces the wire-type rule from `crates/api`: every schema in the OpenAPI
//! document has a ts-rs export, and every ts-rs export is a schema in the
//! OpenAPI document. Together with `check:gen` (committed output is fresh),
//! this makes ts-rs the single source of every TypeScript type the UI sees on
//! the wire.
//!
//! It also reads the exported text and refuses what would weaken those types:
//! ids that are plain strings, `bigint` (which `JSON.parse` never produces) and
//! `any`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use utoipa::OpenApi as _;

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

/// Fields named `id` or `*_id` whose type is a plain `string`.
fn plain_string_ids(code: &str) -> Vec<&str> {
    code.match_indices(": string")
        .filter_map(|(at, _)| {
            code.get(..at)?
                .trim_end_matches('?')
                .rsplit(|c| !is_word(c))
                .next()
        })
        .filter(|field| *field == "id" || field.ends_with("_id"))
        .collect()
}

/// Everything wrong with one exported file.
fn weak_types(name: &str, source: &str) -> Vec<String> {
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
    let branded = format!("export type {name} = {{ \"__brand\": \"{name}\" }} & string;");
    if name.ends_with("Id") && !code.contains(&branded) {
        problems.push(format!(
            "{name}: an id that is not branded (declare it with `wire_id!` in crates/api)"
        ));
    }
    for field in plain_string_ids(&code) {
        problems.push(format!(
            "{name}.{field}: an id typed as a plain string (use a `wire_id!` type, without a \
             `#[ts(type)]` override)"
        ));
    }
    problems
}

fn openapi_schema_names() -> BTreeSet<String> {
    zettel_server::ApiDoc::openapi()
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
             under `components(schemas(..))` in `ApiDoc`; if it is not a wire type, \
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
    assert!(
        files.keys().any(|name| name.ends_with("Id")),
        "no id type is exported; the check would prove nothing"
    );
    let problems: Vec<String> = files
        .iter()
        .flat_map(|(name, source)| weak_types(name, source))
        .collect();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    Ok(())
}

#[test]
fn weak_types_are_found() {
    let cases = [
        ("PageId", "export type PageId = string;", "not branded"),
        (
            "PageId",
            r#"export type PageId = { "__brand": "UserId" } & string;"#,
            "not branded",
        ),
        ("Page", "export type Page = { size: bigint, };", "`bigint`"),
        ("Page", "export type Page = { meta: Array<any>, };", "`any`"),
        ("Page", "export type Page = { id: string, };", "Page.id"),
        (
            "Page",
            "export type Page = { owner_id?: string | null, };",
            "Page.owner_id",
        ),
    ];
    for (name, source, want) in cases {
        let problems = weak_types(name, source);
        assert_eq!(problems.len(), 1, "{source}: {problems:?}");
        assert!(
            problems.iter().all(|p| p.contains(want)),
            "{source}: {problems:?}"
        );
    }
}

#[test]
fn strong_types_are_not_flagged() {
    let source = "// any bigint in the header\nimport type { PageId } from \"./PageId\";\n\n\
                  /**\n * Holds any bigint, with id: string.\n */\n\
                  export type Page = { id: PageId, title: string, kind: \"any\" | \"one\", \
                  paid: string, };";
    assert_eq!(weak_types("Page", source), Vec::<String>::new());
    let id = "export type PageId = { \"__brand\": \"PageId\" } & string;";
    assert_eq!(weak_types("PageId", id), Vec::<String>::new());
}
