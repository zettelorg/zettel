//! A room with a made-up database and made-up browsers around it.

pub(crate) mod db;
pub(crate) mod editor;
pub(crate) mod fragile;
pub(crate) mod rig;

use uuid::Uuid;
use zettel_api::{DisplayName, PresentPerson, UserId};
use zettel_collab::{Policy, Settings, StoredBody, StoredUpdate};
use zettel_doc::engine::{
    ClientId, Config, DocEngine, Element, MessageLimits, Node, OctoEngine, Stored, Tree,
};

pub(crate) fn config() -> Config {
    Config::new(["textBlock", "codeBlock", "tableCell", "tableHeader"]).with_marks_in([
        "textBlock",
        "tableCell",
        "tableHeader",
    ])
}

pub(crate) fn settings(policy: Policy) -> Settings {
    Settings {
        policy,
        document: config(),
        messages: MessageLimits::default(),
    }
}

pub(crate) fn load(content: &StoredBody) -> OctoEngine {
    let stored = Stored {
        snapshot: content.snapshot.as_deref(),
        log: content.log.iter().map(StoredUpdate::as_bytes).collect(),
    };
    OctoEngine::load(ClientId::random(), &stored, config()).unwrap()
}

pub(crate) fn client(id: u64) -> ClientId {
    ClientId::new(id).unwrap()
}

pub(crate) fn account(number: u128) -> UserId {
    UserId(Uuid::from_u128(number))
}

pub(crate) fn person(number: u128) -> PresentPerson {
    let name = DisplayName::try_from(format!("Person {number}")).unwrap();
    PresentPerson::new(account(number), name)
}

/// The text of each block, from the top.
pub(crate) fn lines(tree: &Tree) -> Vec<String> {
    let text = |element: &Element| {
        let runs = element.children.iter().map(|node| match node {
            Node::Text(runs) => runs.iter().map(|run| run.text.as_str()).collect(),
            Node::Element(_) | Node::Foreign => String::new(),
        });
        runs.collect()
    };
    let blocks = tree.children.iter().map(|node| match node {
        Node::Element(element) => text(element),
        Node::Text(_) | Node::Foreign => panic!("a block"),
    });
    blocks.collect()
}
