//! What must hold whatever happens in which order.

use std::collections::VecDeque;

use proptest::prelude::*;
use zettel_doc::engine::{
    Applied, ClientId, Config, DocEngine, Edit, Element, Node, NodePath, OctoEngine, Stored,
    TextRun, Tree, UnseenText,
};

use crate::documents::{client, empty, loaded};
use crate::peers::{Letters, Peer, Random, merge, surviving, unseen};
use crate::plain_text::PlainText as _;

/// A server with a log, and editors that it relays to, each update once it is in the log. What an
/// editor sends arrives in order, though late and sometimes twice.
struct Room {
    random: Random,
    server: OctoEngine,
    log: Vec<Vec<u8>>,
    snapshot: Option<Vec<u8>>,
    peers: Vec<Peer>,
    /// On the way from each editor to the server, with the number of characters that the editor had
    /// deleted by then.
    incoming: Vec<VecDeque<(Vec<u8>, usize)>>,
    /// On the way to each editor.
    outgoing: Vec<Vec<Vec<u8>>>,
    /// The text that the server says died without anybody having decided so.
    unseen: Vec<UnseenText>,
}

impl Room {
    fn new(seed: u64, peers: u64) -> Self {
        Self {
            random: Random::new(seed),
            server: empty(1_000),
            log: Vec::new(),
            snapshot: None,
            peers: (1..=peers).map(Peer::new).collect(),
            incoming: (0..peers).map(|_| VecDeque::new()).collect(),
            outgoing: (0..peers).map(|_| Vec::new()).collect(),
            unseen: Vec::new(),
        }
    }

    /// Stores an update and sends it to every editor.
    fn relay(&mut self, update: Vec<u8>) {
        for queue in &mut self.outgoing {
            queue.push(update.clone());
        }
        self.log.push(update);
    }

    /// What an editor has to send goes on its way. If it waits for a while, it becomes one update
    /// with what comes next.
    fn send(&mut self, peer: usize) {
        let made = self.peers[peer].take();
        let deletions = self.peers[peer].deletions();
        for update in made {
            match self.incoming[peer].back_mut() {
                Some((waiting, count)) if self.random.chance(40) => {
                    *waiting = merge(&[std::mem::take(waiting), update]);
                    *count = deletions;
                }
                Some(_) | None => self.incoming[peer].push_back((update, deletions)),
            }
        }
    }

    fn server_receives(&mut self, peer: usize) {
        let Some((update, deletions)) = self.incoming[peer].pop_front() else {
            return;
        };
        if self.random.chance(10) {
            // It is not confirmed in time, so it is sent again.
            self.incoming[peer].push_front((update.clone(), deletions));
        }
        let from = client(peer as u64 + 1);
        let erased = match self.server.apply_update(&update, from).unwrap() {
            Applied::Unchanged { erased } => erased,
            Applied::Changed {
                cleanup,
                unseen,
                erased,
            } => {
                // Nobody is told that text died unseen which they have deleted themselves.
                let mut letters = unseen.iter().flat_map(|unseen| unseen.text.chars());
                let peer = &self.peers[peer];
                assert!(!letters.any(|letter| peer.has_deleted(letter, deletions)));
                self.unseen.extend(unseen);
                self.relay(update);
                if let Some(cleanup) = cleanup {
                    self.relay(cleanup);
                }
                erased
            }
        };
        for unseen in &mut self.unseen {
            unseen.erase(&erased);
        }
    }

    fn peer_receives(&mut self, peer: usize) {
        if self.outgoing[peer].is_empty() {
            return;
        }
        let next = self.random.below(self.outgoing[peer].len());
        let update = self.outgoing[peer].swap_remove(next);
        self.peers[peer].receive(&update);
        self.send(peer);
    }

    fn step(&mut self, letters: &mut Letters) {
        let peer = self.random.below(self.peers.len());
        match self.random.below(10) {
            0..=2 => {
                self.peers[peer].edit(&mut self.random, letters);
                self.send(peer);
            }
            3..=5 => self.server_receives(peer),
            6..=8 => self.peer_receives(peer),
            _ => self.compact_or_reload(),
        }
    }

    fn compact_or_reload(&mut self) {
        if self.random.chance(50) {
            let snapshot = self.server.encode_snapshot().unwrap();
            self.snapshot = Some(snapshot.into_bytes());
            self.log.clear();
        } else {
            let before = self.server.tree().unwrap();
            self.server = loaded(self.snapshot.as_deref(), &self.log);
            assert_eq!(self.server.tree().unwrap(), before);
        }
    }

    fn settle(&mut self) {
        let is_busy = |room: &Self| {
            room.incoming.iter().any(|queue| !queue.is_empty())
                || room.outgoing.iter().any(|queue| !queue.is_empty())
        };
        while is_busy(self) {
            for peer in 0..self.peers.len() {
                self.server_receives(peer);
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
        prop_assert_eq!(letters(&tree), surviving(&room.peers));
        // Every letter that died without anybody having decided so is reported, once, and what its
        // author or somebody else has deleted later is taken back.
        let lost = room.unseen.iter().flat_map(|unseen| unseen.text.chars());
        let mut lost: Vec<_> = lost.collect();
        lost.sort_unstable();
        prop_assert_eq!(lost, unseen(&room.peers));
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
        let server = ClientId::random();
        let mut engine = OctoEngine::create(server, config.clone()).unwrap();
        // It takes from others whatever it sends itself.
        let mut other = OctoEngine::create(ClientId::random(), config.clone()).unwrap();
        let mut send = |update: Option<Vec<u8>>| {
            update.map(|update| other.apply_update(&update, server).unwrap());
        };
        send(engine.edit(engine.revision(), &Edit::ReplaceAll { nodes: nodes.clone() }).unwrap());
        let mut expected = as_stored(&nodes, &config);
        prop_assert_eq!(&engine.tree().unwrap().children, &expected);

        let (a, b) = (cut.0.index(expected.len() + 1), cut.1.index(expected.len() + 1));
        let range = a.min(b)..a.max(b);
        let replace = Edit::Replace {
            parent: NodePath::ROOT,
            range: range.clone(),
            nodes: new.clone(),
        };
        send(engine.edit(engine.revision(), &replace).unwrap());
        prop_assert_eq!(other.tree().unwrap().children, engine.tree().unwrap().children);
        expected.splice(range, new);
        prop_assert_eq!(&engine.tree().unwrap().children, &as_stored(&expected, &config));

        let snapshot = engine.encode_snapshot().unwrap();
        let stored = Stored { snapshot: Some(snapshot.as_bytes()), log: Vec::new() };
        let copy = OctoEngine::load(ClientId::random(), &stored, config).unwrap();
        prop_assert_eq!(copy.tree().unwrap(), engine.tree().unwrap());
    }
}
