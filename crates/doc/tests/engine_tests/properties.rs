//! What must hold whatever happens in which order.

use proptest::prelude::*;
use zettel_doc::engine::{
    Applied, ClientId, Config, DocEngine, Edit, Element, Node, NodePath, OctoEngine, SnapshotError,
    Stored, TextRun, Tree,
};

use crate::documents::{empty, loaded};
use crate::peers::{Letters, Peer, Random, surviving};

/// A server with a log, and editors that it relays to. Whatever is sent may arrive late, out of
/// order and twice.
struct Room {
    random: Random,
    server: OctoEngine,
    log: Vec<Vec<u8>>,
    snapshot: Option<Vec<u8>>,
    peers: Vec<Peer>,
    /// On the way to the server.
    incoming: Vec<Vec<u8>>,
    /// On the way to each editor.
    outgoing: Vec<Vec<Vec<u8>>>,
}

impl Room {
    fn new(seed: u64, peers: u64) -> Self {
        Self {
            random: Random::new(seed),
            server: empty(1_000),
            log: Vec::new(),
            snapshot: None,
            peers: (1..=peers).map(Peer::new).collect(),
            incoming: Vec::new(),
            outgoing: (0..peers).map(|_| Vec::new()).collect(),
        }
    }

    /// Stores an update and sends it to every editor.
    fn relay(&mut self, update: &[u8]) {
        self.log.push(update.to_vec());
        for queue in &mut self.outgoing {
            queue.push(update.to_vec());
        }
    }

    fn server_receives(&mut self) {
        if self.incoming.is_empty() {
            return;
        }
        let next = self.random.below(self.incoming.len());
        let update = if self.random.chance(10) {
            self.incoming[next].clone()
        } else {
            self.incoming.swap_remove(next)
        };
        match self.server.apply_update(&update).unwrap() {
            Applied::Unchanged => {}
            Applied::Changed { cleanup } | Applied::Held { cleanup } => {
                self.relay(&update);
                if let Some(cleanup) = cleanup {
                    self.relay(&cleanup);
                }
            }
        }
    }

    fn peer_receives(&mut self, peer: usize) {
        if self.outgoing[peer].is_empty() {
            return;
        }
        let next = self.random.below(self.outgoing[peer].len());
        let update = self.outgoing[peer].swap_remove(next);
        self.peers[peer].receive(&update);
        self.incoming.extend(self.peers[peer].take());
    }

    fn step(&mut self, letters: &mut Letters) {
        let peer = self.random.below(self.peers.len());
        match self.random.below(10) {
            0..=2 => {
                self.peers[peer].edit(&mut self.random, letters);
                self.incoming.extend(self.peers[peer].take());
            }
            3..=5 => self.server_receives(),
            6..=8 => self.peer_receives(peer),
            _ => self.compact_or_reload(),
        }
    }

    fn compact_or_reload(&mut self) {
        if self.random.chance(50) {
            match self.server.encode_snapshot() {
                Ok(snapshot) => {
                    self.snapshot = Some(snapshot.into_bytes());
                    self.log.clear();
                }
                Err(SnapshotError::UpdatesHeld(_)) => {}
                Err(error) => panic!("{error}"),
            }
        } else {
            let before = self.server.tree().unwrap();
            let held = self.server.held();
            self.server = loaded(self.snapshot.as_deref(), &self.log);
            assert_eq!(self.server.tree().unwrap(), before);
            assert_eq!(self.server.held(), held);
        }
    }

    fn settle(&mut self) {
        while !self.incoming.is_empty() || self.outgoing.iter().any(|queue| !queue.is_empty()) {
            self.server_receives();
            for peer in 0..self.peers.len() {
                self.peer_receives(peer);
            }
        }
    }
}

fn letters(tree: &Tree) -> Vec<char> {
    let text = tree.plain_text();
    let mut letters: Vec<_> = text.chars().filter(|letter| *letter != '\n').collect();
    letters.sort_unstable();
    letters
}

