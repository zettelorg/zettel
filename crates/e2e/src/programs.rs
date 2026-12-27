//! Where the compiled programs are.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, ensure};
use zettel_test_support::shell::Shell;

/// Set by the setup script `programs` (`.config/nextest.toml`), which has just built them.
const FOLDER: &str = "ZETTEL_E2E_PROGRAMS";

/// One of the programs of this workspace.
///
/// # Errors
///
/// Fails if it was not built.
pub fn program(name: &str) -> Result<PathBuf> {
    let folder = std::env::var_os(FOLDER);
    let folder = folder.with_context(|| {
        format!(
            "{FOLDER} is not set. These tests run under cargo-nextest (`mise run test:rust:e2e`)"
        )
    })?;
    let program = Path::new(&folder).join(name);
    ensure!(program.is_file(), "there is no {}", program.display());
    Ok(program)
}

/// A home folder for somebody who uses the real `ztl`.
///
/// # Errors
///
/// Fails if the program was not built, or the folder cannot be made.
pub fn shell() -> Result<Shell> {
    Ok(Shell::new(program("ztl")?, &std::env::temp_dir())?)
}
