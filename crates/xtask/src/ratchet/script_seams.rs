//! Ways a script could leave the rules `web/` is held to, checked by the complexity ratchet:
//!
//! - a module outside `web/` that `web/` imports: eslint and the strict compiler options never see
//!   it as a file of their own;
//! - a module outside `web/src/` that `web/src/` imports: the UI's lint rules do not apply to it;
//! - the same two through the address of a worker or of any script, `new URL("…", import.meta.url)`;
//! - under `web/src/`, an extension other than `.ts` and `.tsx`: the UI's lint rules do not apply;
//! - a second `eslint.config.*`: eslint uses the one nearest to a file.

use tree_sitter::{Node, Tree};

use super::cognitive::text;
use super::lang::Lang;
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

/// The directory whose rules the script at `path` is held to, if it is in `web/`.
fn home(path: &str) -> Option<&'static str> {
    [UI, WEB].into_iter().find(|dir| path.starts_with(dir))
}

/// Every script the one at `path` loads from outside its [`home`], as `path:line: <what>`. Scripts
/// outside `web/` are not checked. Pure.
pub(crate) fn escapes(path: &str, source: &str, tree: &Tree) -> Vec<String> {
    let mut found = Vec::new();
    if let Some(home) = home(path) {
        visit(tree.root_node(), source, &mut |node, specifier| {
            if leaves(home, path, specifier) {
                let line = node.start_position().row + 1;
                found.push(format!(
                    "{path}:{line}: loads {specifier} from outside {home}"
                ));
            }
        });
    }
    found
}

/// Calls `found` with every module specifier, glob and script address under `node`.
fn visit(node: Node, source: &str, found: &mut impl FnMut(Node, &str)) {
    let arguments = || node.child_by_field_name("arguments");
    match node.kind() {
        "import_statement" | "export_statement" | "import_require_clause" => {
            strings(node.child_by_field_name("source"), source, found);
        }
        "call_expression" if LOADERS.contains(&callee(node, "function", source).as_str()) => {
            strings(arguments(), source, found);
        }
        "new_expression" => match callee(node, "constructor", source).as_str() {
            // Everything in the arguments is covered, a `new URL` among them too.
            "Worker" | "SharedWorker" => return strings(arguments(), source, found),
            // Other files may be read as data.
            "URL" if text(node, source).contains("import.meta.url") => {
                strings(arguments(), source, &mut |at, address| {
                    if Lang::of(without_query(address)) == Some(Lang::Script) {
                        found(at, address);
                    }
                })
            }
            _ => {}
        },
        // `/// <reference path="…" />`
        "comment" if text(node, source).starts_with("/// <reference path=") => {
            strings(Some(node), source, found);
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        visit(child, source, found);
    }
}

/// Calls `found` with everything quoted in the text of `node`.
fn strings(node: Option<Node>, source: &str, found: &mut impl FnMut(Node, &str)) {
    if let Some(node) = node {
        for quoted in text(node, source)
            .split(['"', '\'', '`'])
            .skip(1)
            .step_by(2)
        {
            found(node, quoted);
        }
    }
}

/// What is called or constructed, without type arguments.
fn callee(node: Node, field: &str, source: &str) -> String {
    let name = node
        .child_by_field_name(field)
        .map(|callee| text(callee, source))
        .unwrap_or_default();
    name.split('<').next().unwrap_or_default().to_owned()
}

/// Vite takes instructions after a `?`, as in `./job.ts?worker`.
fn without_query(address: &str) -> &str {
    address.split(['?', '#']).next().unwrap_or(address)
}

fn leaves(home: &str, path: &str, specifier: &str) -> bool {
    let specifier = without_query(specifier.trim_start_matches('!'));
    if specifier.starts_with("file:") {
        return true;
    }
    let target = if let Some(from_web) = specifier.strip_prefix('/') {
        // Vite's form for a path from web/ itself.
        resolve(ESLINT_CONFIG, from_web)
    } else if specifier.starts_with("./") || specifier.starts_with("..") {
        resolve(path, specifier)
    } else {
        return false;
    };
    !target.is_some_and(|target| target.starts_with(home))
}

/// The section listing every escape and misplaced file; empty when there are none.
pub(crate) fn section(problems: Vec<String>) -> Section {
    Section::new(
        "script(s) outside the rules for web/",
        problems,
        "Keep every module the UI loads in web/src/, and everything else web/ uses in web/. Write \
         what is under web/src/ in .ts or .tsx, and keep web/eslint.config.js the only eslint \
         configuration.",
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
            // Into web/, but out of web/src/.
            "import { a } from '../tooling/a';",
            "export { responseBody } from '../tooling/a.ts';",
            "const a = import.meta.glob('/tooling/*.ts');",
            "import Job from '../tooling/a?worker';",
            // Script addresses.
            "new Worker(new URL('../tooling/a.ts', import.meta.url), { type: 'module' });",
            "new Worker(new URL('../tooling/a', import.meta.url));",
            "new SharedWorker('/tooling/a.ts');",
            "const a = new URL('../tooling/a.ts', import.meta.url);",
            "const a = new URL(`../../shared/a.js?url`, import.meta.url);",
        ] {
            let found = found("web/src/a.ts", source);
            assert_eq!(found.len(), 1, "{source}: {found:?}");
            assert!(found[0].starts_with("web/src/a.ts:1: "), "{found:?}");
        }
    }

    #[test]
    fn what_stays_inside_and_what_is_no_script_is_fine() {
        let source = "import a from 'react';\nimport b from './b';\nimport c from '../../src/c';\n\
                      import d from '/src/d.ts?worker';\nimport.meta.glob('./generated/*.ts');\n\
                      new Worker(new URL('./job.ts', import.meta.url), { type: 'module' });\n\
                      const e = '../../../admin';\nnew URL('../../../logo.svg', import.meta.url);\n\
                      new URL('/api/x.js', 'https://example.org/../..');";
        let found_in_ui = found("web/src/api/a.ts", source);
        assert_eq!(found_in_ui, Vec::<String>::new());
        let tooling = "import '../src/api/client';\nnew URL('../../api/openapi.json', import.meta.url);\n\
                       new URL('..', import.meta.url);";
        assert_eq!(found("web/tooling/a.ts", tooling), Vec::<String>::new());
        assert_eq!(found("web/tooling/a.ts", "import '../../b';").len(), 1);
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
