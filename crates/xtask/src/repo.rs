//! Repository discovery and file listing — the only place the gates learn what exists.
//!
//! The file set comes from `git ls-files --cached --others --exclude-standard`: tracked files plus
//! untracked-but-not-ignored ones. That is exactly "what would be committed", so build output,
//! `node_modules`, worktrees and anything else `.gitignore` covers is excluded by the same rule git
//! itself uses — there is no hand-maintained skip list to drift, widen, or silently swallow real
//! source directories.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, Result, bail};

/// The repository root.
///
/// Derived from `CARGO_MANIFEST_DIR/../..` (baked at compile time, so the answer does not depend
/// on the current directory), falling back to `git rev-parse --show-toplevel` when that path does
/// not look like this workspace (e.g. the binary was copied elsewhere).
pub(crate) fn root() -> Result<PathBuf> {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    if let Some(candidate) = manifest.parent().and_then(Path::parent)
        && candidate.join("Cargo.toml").is_file()
        && candidate.join("crates").is_dir()
    {
        return Ok(candidate.to_path_buf());
    }
    let output = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .context("could not run `git rev-parse --show-toplevel`; is git installed?")?;
    if !output.status.success() {
        bail!(
            "cannot locate the repository root: `git rev-parse --show-toplevel` failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(PathBuf::from(
        String::from_utf8_lossy(&output.stdout).trim(),
    ))
}

/// Every file git would consider part of the working tree: tracked, plus untracked-not-ignored.
///
/// Paths are repo-relative with `/` separators, sorted and de-duplicated. Entries that are not a
/// regular file on disk are dropped: a tracked file deleted in the working tree (it no longer
/// exists to measure) and symlinks (so one file is never counted under two paths).
pub(crate) fn listed_files(root: &Path) -> Result<Vec<String>> {
    let output = Command::new("git")
        .args([
            "-c",
            "core.quotepath=off",
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .current_dir(root)
        .output()
        .context("could not run `git ls-files`; is git installed?")?;
    if !output.status.success() {
        bail!(
            "`git ls-files` failed in {}: {}",
            root.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let unique: BTreeSet<&str> = split_nul(&stdout).collect();
    Ok(unique
        .into_iter()
        .filter(|rel| is_regular_file(&root.join(rel)))
        .map(str::to_owned)
        .collect())
}

/// Splits `git ls-files -z` output into paths, dropping the empty trailing entry.
fn split_nul(raw: &str) -> impl Iterator<Item = &str> {
    raw.split('\0').filter(|entry| !entry.is_empty())
}

fn is_regular_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_file())
}

/// Reads a repo-relative file as UTF-8, with an error that names the path and what it is for.
pub(crate) fn read(root: &Path, rel: &str) -> Result<String> {
    std::fs::read_to_string(root.join(rel)).with_context(|| {
        format!(
            "cannot read `{rel}` (expected at {})",
            root.join(rel).display()
        )
    })
}

/// Lower-cased extension of a repo-relative path, if its file name has one.
///
/// Lower-cased so `Foo.RS` is governed like `foo.rs`; case-insensitive checkouts (macOS, Windows)
/// make such a file compile just fine.
pub(crate) fn extension(rel: &str) -> Option<String> {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let (stem, ext) = name.rsplit_once('.')?;
    if stem.is_empty() || ext.is_empty() {
        return None;
    }
    Some(ext.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_nul_drops_empty_entries() {
        let parts: Vec<&str> = split_nul("a.rs\0dir/b.ts\0\0").collect();
        assert_eq!(parts, vec!["a.rs", "dir/b.ts"]);
    }

    #[test]
    fn extension_cases() {
        let cases: &[(&str, Option<&str>)] = &[
            ("src/main.rs", Some("rs")),
            ("web/App.TSX", Some("tsx")),
            ("dir.d/Makefile", None),
            (".gitignore", None),
            ("trailing.", None),
            ("a/b/c.test.ts", Some("ts")),
        ];
        for (path, want) in cases {
            assert_eq!(extension(path).as_deref(), *want, "path {path}");
        }
    }
}
