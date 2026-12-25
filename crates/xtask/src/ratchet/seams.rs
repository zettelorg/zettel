//! Source a crate compiles from outside its own `src/`, which the complexity ratchet (it measures
//! `crates/<name>/src/**/*.rs` alone) would never see: any `include!` of code, and a module whose
//! `#[path]` attribute resolves outside `crates/<name>/src/`. A `#[path]` to a sibling inside
//! `src/` (the `*_tests.rs` files) stays measured and is fine; `include_str!`/`include_bytes!` are
//! data, not code. Integration tests under `crates/<name>/tests/` are not governed at all.
//!
//! The patterns are assembled with `concat!` in the tests so this file does not flag itself.

use crate::report::Section;

const INCLUDE: &str = concat!("include", "!(");
const PATH_ATTR: &str = concat!("#", "[path");

/// `crates/<name>/src/` for a governed path, else `None`.
fn src_root(path: &str) -> Option<String> {
    let mut parts = path.split('/');
    let (Some("crates"), Some(name), Some("src")) = (parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    (!name.is_empty()).then(|| format!("crates/{name}/src/"))
}

/// Joins `relative` onto the directory holding `file` and folds `.` and `..`.
/// `None` when the result climbs above the repository root.
pub(super) fn resolve(file: &str, relative: &str) -> Option<String> {
    let mut parts: Vec<&str> = file.split('/').collect();
    parts.pop();
    for part in relative.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    Some(parts.join("/"))
}

/// The quoted value of a `#[path = "..."]` attribute on `line`.
fn path_value(line: &str) -> Option<&str> {
    let (_, rest) = line.split_once(PATH_ATTR)?;
    let (_, quoted) = rest.split_once('"')?;
    quoted.split_once('"').map(|(value, _)| value)
}

/// Every escape in one governed file, as `path:line: <why>`. Pure.
pub(crate) fn escapes(path: &str, content: &str) -> Vec<String> {
    let Some(root) = src_root(path) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for (at, line) in content.lines().enumerate() {
        if line.trim_start().starts_with("//") {
            continue;
        }
        let place = format!("{path}:{}", at + 1);
        if line.contains(INCLUDE) {
            found.push(format!("{place}: include! of source"));
        }
        if let Some(value) = path_value(line) {
            let inside = resolve(path, value).is_some_and(|target| target.starts_with(&root));
            if !inside {
                found.push(format!(
                    "{place}: module path {value:?} resolves outside {root}"
                ));
            }
        }
    }
    found
}

/// The section listing every escape; empty when there are none.
pub(crate) fn section(escapes: Vec<String>) -> Section {
    Section::new(
        "source compiled from outside its crate's src/ (unmeasured by this ratchet)",
        escapes,
        "Move the code into the crate's src/ as an ordinary module, so the caps measure it. \
         include! of code and a #[path] reaching out of src/ are not allowed.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sibling_test_modules_are_fine() {
        let attr = concat!("#", "[path = \"pins_tests.rs\"]\nmod tests;\n");
        assert!(escapes("crates/xtask/src/ratchet/pins.rs", attr).is_empty());
        let nested = concat!("#", "[path = \"../a/b.rs\"]\n");
        assert!(escapes("crates/x/src/one/two.rs", nested).is_empty());
    }

    #[test]
    fn a_path_out_of_src_is_found() {
        let attr = concat!("#", "[path = \"../tests/helper.rs\"]\nmod helper;\n");
        let found = escapes("crates/x/src/lib.rs", attr);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found
                .first()
                .is_some_and(|item| item.starts_with("crates/x/src/lib.rs:1:")),
            "{found:?}"
        );
        let far = concat!("  #", "[path=\"../../../../etc/x.rs\"] mod x;\n");
        assert_eq!(escapes("crates/x/src/lib.rs", far).len(), 1);
    }

    #[test]
    fn include_of_code_is_found_and_data_is_not() {
        let code = concat!("include", "!(\"gen.rs\");\n");
        assert_eq!(escapes("crates/x/src/lib.rs", code).len(), 1);
        let data = concat!("const T: &str = include_str", "!(\"../../x.toml\");\n");
        assert!(escapes("crates/x/src/lib.rs", data).is_empty());
        let comment = concat!("// include", "!(\"gen.rs\")\n");
        assert!(escapes("crates/x/src/lib.rs", comment).is_empty());
    }

    #[test]
    fn ungoverned_files_are_skipped() {
        let attr = concat!("#", "[path = \"../../elsewhere.rs\"]\n");
        assert!(escapes("crates/x/tests/main.rs", attr).is_empty());
    }

    #[test]
    fn resolve_cases() {
        assert_eq!(resolve("a/b/c.rs", "d.rs").as_deref(), Some("a/b/d.rs"));
        assert_eq!(resolve("a/b/c.rs", "../d.rs").as_deref(), Some("a/d.rs"));
        assert_eq!(resolve("a/c.rs", "../../d.rs"), None);
    }
}
