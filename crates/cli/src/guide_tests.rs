//! The guide for people, `docs/ztl.md`, and what `docs/configuration.md` has for admins: every command in them has to
//! be right.

use crate::body::Draft;
use crate::exit::Exit;
use crate::{document, tree};

const GUIDE: &str = include_str!("../../../docs/ztl.md");
const CONFIGURATION: &str = include_str!("../../../docs/configuration.md");
const ID: &str = "0192f3a4-5b6c-7d8e-9f00-112233445566";

/// The lines in blocks of shell that run `ztl`, without what the shell does with them.
fn commands(guide: &str) -> Vec<String> {
    let blocks = guide.split("```").skip(1).step_by(2);
    let lines = blocks.flat_map(|block| block.strip_prefix("sh").unwrap_or_default().lines());
    let lines = lines.filter(|line| !line.trim_start().starts_with('#'));
    let ours = lines.filter_map(|line| Some(&line[line.find("ztl ")?..]));
    let ends = [" | ", " > ", " #"];
    ours.map(|line| {
        let end = ends.iter().filter_map(|end| line.find(end)).min();
        line[..end.unwrap_or(line.len())].trim().to_owned()
    })
    .collect()
}

/// The words of a line as a shell reads them, with an id wherever one belongs.
fn words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    for (at, part) in line.split('"').enumerate() {
        if at % 2 == 1 {
            words.push(part.to_owned());
        } else {
            words.extend(part.split_whitespace().map(|word| {
                if word.starts_with('<') {
                    ID.to_owned()
                } else {
                    word.to_owned()
                }
            }));
        }
    }
    words
}

#[test]
fn every_command_in_the_guide_is_right() {
    let catalog = document::catalog().unwrap();
    let (guide, configuration) = (commands(GUIDE), commands(CONFIGURATION));
    assert!(guide.len() >= 15, "{guide:?}");
    assert!(configuration.len() >= 5, "{configuration:?}");
    for line in guide.into_iter().chain(configuration) {
        let matches = tree::command(&catalog).try_get_matches_from(words(&line));
        let matches = matches.unwrap_or_else(|error| panic!("{line}: {error}"));
        if let Some((group, inner)) = matches.subcommand()
            && let Some((verb, inner)) = inner.subcommand()
        {
            let mut operations = catalog.operations().iter();
            let operation = operations.find(|it| it.group.as_str() == group && it.verb == verb);
            let draft = Draft::new(&catalog, operation.unwrap(), inner);
            assert!(draft.is_ok(), "{line}: {draft:?}");
        }
    }
}

#[test]
fn the_guide_explains_every_exit_code() {
    for exit in [
        Exit::Done,
        Exit::Other,
        Exit::Usage,
        Exit::SignedOut,
        Exit::Forbidden,
        Exit::NotThere,
        Exit::Clash,
        Exit::TooFast,
        Exit::NoAnswer,
        Exit::TooOld,
    ] {
        let row = format!("\n| {} ", exit.code());
        assert!(GUIDE.contains(&row), "{exit:?}");
    }
}
