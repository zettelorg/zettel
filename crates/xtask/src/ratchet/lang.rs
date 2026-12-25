//! The languages the size and complexity caps know, each with caps and a scan floor of its own.

use super::is_generated;
use crate::repo;

/// Script extensions: everything the `TypeScript` grammars parse.
pub(crate) const SCRIPT_EXTS: &[&str] = &["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"];

/// A family of source files that shares caps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lang {
    Rust,
    /// TypeScript and JavaScript.
    Script,
    /// CSS: capped like [`Lang::Script`] in length, not measured for complexity.
    Style,
}

impl Lang {
    /// The language of a hand-written source file; `None` for generated and other files.
    pub(crate) fn of(path: &str) -> Option<Self> {
        if is_generated(path) {
            return None;
        }
        match repo::extension(path)?.as_str() {
            "rs" => Some(Self::Rust),
            "css" => Some(Self::Style),
            ext if SCRIPT_EXTS.contains(&ext) => Some(Self::Script),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lang_cases() {
        let cases: &[(&str, Option<Lang>)] = &[
            ("crates/api/src/lib.rs", Some(Lang::Rust)),
            ("web/src/App.tsx", Some(Lang::Script)),
            ("web/src/Big.TS", Some(Lang::Script)),
            ("web/tool.mts", Some(Lang::Script)),
            ("web/eslint.config.js", Some(Lang::Script)),
            ("web/src/index.css", Some(Lang::Style)),
            ("web/src/api/generated/Info.ts", None),
            ("README.md", None),
            ("Cargo.toml", None),
        ];
        for (path, want) in cases {
            assert_eq!(Lang::of(path), *want, "{path}");
        }
    }
}
