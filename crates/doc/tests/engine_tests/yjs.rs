//! This engine on one side and real Yjs with y-tiptap on the other.
//!
//! The tests that always run replay what was recorded: every update that Yjs sent, and every one
//! that this engine sent and Yjs took. The engine has to send the same bytes again, so whatever Yjs
//! made of them when they were recorded still holds. After a change on purpose, record them anew,
//! which needs Node and `pnpm install` in `engine_fixtures/`:
//!
//! ```text
//! cargo nextest run -p zettel-doc --run-ignored only -E 'test(yjs::record)'
//! ```
//!
//! `yjs::live` plays with Yjs directly, with other edits in every run.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::Value as Json;
use zettel_doc::engine::{
    Applied, AttrValue, DocEngine, Edit, MarkValue, Node, NodePath, OctoEngine, TextRun,
};

use crate::crafted::hex;
use crate::documents::{block, client, loaded};
use crate::fixtures::{DIRECTORY, Fixture, tree_json, write};
use crate::peers::Random;

const DUELS: [u64; 4] = [1, 2, 3, 4];
const ROUNDS: usize = 30;

/// The other side.
trait Partner {
    fn edit(&mut self) -> Vec<Vec<u8>>;
    /// Takes an update of the engine and answers with what it tidied up.
    fn receive(&mut self, update: &[u8]) -> Vec<Vec<u8>>;
    fn tree(&mut self) -> Json;
    fn opened(&mut self, snapshot: &[u8]) -> Json;
}

/// Yjs in a process of its own.
struct Live {
    process: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
}

impl Live {
    fn start(seed: u64) -> Self {
        let mut process = Command::new("node")
            .arg("partner.mjs")
            .current_dir(DIRECTORY)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut live = Self {
            to: process.stdin.take().unwrap(),
            from: BufReader::new(process.stdout.take().unwrap()),
            process,
        };
        live.ask(&format!("open 2 {seed}"));
        live
    }

    fn ask(&mut self, command: &str) -> String {
        writeln!(self.to, "{command}").unwrap();
        let mut answer = String::new();
        assert!(self.from.read_line(&mut answer).unwrap() > 0, "{command}");
        answer.trim_end().to_owned()
    }

