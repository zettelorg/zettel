//! `find-bindgen <file.wasm> <directory>`: writes the JavaScript and the types for the wasm file that
//! `scripts/find/build.sh` compiled, next to a copy of it that they fit.
//!
//! This is the `wasm-bindgen` command as a program of our own. The file and the generator have to be
//! of the same version of wasm-bindgen, and this way `Cargo.lock` holds the only one.

use std::path::PathBuf;

use anyhow::Context as _;
use wasm_bindgen_cli_support::Bindgen;

fn main() -> anyhow::Result<()> {
    let mut arguments = std::env::args_os().skip(1).map(PathBuf::from);
    let mut next = |what: &'static str| arguments.next().context(what);
    let compiled = next("the first argument is the compiled .wasm file")?;
    let directory = next("the second argument is the directory to write to")?;
    Bindgen::new()
        .input_path(compiled)
        .web(true)?
        .out_name("zettel_find")
        .typescript(true)
        .remove_name_section(true)
        .remove_producers_section(true)
        .generate(directory)
}
