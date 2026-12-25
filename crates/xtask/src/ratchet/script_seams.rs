//! Ways a script could leave the rules `web/` is held to, checked by the complexity ratchet:
//!
//! - a module outside `web/` that `web/` imports: eslint and the strict compiler options never see
//!   it as a file of their own;
//! - under `web/src/`, an extension other than `.ts` and `.tsx`: the UI's lint rules do not apply;
//! - a second `eslint.config.*`: eslint uses the one nearest to a file.

use tree_sitter::{Node, Tree};

use super::cognitive::text;
use super::seams::resolve;
use crate::repo;
use crate::report::Section;

const WEB: &str = "web/";
const UI: &str = "web/src/";
const ESLINT_CONFIG: &str = "web/eslint.config.js";

/// Calls that load the module or the glob they are given.
const LOADERS: &[&str] = &[
    "import",
    "require",
    "require.resolve",
    "import.meta.glob",
    "vi.importActual",
];

/// Why the script at `path` may not be there, if it may not. Pure.
pub(crate) fn misplaced(path: &str) -> Option<String> {
    let name = path.rsplit('/').next().unwrap_or(path);
    if name.starts_with("eslint.config.") && path != ESLINT_CONFIG {
        return Some(format!("{path}: a second eslint configuration"));
    }
    let typed = matches!(repo::extension(path).as_deref(), Some("ts" | "tsx"));
    (path.starts_with(UI) && !typed).then(|| format!("{path}: not a .ts or .tsx file"))
}

/// Every import in the script at `path` that resolves outside `web/`, as `path:line: <what>`.
/// Scripts outside `web/` are not checked. Pure.
pub(crate) fn escapes(path: &str, source: &str, tree: &Tree) -> Vec<String> {
    let mut found = Vec::new();
    if path.starts_with(WEB) {
        visit(tree.root_node(), source, &mut |node, specifier| {
            if leaves_web(path, specifier) {
                let line = node.start_position().row + 1;
                found.push(format!("{path}:{line}: imports {specifier}"));
            }
        });
    }
    found
}

/// Calls `found` with every module specifier and glob under `node`.
fn visit(node: Node, source: &str, found: &mut impl FnMut(Node, &str)) {
    let specifiers = match node.kind() {
        "import_statement" | "export_statement" | "import_require_clause" => {
            node.child_by_field_name("source")
        }
        "call_expression" => node
            .child_by_field_name("function")
            .filter(|callee| LOADERS.contains(&loader(*callee, source).as_str()))
            .and_then(|_| node.child_by_field_name("arguments")),
        // `/// <reference path="…" />`
        "comment" => Some(node).filter(|c| text(*c, source).starts_with("/// <reference path=")),
        _ => None,
    };
    if let Some(node) = specifiers {
        for quoted in text(node, source)
            .split(['"', '\'', '`'])
            .skip(1)
            .step_by(2)
        {
            found(node, quoted);
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        visit(child, source, found);
    }
}

/// The callee without its type arguments.
fn loader(callee: Node, source: &str) -> String {
    let name = text(callee, source);
    name.split('<').next().unwrap_or_default().to_owned()
}

fn leaves_web(path: &str, specifier: &str) -> bool {
    let specifier = specifier.trim_start_matches('!');
    if specifier.starts_with("file:") {
        return true;
    }
    // `/src/…` is Vite's form for a path from web/ itself.
    let relative = specifier.starts_with("./") || specifier.starts_with("..");
    relative && !resolve(path, specifier).is_some_and(|target| target.starts_with(WEB))
}

/// The section listing every escape and misplaced file; empty when there are none.
pub(crate) fn section(problems: Vec<String>) -> Section {
    Section::new(
        "script(s) outside the rules for web/",
        problems,
        "Keep modules the UI uses in web/, write everything under web/src/ in .ts or .tsx, and keep \
         web/eslint.config.js the only eslint configuration.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ratchet::cognitive_script::parse_script;

    fn found(path: &str, source: &str) -> Vec<String> {
        escapes(path, source, &parse_script(path, source).unwrap())
    }

    #[test]
    fn an_import_that_leaves_web_is_found() {
        for source in [
            "import { a } from '../../shared/a';",
            "import '../../shared/a';",
            "import type { A } from '../../shared/a';",
            "export { a } from \"../../shared/a\";",
            "export * from '../../shared/a';",
            "import a = require('../../shared/a');",
            "const a = await import('../../shared/a');",
            "const a = import(`../../shared/${b}`);",
            "type A = import('../../shared/a').A;",
            "type A = typeof import('../../shared/a');",
            "const a = import.meta.glob<string>(['./*.ts', '!../../shared/*.ts']);",
            "const a = require('../../../elsewhere/a');",
            "const a = await vi.importActual('../../shared/a');",
            "import a from 'file:///tmp/a.js';",
            "/// <reference path=\"../../shared/a.d.ts\" />",
        ] {
            let found = found("web/src/a.ts", source);
            assert_eq!(found.len(), 1, "{source}: {found:?}");
            assert!(found[0].starts_with("web/src/a.ts:1: "), "{found:?}");
        }
    }

    #[test]
    fn imports_inside_web_and_other_strings_are_fine() {
        let source = "import a from 'react';\nimport b from './b';\nimport c from '../../src/c';\n\
                      const d = import.meta.glob('./generated/*.ts');\nconst e = '../../../admin';\n\
                      const f = new URL('../../api/openapi.json', import.meta.url);";
        assert_eq!(found("web/src/api/a.ts", source), Vec::<String>::new());
        assert!(found("scripts/a.ts", "import '../b';").is_empty());
    }

    #[test]
    fn misplaced_cases() {
        for bad in [
            "web/src/a.mts",
            "web/src/a.cts",
            "web/src/a.js",
            "web/src/a.jsx",
            "web/src/deep/a.mjs",
            "web/src/eslint.config.ts",
            "web/tooling/eslint.config.js",
            "eslint.config.mjs",
        ] {
            assert!(misplaced(bad).is_some(), "{bad}");
        }
        for good in [
            "web/src/a.ts",
            "web/src/a.test.tsx",
            "web/eslint.config.js",
            "web/tool.mjs",
            "scripts/tool.js",
        ] {
            assert_eq!(misplaced(good), None, "{good}");
        }
    }
}