    fn updates(&mut self, command: &str) -> Vec<Vec<u8>> {
        let answer = self.ask(command);
        answer.split_whitespace().map(hex).collect()
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn digits(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Partner for Live {
    fn edit(&mut self) -> Vec<Vec<u8>> {
        self.updates("edit")
    }

    fn receive(&mut self, update: &[u8]) -> Vec<Vec<u8>> {
        self.updates(&format!("receive {}", digits(update)))
    }

    fn tree(&mut self) -> Json {
        serde_json::from_str(&self.ask("tree")).unwrap()
    }

    fn opened(&mut self, snapshot: &[u8]) -> Json {
        serde_json::from_str(&self.ask(&format!("opened {}", digits(snapshot)))).unwrap()
    }
}

/// Writes down what the other side and the engine say.
struct Recording<P> {
    partner: P,
    records: Vec<(&'static str, Vec<u8>)>,
}

impl<P> Recording<P> {
    fn note(&mut self, answers: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
        let count = u8::try_from(answers.len()).unwrap();
        self.records.push(("answers", vec![count]));
        let updates = answers.iter().cloned();
        self.records.extend(updates.map(|update| ("yjs", update)));
        answers
    }
}

impl<P: Partner> Partner for Recording<P> {
    fn edit(&mut self) -> Vec<Vec<u8>> {
        let updates = self.partner.edit();
        self.note(updates)
    }

    fn receive(&mut self, update: &[u8]) -> Vec<Vec<u8>> {
        self.records.push(("engine", update.to_vec()));
        let updates = self.partner.receive(update);
        self.note(updates)
    }

    fn tree(&mut self) -> Json {
        let tree = self.partner.tree();
        self.records.push(("tree", tree.to_string().into_bytes()));
        tree
    }

    fn opened(&mut self, snapshot: &[u8]) -> Json {
        self.records.push(("snapshot", snapshot.to_vec()));
        let tree = self.partner.opened(snapshot);
        self.records.push(("tree", tree.to_string().into_bytes()));
        tree
    }
}

/// What was written down, in the same order.
struct Recorded(std::vec::IntoIter<(String, Vec<u8>)>);

impl Recorded {
    fn load(name: &str) -> Self {
        Self(Fixture::load(name).records().into_iter())
    }

    fn next(&mut self, expected: &str) -> Vec<u8> {
        let (name, bytes) = self.0.next().unwrap();
        assert_eq!(name, expected);
        bytes
    }

    fn answers(&mut self) -> Vec<Vec<u8>> {
        let count = self.next("answers")[0];
        (0..count).map(|_| self.next("yjs")).collect()
    }
}

impl Partner for Recorded {
    fn edit(&mut self) -> Vec<Vec<u8>> {
        self.answers()
    }

    fn receive(&mut self, update: &[u8]) -> Vec<Vec<u8>> {
        assert_eq!(
            digits(update),
            digits(&self.next("engine")),
            "these are not the bytes that Yjs was tested with"
        );
        self.answers()
    }

    fn tree(&mut self) -> Json {
        serde_json::from_slice(&self.next("tree")).unwrap()
    }

    fn opened(&mut self, snapshot: &[u8]) -> Json {
        // The order of the attributes of a mark is not fixed, so the bytes may differ in that.
        let opened = self.next("snapshot");
        assert_eq!(opened.len(), snapshot.len());
        let [opened, snapshot] = [&opened, snapshot].map(|bytes| loaded(Some(bytes), &[]));
        assert_eq!(opened.tree().unwrap(), snapshot.tree().unwrap());
        self.tree()
    }
}

/// y-octo writes the attributes of a mark in any order, and a recording needs the same bytes each
/// time. So marks with several stay out of what the server writes.
fn keep_simple_marks(nodes: &mut [Node]) {
    for node in nodes {
        match node {
            Node::Element(element) => keep_simple_marks(&mut element.children),
            Node::Text(runs) => {
                let is_simple = |value: &MarkValue| match value {
                    MarkValue::Attributes(attributes) => attributes.len() < 2,
                    MarkValue::Opaque(_) => false,
                };
                for run in runs {
                    run.marks.retain(|_, value| is_simple(value));
                }
            }
            Node::Foreign => {}
        }
    }
}

/// One edit of the server, of any kind.
fn server_edit(engine: &mut OctoEngine, random: &mut Random) -> Option<Vec<u8>> {
    let tree = engine.tree().unwrap();
    let count = tree.children.len();
    let index = random.below(count);
    let nodes: Vec<Node> = vec![block(["", "new", "🔥 é"][random.below(3)]).into()];
    let parent = NodePath::ROOT;
    let edit = match random.below(5) {
        _ if count == 0 => Edit::ReplaceAll { nodes },
        0 | 1 => Edit::Insert {
            parent,
            index,
            nodes,
        },
        2 => Edit::Replace {
            parent,
            range: index..index + 1,
            nodes: vec![],
        },
        3 => Edit::SetAttribute {
            element: [index].into(),
            name: "indent".to_owned(),
            value: AttrValue::from(i32::try_from(random.below(9)).unwrap()),
        },
        _ => {
            // All the content of one block, copied and with a text in front.
            let Node::Element(element) = &tree.children[index] else {
                panic!("only elements are at the top");
            };
            let mut copy = element.clone();
            keep_simple_marks(&mut copy.children);
            if copy.name == "textBlock" {
                copy.children.insert(0, TextRun::new("copy ").into());
            }
            Edit::Replace {
                parent,
                range: index..index + 1,
                nodes: vec![copy.into()],
            }
        }
    };
    engine.edit(tree.revision(), &edit).unwrap()
}

/// Both edit without knowing what the other does, exchange what they have, and must agree.
fn duel(seed: u64, partner: &mut impl Partner) {
    let mut random = Random::new(seed);
    let mut engine = OctoEngine::create(client(1_000), crate::documents::config()).unwrap();
    for round in 0..ROUNDS {
        let mut theirs = Vec::new();
        for _ in 0..=random.below(2) {
            theirs.extend(partner.edit());
        }
        let mut ours: Vec<_> = (0..random.below(3))
            .filter_map(|_| server_edit(&mut engine, &mut random))
            .collect();
        while !(theirs.is_empty() && ours.is_empty()) {
            let mut sent = Vec::new();
            for update in theirs.drain(..) {
                let applied = engine.apply_update(&update, client(2)).unwrap();
                if let Applied::Changed { cleanup, .. } = applied {
                    sent.extend(cleanup);
                }
            }
            for update in ours.drain(..) {
                theirs.extend(partner.receive(&update));
            }
            ours = sent;
        }
        if round % 10 == 9 {
            assert_eq!(tree_json(&engine.tree().unwrap()), partner.tree());
        }
    }
    let snapshot = engine.encode_snapshot().unwrap();
    let opened = partner.opened(snapshot.as_bytes());
    assert_eq!(tree_json(&engine.tree().unwrap()), opened);
}

#[test]
fn yjs_and_the_engine_agree_after_editing_at_the_same_time() {
    for seed in DUELS {
        duel(seed, &mut Recorded::load(&format!("duel-{seed}")));
    }
}

#[test]
#[ignore = "needs Node: records the other side anew"]
fn record() {
    for seed in DUELS {
        let mut recording = Recording {
            partner: Live::start(seed),
            records: Vec::new(),
        };
        duel(seed, &mut recording);
        write(&format!("duel-{seed}"), &recording.records);
    }
}

#[test]
#[ignore = "needs Node: 200 other rounds with real Yjs"]
fn live() {
    let first = u64::from(std::process::id()) * 1_000;
    for seed in first..first + 200 {
        println!("seed {seed}");
        duel(seed, &mut Live::start(seed));
    }
}
