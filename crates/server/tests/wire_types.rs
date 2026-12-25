//! Enforces the wire-type rule from `crates/api`: every schema in the OpenAPI
//! document has a ts-rs export, and every ts-rs export is a schema in the
//! OpenAPI document. Together with `check:gen` (committed output is fresh),
//! this makes ts-rs the single source of every TypeScript type the UI sees on
//! the wire.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use utoipa::OpenApi as _;

/// Type names `zettel_api::export_typescript` writes, from the `<Name>.ts` files
/// it produces in a scratch directory.
fn exported_typescript_names() -> Result<BTreeSet<String>> {
    let scratch = std::env::temp_dir().join(format!("zettel-wire-types-{}", std::process::id()));
    let _ = fs::remove_dir_all(&scratch);
    zettel_api::export_typescript(&scratch).context("exporting TypeScript types")?;
    let names = ts_names_in(&scratch);
    fs::remove_dir_all(&scratch)?;
    names
}

fn ts_names_in(dir: &Path) -> Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();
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
        names.insert(stem.to_owned());
    }
    Ok(names)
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
    let exported = exported_typescript_names()?;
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
