//! Ways a script could leave the rules `web/` and `desktop/` are held to, checked by the complexity
//! ratchet:
//!
//! - a module outside `web/` that `web/` imports: eslint and the strict compiler options never see
//!   it as a file of their own;
//! - a module outside `web/src/` that `web/src/` imports: the UI's lint rules do not apply to it;
//! - the same two for `desktop/` and `desktop/src/`, whose lint rules are what keeps the app from
//!   the network and from other programs. What both packages share is in `web/`, by name ([`SHARED`]);
//! - the same through the address of a worker or of any script, `new URL("…", import.meta.url)`;
//! - under `web/src/`, an extension other than `.ts` and `.tsx`: the UI's lint rules do not apply;
//! - an `eslint.config.*` beside the one of each package: eslint uses the one nearest to a file.

use tree_sitter::{Node, Tree};

use super::cognitive::text;
use super::lang::Lang;
use super::seams::resolve;
use crate::repo;
use crate::report::Section;

const WEB: &str = "web/";
const UI: &str = "web/src/";
const DESKTOP: &str = "desktop/";
const APP: &str = "desktop/src/";
const ESLINT_CONFIG: &str = "web/eslint.config.js";
/// The one eslint configuration of each package.
const ESLINT_CONFIGS: &[&str] = &[ESLINT_CONFIG, "desktop/eslint.config.js"];
/// What `desktop/` takes from `web/`: the rules of eslint that both are held to. It is a file of `web/`,
/// so the rules of `web/` see it, and it imports nothing.
const SHARED: &[&str] = &["web/eslint.base.js"];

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
    if name.starts_with("eslint.config.") && !ESLINT_CONFIGS.contains(&path) {
        return Some(format!("{path}: a second eslint configuration"));
    }
    let typed = matches!(repo::extension(path).as_deref(), Some("ts" | "tsx"));
    (path.starts_with(UI) && !typed).then(|| format!("{path}: not a .ts or .tsx file"))
}

/// The directory whose rules the script at `path` is held to, if it is in `web/` or `desktop/`.
fn home(path: &str) -> Option<&'static str> {
    [UI, WEB, APP, DESKTOP]
        .into_iter()
        .find(|dir| path.starts_with(dir))
}

/// Every script the one at `path` loads from outside its [`home`], as `path:line: <what>`. Scripts
/// outside `web/` and `desktop/` are not checked. Pure.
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
    let target = if let Some(from_root) = specifier.strip_prefix('/') {
        if !home.starts_with(WEB) {
            // Nothing but Vite reads this as anything else than a path of the machine.
            return true;
        }
        // Vite's form for a path from web/ itself.
        resolve(ESLINT_CONFIG, from_root)
    } else if specifier.starts_with("./") || specifier.starts_with("..") {
        resolve(path, specifier)
    } else {
        return false;
    };
    !target.is_some_and(|target| {
        target.starts_with(home) || (home == DESKTOP && SHARED.contains(&target.as_str()))
    })
}

/// The section listing every escape and misplaced file; empty when there are none.
pub(crate) fn section(problems: Vec<String>) -> Section {
    Section::new(
        "script(s) outside the rules for web/ or desktop/",
        problems,
        "Keep every module the UI loads in web/src/, and everything else web/ uses in web/; every \
         module of the desktop app in desktop/src/, and everything else desktop/ uses in desktop/. \
         Write what is under web/src/ in .ts or .tsx, and keep one eslint configuration for each \
         of the two.",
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
    fn the_desktop_app_keeps_to_its_own_folders() {
        // The app itself loads nothing from outside desktop/src/, where its rules about the network are.
        for source in [
            "import { run } from '../../scripts/steps.ts';",
            "import { standIn } from '../../e2e/support/stand-in.ts';",
            "import { request } from '../../../web/src/api/request.ts';",
            "const a = await import('../../tooling/lint.ts');",
            "import a from '/opt/a.js';",
            "import { strictRules } from '../../../web/eslint.base.js';",
        ] {
            let found = found("desktop/src/main/a.ts", source);
            assert_eq!(found.len(), 1, "{source}: {found:?}");
        }
        let inside = "import { app } from 'electron';\nimport { a } from '../shared/a.ts';\n\
                      import { b } from './b.ts';";
        assert_eq!(found("desktop/src/main/a.ts", inside), Vec::<String>::new());

        // The rest of the package may use the app, and the one file that it shares with web/.
        let around = "import { NONE } from '../src/main/store.ts';\n\
                      import { strictRules } from '../../web/eslint.base.js';\n\
                      new URL('../../web/package.json', import.meta.url);";
        assert_eq!(found("desktop/tooling/a.ts", around), Vec::<String>::new());
        let config = "import { strictRules } from '../web/eslint.base.js';";
        assert_eq!(
            found("desktop/eslint.config.js", config),
            Vec::<String>::new()
        );
        for source in [
            "import config from '../../web/eslint.config.js';",
            "import { made } from '../../web/scripts/icons/files.ts';",
            "import { a } from '../../crates/a.ts';",
        ] {
            assert_eq!(found("desktop/scripts/a.ts", source).len(), 1, "{source}");
        }
        // And web/ takes nothing from the desktop app.
        assert_eq!(
            found(
                "web/scripts/a.ts",
                "import '../../desktop/scripts/steps.ts';"
            )
            .len(),
            1
        );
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
            "desktop/src/eslint.config.js",
            "desktop/eslint.config.mjs",
            "eslint.config.mjs",
        ] {
            assert!(misplaced(bad).is_some(), "{bad}");
        }
        for good in [
            "web/src/a.ts",
            "web/src/a.test.tsx",
            "web/eslint.config.js",
            "desktop/eslint.config.js",
            "desktop/src/main/main.ts",
            "web/tool.mjs",
            "scripts/tool.js",
        ] {
            assert_eq!(misplaced(good), None, "{good}");
        }
    }
}
