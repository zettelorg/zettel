//! Regenerates the committed API artifacts from the Rust types:
//!
//! - `api/openapi.json` — the OpenAPI document the server serves;
//! - `web/src/api/generated/*.ts` — TypeScript twins of the `zettel-api` types, and `ApiRoutes.ts`,
//!   which says what each route takes and answers with.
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
use utoipa::OpenApi as _;
use zettel_server::ApiDoc;

// A sibling file in `src/bin/` would be a binary of its own.
#[path = "gen/route_table.rs"]
mod route_table;

const OPENAPI_PATH: &str = "api/openapi.json";
/// Owned entirely by this tool: files in here that it did not generate are stale.
const TS_DIR: &str = "web/src/api/generated";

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

    // Replace the TS directory wholesale so types deleted in Rust disappear.
    let ts_dir = root.join(TS_DIR);
    if ts_dir.exists() {
        fs::remove_dir_all(&ts_dir).with_context(|| format!("removing {}", ts_dir.display()))?;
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

    let routes = route_table::render(&ApiDoc::openapi()).context("writing the route table")?;
    files.insert(Path::new(TS_DIR).join("ApiRoutes.ts"), routes);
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

    if let Ok(entries) = fs::read_dir(root.join(TS_DIR)) {
        for entry in entries {
            let path = Path::new(TS_DIR).join(entry?.file_name());
            if !expected.contains_key(&path) {
                stale.push(path);
            }
        }
    }
    Ok(stale)
}
