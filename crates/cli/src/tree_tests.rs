use clap::Arg;
use zettel_ops::{Answer, Body};

use super::*;
use crate::by_hand::{INSTEAD, Instead};
use crate::document;

/// Every command, so that a name that changes is seen in a review.
const COMMANDS: &str = include_str!("../tests/commands.txt");

fn catalog() -> Catalog {
    document::catalog().unwrap()
}

#[test]
fn the_tree_is_sound() {
    command(&catalog()).debug_assert();
}

#[test]
fn every_operation_has_a_command() {
    let catalog = catalog();
    let tree = command(&catalog);
    for operation in catalog.operations() {
        let id = operation.id.as_str();
        let group = tree.find_subcommand(operation.group.as_str());
        let found = group.and_then(|group| group.find_subcommand(&operation.verb));
        let instead = INSTEAD.iter().find(|(other, _)| *other == id);
        if !operation.is_built {
            // Nobody is offered what answers `internal`.
            assert!(found.is_none(), "{id} is not built, and has a command");
            continue;
        }
        match (found, instead) {
            (Some(_), None) => {}
            (Some(_), Some(_)) => panic!("{id} has a command, so it does not belong in INSTEAD"),
            (None, Some((_, Instead::Command(name)))) => {
                assert!(tree.find_subcommand(name).is_some(), "there is no {name}");
            }
            (None, Some((_, Instead::Nothing | Instead::Browser))) => {}
            (None, None) => assert_eq!(operation.answer, Answer::Redirect, "{id} has no command"),
        }
    }
    for (id, _) in INSTEAD {
        assert!(
            catalog.find(id).is_some(),
            "{id} in INSTEAD is no operation"
        );
    }
}

/// A script that uses it goes on, and whoever looks for a command is told to take another one.
#[test]
fn a_command_of_a_route_that_goes_says_so() {
    let mut document: serde_json::Value = serde_json::from_str(document::DOCUMENT).unwrap();
    document["paths"]["/api/workspaces/{workspace_id}/tags"]["post"]["deprecated"] = true.into();
    let catalog = Catalog::read(&serde_json::from_value(document).unwrap()).unwrap();
    let tree = command(&catalog);
    let tags = tree.find_subcommand("tags").unwrap();
    for (verb, is_old) in [("create", true), ("delete", false)] {
        let command = tags.find_subcommand(verb).unwrap();
        for said in [command.get_about(), command.get_long_about()] {
            let said = said.unwrap().to_string();
            assert_eq!(said.starts_with("Deprecated"), is_old, "{said}");
        }
    }
}

#[test]
fn the_commands_are_the_ones_that_were_reviewed() {
    let catalog = catalog();
    let ordinary = catalog.operations().iter().filter(|it| is_ordinary(it));
    let mut lines: Vec<String> = ordinary.map(|it| usage(catalog.schemas(), it)).collect();
    lines.sort_unstable();
    let found = lines.join("\n") + "\n";
    if found != COMMANDS {
        let path = std::env::temp_dir().join(format!("commands-{}.txt", std::process::id()));
        std::fs::write(&path, &found).unwrap();
        let path = path.display();
        panic!(
            "compare {path} with crates/cli/tests/commands.txt, and copy it there if it is right"
        );
    }
}

#[test]
fn no_flag_of_a_route_is_one_of_ours() {
    let ours = [
        "profile",
        "server",
        "workspace",
        "output",
        "body",
        "yes",
        "all",
        "help",
        "version",
    ];
    let catalog = catalog();
    let lists = Lists::new(&catalog);
    for operation in catalog.operations() {
        for argument in arguments(catalog.schemas(), &lists, operation) {
            let name = argument.get_long().unwrap_or_default();
            assert!(!ours.contains(&name), "{}: --{name}", operation.id);
        }
    }
}

#[test]
fn only_what_cannot_be_taken_back_asks_first() {
    let catalog = catalog();
    let tree = command(&catalog);
    let has_yes = |group: &str, verb: &str| {
        let found = tree
            .find_subcommand(group)
            .and_then(|it| it.find_subcommand(verb))
            .unwrap();
        found.get_arguments().map(Arg::get_id).any(|id| id == YES)
    };
    for (group, verb) in [
        ("spaces", "delete"),
        ("groups", "delete"),
        ("groups", "add-member"),
        ("sharing", "restrict-page"),
        ("tokens", "create"),
    ] {
        assert!(has_yes(group, verb), "{group} {verb}");
    }
    for (group, verb) in [("pages", "trash"), ("groups", "create"), ("groups", "list")] {
        assert!(!has_yes(group, verb), "{group} {verb}");
    }
}

/// These, and no route that somebody adds without knowing of it.
#[test]
fn what_can_change_who_sees_a_page_asks_about_that() {
    let catalog = catalog();
    let asking = catalog.operations().iter();
    let asking = asking.filter(|it| asks(catalog.schemas(), it) == Asks::AboutReaders);
    let asking: Vec<_> = asking.map(|it| it.id.as_str()).collect();
    assert_eq!(
        asking,
        ["move_pages", "restore_pages", "move_page", "restore_page"]
    );
    let mut tree = command(&catalog);
    let pages = tree.find_subcommand_mut("pages").unwrap();
    for verb in ["move", "move-several", "restore", "restore-several"] {
        let help = pages.find_subcommand_mut(verb).unwrap().render_long_help();
        let help = help.to_string();
        assert!(help.contains("Left out, you are asked"), "{help}");
        assert!(help.contains("--yes"), "{help}");
    }
}

#[test]
fn a_secret_is_never_an_argument() {
    let catalog = catalog();
    for operation in catalog.operations() {
        let Body::Json(schema) = &operation.body else {
            continue;
        };
        let lists = catalog.schemas().reachable(schema);
        let has_secret = lists
            .iter()
            .any(|it| matches!(catalog.schemas().kind(it), zettel_ops::Kind::Secret));
        let usage = usage(catalog.schemas(), operation);
        assert_eq!(has_secret, usage.contains("-file <FILE>"), "{usage}");
        for word in ["--password ", "--token ", "--new ", "--current "] {
            assert!(!usage.contains(word), "{usage}");
        }
    }
}