fn a_node() -> impl Strategy<Value = Node> {
    let text = prop::collection::vec("[a-c🔥 ]{0,4}", 0..3)
        .prop_map(|texts| Node::Text(texts.iter().map(|text| TextRun::new(text)).collect()));
    let leaf = prop_oneof![
        text,
        ("[a-z]{1,4}", any::<bool>(), any::<i32>(), "\\PC{0,5}").prop_map(
            |(name, flag, number, text)| {
                Element::new(&name)
                    .with_attribute("flag", flag)
                    .with_attribute("number", number)
                    .with_attribute("text", text)
                    .into()
            }
        ),
    ];
    leaf.prop_recursive(4, 24, 4, |inner| {
        let name = prop_oneof!["textBlock", "table"];
        (name, prop::collection::vec(inner, 0..4)).prop_map(|(name, children)| {
            Element {
                children,
                ..Element::new(&name)
            }
            .into()
        })
    })
}

/// `nodes` as they must read once they are in a document.
fn as_stored(nodes: &[Node], config: &Config) -> Vec<Node> {
    let mut stored: Vec<Node> = Vec::new();
    for node in nodes {
        match node {
            Node::Element(element) => {
                let mut element = element.clone();
                element.children = as_stored(&element.children, config);
                let has_text = element.children.iter().any(|c| matches!(c, Node::Text(_)));
                if config.text_holders.contains(&element.name) && !has_text {
                    element.children.push(Node::Text(Vec::new()));
                }
                stored.push(element.into());
            }
            Node::Text(runs) => {
                let text: String = runs.iter().map(|run| run.text.as_str()).collect();
                if !matches!(stored.last(), Some(Node::Text(_))) {
                    stored.push(Node::Text(Vec::new()));
                }
                let Some(Node::Text(runs)) = stored.last_mut() else {
                    panic!("a text was just added");
                };
                match runs.last_mut() {
                    _ if text.is_empty() => {}
                    Some(run) => run.text.push_str(&text),
                    None => runs.push(TextRun::new(&text)),
                }
            }
            Node::Foreign => panic!("not made here"),
        }
    }
    stored
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// Everyone ends with the same document, and in it every character that was not deleted.
    #[test]
    fn editors_and_server_converge_and_lose_nothing(
        seed in any::<u64>(),
        peers in 2..=4_u64,
        steps in 20..220_usize,
    ) {
        let mut room = Room::new(seed, peers);
        let mut typed = Letters::default();
        for _ in 0..steps {
            room.step(&mut typed);
        }
        room.settle();

        let tree = room.server.tree().unwrap();
        prop_assert_eq!(room.server.held().updates, 0);
        prop_assert_eq!(letters(&tree), surviving(&room.peers));
        for peer in &room.peers {
            let copy = loaded(Some(&peer.everything()), &[]);
            prop_assert_eq!(&copy.tree().unwrap(), &tree);
            prop_assert_eq!(copy.state_vector().unwrap(), room.server.state_vector().unwrap());
        }
        let snapshot = room.server.encode_snapshot().unwrap();
        prop_assert_eq!(loaded(Some(snapshot.as_bytes()), &[]).tree().unwrap(), tree);
    }

    /// Whatever is inserted reads back, and any part of it can be replaced.
    #[test]
    fn content_survives_a_round_trip(
        nodes in prop::collection::vec(a_node(), 1..5),
        new in prop::collection::vec(a_node(), 0..3),
        cut in any::<(prop::sample::Index, prop::sample::Index)>(),
    ) {
        let config = Config::new(["textBlock"]);
        let mut engine = OctoEngine::create(ClientId::random(), config.clone()).unwrap();
        engine.edit(&Edit::ReplaceAll { nodes: nodes.clone() }).unwrap();
        let mut expected = as_stored(&nodes, &config);
        prop_assert_eq!(&engine.tree().unwrap().children, &expected);

        let (a, b) = (cut.0.index(expected.len() + 1), cut.1.index(expected.len() + 1));
        let range = a.min(b)..a.max(b);
        let replace = Edit::Replace {
            parent: NodePath::ROOT,
            range: range.clone(),
            nodes: new.clone(),
        };
        engine.edit(&replace).unwrap();
        expected.splice(range, new);
        prop_assert_eq!(&engine.tree().unwrap().children, &as_stored(&expected, &config));

        let snapshot = engine.encode_snapshot().unwrap();
        let stored = Stored { snapshot: Some(snapshot.as_bytes()), log: Vec::new() };
        let copy = OctoEngine::load(ClientId::random(), &stored, config).unwrap();
        prop_assert_eq!(copy.tree().unwrap(), engine.tree().unwrap());
    }
}
