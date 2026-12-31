use uuid::Uuid;
use zettel_api::{BlockContent, BlockId, Inline, UserId};

use super::*;
use crate::blocks::{read, replace, seed};
use crate::engine::{ClientId, DocEngine as _, OctoEngine, Stored};
use crate::schema::engine_config;

fn user(n: u128) -> UserId {
    UserId(Uuid::from_u128(n))
}

fn id(name: &str) -> BlockId {
    BlockId::try_from(name.to_owned()).unwrap()
}

fn mention(name: Option<&str>, n: u128) -> Inline {
    Inline::Mention {
        id: name.map(id),
        user_id: user(n),
    }
}

fn text(text: &str) -> Inline {
    Inline::Text {
        text: text.to_owned(),
        marks: Vec::new(),
    }
}

fn line(text: Vec<Inline>) -> Block {
    Block::new(BlockContent::Paragraph { text })
}

/// What a page has after a program has made `wanted` of it.
fn rewritten(have: &[Block], wanted: &[Block]) -> Vec<(BlockId, UserId)> {
    let snapshot = seed(have).unwrap();
    let stored = Stored {
        snapshot: Some(snapshot.as_bytes()),
        log: Vec::new(),
    };
    let mut page = OctoEngine::load(ClientId::random(), &stored, engine_config()).unwrap();
    for edit in replace(&page.tree().unwrap(), wanted).unwrap() {
        page.edit(page.revision(), &edit).unwrap();
    }
    let there = mentioned(&read(&page.tree().unwrap()));
    there.into_iter().map(|it| (it.id, it.user)).collect()
}

#[test]
fn each_id_is_there_once_and_what_has_none_is_left_out() {
    let blocks = [
        line(vec![mention(Some("a"), 1), text(" and "), mention(None, 2)]),
        line(vec![mention(Some("b"), 1), mention(Some("a"), 3)]),
    ];
    let expected = [("a", 1), ("b", 1)].map(|(name, n)| Mentioned {
        id: id(name),
        user: user(n),
    });
    assert_eq!(mentioned(&blocks), expected);
}

/// **A mention that a program moves is the same one**: into another line, behind other words, or out of a block that
/// goes. Whoever it names was told of it.
#[test]
fn a_mention_that_a_program_moves_keeps_its_id() {
    let have = [
        line(vec![text("Ask "), mention(Some("a"), 1)]),
        line(vec![text("Something else entirely")]),
    ];
    let moved = [
        line(vec![text("Nothing here")]),
        line(vec![
            text("Something "),
            text("else, and "),
            mention(None, 1),
            text(" knows it"),
        ]),
    ];
    assert_eq!(rewritten(&have, &moved), [(id("a"), user(1))]);
}

/// Only the same person's, and each once: the second mention is a new one.
#[test]
fn a_mention_of_somebody_else_or_one_more_is_new() {
    let have = [line(vec![text("Ask "), mention(Some("a"), 1)])];
    let other = rewritten(&have, &[line(vec![text("Ask "), mention(None, 2)])]);
    assert!(matches!(&other[..], [(new, who)] if *new != id("a") && *who == user(2)));
    let twice = [
        line(vec![text("Ask "), mention(None, 1)]),
        line(vec![mention(None, 1)]),
    ];
    let twice = rewritten(&have, &twice);
    assert_eq!(twice.len(), 2);
    assert_eq!(twice.iter().filter(|(it, _)| *it == id("a")).count(), 1);
}
