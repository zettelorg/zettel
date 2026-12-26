//! Regenerates the committed API artifacts from the Rust types:
//!
//! - `api/openapi.json` — the OpenAPI document the server serves;
//! - `web/src/api/generated/*.ts` — TypeScript twins of the `zettel-api` types, and `ApiRoutes.ts`,
//!   which says what each route takes and answers with;
//! - `web/src/editor/contract/generated/`: what the editor has to agree on with the server, for its tests.
//!
//! `cargo run -p zettel-server --bin gen` rewrites them. With `--check` nothing is
//! written; it exits 1 and lists the stale files if the committed copies differ
//! from what the code would generate (the CI drift guard).
//!
//! Exit codes: 0 up to date / written, 1 out of date (`--check`), 2 error.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context as _, bail};
use zettel_ops::Catalog;

// A sibling file in `src/bin/` would be a binary of its own.
#[path = "gen/contract.rs"]
mod contract;
#[path = "gen/limits.rs"]
mod limits;
#[path = "gen/route_table.rs"]
mod route_table;

const OPENAPI_PATH: &str = "api/openapi.json";
const TS_DIR: &str = "web/src/api/generated";
const CONTRACT_DIR: &str = "web/src/editor/contract/generated";
/// Owned entirely by this tool: files in here that it did not generate are stale.
const OWNED: [&str; 2] = [TS_DIR, CONTRACT_DIR];

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            let _ = writeln!(io::stderr(), "gen: {error:#}");
            ExitCode::from(2)
        }
    }
}

fn run() -> anyhow::Result<ExitCode> {
    let check = match std::env::args().nth(1).as_deref() {
        None => false,
        Some("--check") => true,
        Some(other) => bail!("unknown argument {other:?}; usage: gen [--check]"),
    };

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let expected = render()?;

    if check {
        let stale = stale_files(&root, &expected)?;
        if stale.is_empty() {
            return Ok(ExitCode::SUCCESS);
        }
        let mut stderr = io::stderr().lock();
        writeln!(stderr, "generated files are out of date:")?;
        for path in &stale {
            writeln!(stderr, "  {}", path.display())?;
        }
        writeln!(stderr, "run `mise run gen` and commit the result")?;
        return Ok(ExitCode::from(1));
    }

    // Replace these wholesale so types deleted in Rust disappear.
    for owned in OWNED.map(|dir| root.join(dir)) {
        if owned.exists() {
            fs::remove_dir_all(&owned).with_context(|| format!("removing {}", owned.display()))?;
        }
    }
    for (path, contents) in &expected {
        let path = root.join(path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, contents).with_context(|| format!("writing {}", path.display()))?;
    }
    writeln!(io::stdout(), "wrote {} files", expected.len())?;
    Ok(ExitCode::SUCCESS)
}

/// Every generated file, keyed by its path relative to the workspace root.
fn render() -> anyhow::Result<BTreeMap<PathBuf, String>> {
    let mut files = BTreeMap::new();
    files.insert(PathBuf::from(OPENAPI_PATH), zettel_server::openapi_json()?);

    // ts-rs writes to a directory, so export into a scratch one and read back.
    let scratch = std::env::temp_dir().join(format!("zettel-gen-{}", std::process::id()));
    let _ = fs::remove_dir_all(&scratch);
    zettel_api::export_typescript(&scratch).context("exporting TypeScript types")?;
    for entry in fs::read_dir(&scratch)? {
        let entry = entry?;
        let contents = fs::read_to_string(entry.path())?;
        files.insert(Path::new(TS_DIR).join(entry.file_name()), contents);
    }
    fs::remove_dir_all(&scratch)?;

    let routes = route_table::render(&Catalog::read(&zettel_server::document())?)?;
    files.insert(Path::new(TS_DIR).join("ApiRoutes.ts"), routes);
    let limits = limits::render(&zettel_api::WIRE_LIMITS)?;
    files.insert(Path::new(TS_DIR).join("WireLimits.ts"), limits);
    for (name, contents) in contract::render().context("the contract with the editor")? {
        files.insert(Path::new(CONTRACT_DIR).join(name), contents);
    }
    Ok(files)
}

/// Paths that are missing, differ, or exist on disk without being generated.
fn stale_files(root: &Path, expected: &BTreeMap<PathBuf, String>) -> io::Result<Vec<PathBuf>> {
    let mut stale: Vec<PathBuf> = expected
        .iter()
        .filter(|(path, contents)| {
            fs::read_to_string(root.join(path)).ok().as_deref() != Some(contents.as_str())
        })
        .map(|(path, _)| path.clone())
        .collect();

    for owned in OWNED.map(Path::new) {
        let Ok(entries) = fs::read_dir(root.join(owned)) else {
            continue;
        };
        for entry in entries {
            let path = owned.join(entry?.file_name());
            if !expected.contains_key(&path) {
                stale.push(path);
            }
        }
    }
    Ok(stale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_nobody_generates_is_stale_wherever_it_is() -> anyhow::Result<()> {
        let root = std::env::temp_dir().join(format!("zettel-gen-stale-{}", std::process::id()));
        let expected: BTreeMap<_, _> = OWNED
            .map(|dir| (Path::new(dir).join("known.json"), "{}".to_owned()))
            .into();
        for (path, contents) in &expected {
            fs::create_dir_all(root.join(path).with_file_name(""))?;
            fs::write(root.join(path), contents)?;
        }
        assert!(stale_files(&root, &expected)?.is_empty());
        for path in OWNED.map(|dir| Path::new(dir).join("made-up.json")) {
            let made_up = root.join(&path);
            fs::write(&made_up, "{}")?;
            assert_eq!(stale_files(&root, &expected)?, [path]);
            fs::remove_file(made_up)?;
        }
        fs::remove_dir_all(&root)?;
        Ok(())
    }
}
