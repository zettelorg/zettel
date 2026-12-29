//! Forward-only ratchet gates. `lines`, `complexity`, `suppressions`, `pins`, `sql` and `waits` are each one
//! `cargo xtask ratchet <name>` subcommand and follow the same shape: collect (I/O) → pure
//! `evaluate` → [`crate::report::Report`]. The other submodules are helpers they share.
//!
//! The caps hold only where the workspace lints do, so a test here also requires every crate to
//! inherit them (`[lints] workspace = true`).

mod cognitive;
mod cognitive_rust;
mod cognitive_script;
pub(crate) mod complexity;
#[cfg(test)]
mod copies;
pub(crate) mod frozen;
mod lang;
pub(crate) mod lines;
mod pin_parsers;
pub(crate) mod pins;
mod script_seams;
pub(crate) mod seams;
pub(crate) mod sql;
pub(crate) mod suppressions;
pub(crate) mod waits;
mod waits_kept;

/// Generated artifacts: emitted by `cargo run -p zettel-server --bin gen`, not written by hand, so
/// no human can act on a complaint about them. Entries ending in `/` are directory prefixes.
const GENERATED: &[&str] = &["web/src/api/generated/"];

/// Whether `path` is generated output (see [`GENERATED`]).
fn is_generated(path: &str) -> bool {
    GENERATED.iter().any(|entry| {
        if entry.ends_with('/') {
            path.starts_with(entry)
        } else {
            path == *entry
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_cases() {
        assert!(is_generated("web/src/api/generated/Info.ts"));
        assert!(!is_generated("web/src/api/client.ts"));
        assert!(!is_generated("web/src/api/generated.ts"));
    }

    /// A crate without `[lints] workspace = true` drops every workspace lint (`unwrap`, wildcard
    /// arms, `print*!`…) without a single suppression for `ratchet:suppressions` to count.
    #[test]
    fn every_crate_inherits_the_workspace_lints() {
        let root = crate::repo::root().unwrap_or_else(|e| panic!("{e:#}"));
        let crates = std::fs::read_dir(root.join("crates")).unwrap_or_else(|e| panic!("{e}"));
        let mut checked = 0;
        for entry in crates {
            let manifest = entry
                .unwrap_or_else(|e| panic!("{e}"))
                .path()
                .join("Cargo.toml");
            if !manifest.is_file() {
                continue;
            }
            let text = std::fs::read_to_string(&manifest).unwrap_or_else(|e| panic!("{e}"));
            let doc: toml::Table = toml::from_str(&text).unwrap_or_else(|e| panic!("{e}"));
            let inherits = doc
                .get("lints")
                .and_then(|lints| lints.get("workspace"))
                .and_then(toml::Value::as_bool);
            assert_eq!(
                inherits,
                Some(true),
                "{} lacks `[lints] workspace = true`",
                manifest.display()
            );
            checked += 1;
        }
        // Vacuous-pass guard: the workspace has six crates. Raise as the workspace grows.
        assert!(checked >= 6, "only {checked} crate manifests found");
    }
}
