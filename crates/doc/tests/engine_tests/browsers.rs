//! Documents that real Yjs and y-tiptap wrote.

use zettel_doc::engine::{Anchor, Applied, DocEngine, Edit, Mark, MarkName, TextRange};

use crate::documents::{apply, empty, loaded};
use crate::fixtures::{Fixture, tree_json};
use crate::peers::Random;

const SESSIONS: [&str; 6] = [
    "session-1",
    "session-2",
    "session-3",
    "session-4",
    "session-5",
    "session-6",
];

#[test]
fn a_document_of_every_node_reads_as_the_browser_has_it() {
    for name in ["every-node", "two-texts"] {
        let fixture = Fixture::load(name);
        let mut engine = empty(1_000);
        for update in fixture.all("update") {
            assert!(matches!(
                apply(&mut engine, update),
                Applied::Changed { .. }
            ));
        }
        assert_eq!(tree_json(&engine.tree().unwrap()), fixture.tree(), "{name}");
    }
}

#[test]
fn concurrent_sessions_end_as_in_the_browser() {
    for name in SESSIONS {
        let fixture = Fixture::load(name);
        let mut engine = empty(1_000);
        for update in fixture.all("update") {
            assert!(!matches!(apply(&mut engine, update), Applied::Held { .. }));
        }
        assert_eq!(tree_json(&engine.tree().unwrap()), fixture.tree(), "{name}");
        assert_eq!(
            engine.state_vector().unwrap(),
            fixture.one("state-vector"),
            "{name}"
        );
    }
}

#[test]
fn updates_in_any_order_and_twice_end_the_same() {
    let mut was_held = false;
    for (seed, name) in (1..).zip(SESSIONS) {
        let fixture = Fixture::load(name);
        for round in 0..4 {
            let mut random = Random::new(seed * 100 + round);
            let mut updates = fixture.all("update");
            let again: Vec<_> = updates.iter().copied().step_by(5).collect();
            updates.extend(again);
            random.shuffle(&mut updates);

            let mut engine = empty(1_000);
            for update in updates {
                was_held |= matches!(apply(&mut engine, update), Applied::Held { .. });
            }
            assert_eq!(engine.held().updates, 0);
            assert_eq!(tree_json(&engine.tree().unwrap()), fixture.tree(), "{name}");
        }
    }
    assert!(was_held);
}

#[test]
fn a_snapshot_and_the_log_after_it_load_as_the_document() {
    for name in SESSIONS {
        let fixture = Fixture::load(name);
        let log: Vec<_> = fixture
            .all("update")
            .into_iter()
            .map(<[u8]>::to_vec)
            .collect();
        for cut in [0, 1, log.len() / 3, log.len() / 2, log.len()] {
            let (compacted, rest) = log.split_at(cut);
            let snapshot = loaded(None, compacted).encode_snapshot().unwrap();
            let engine = loaded(Some(snapshot.as_bytes()), rest);
            assert_eq!(tree_json(&engine.tree().unwrap()), fixture.tree(), "{name}");
            assert_eq!(engine.state_vector().unwrap(), fixture.one("state-vector"));
        }
    }
}

#[test]
fn overlapping_marks_have_the_names_y_tiptap_gives_them() {
    let fixture = Fixture::load("mark-names");
    let threads = fixture.texts("thread");
    assert!(!threads.is_empty());
    for (thread, name) in threads.into_iter().zip(fixture.texts("name")) {
        let ours = MarkName::overlapping("comment", &[("threadId", Some(thread))]);
        assert_eq!(ours.as_str(), name);
        assert_eq!(ours.mark_type(), "comment");
    }
}

/// The text under a mark, with `|` between the texts it covers.
fn marked(engine: &impl DocEngine, name: &MarkName) -> String {
    fn collect(nodes: &[zettel_doc::engine::Node], name: &MarkName, texts: &mut Vec<String>) {
        use zettel_doc::engine::Node;
        for node in nodes {
            match node {
                Node::Element(element) => collect(&element.children, name, texts),
                Node::Text(runs) => {
                    let runs = runs.iter().filter(|run| run.marks.contains_key(name));
                    texts.push(runs.map(|run| run.text.as_str()).collect());
                }
                Node::Foreign => {}
            }
        }
    }
    let mut texts = Vec::new();
    collect(&engine.tree().unwrap().children, name, &mut texts);
    texts.retain(|text| !text.is_empty());
    texts.join("|")
}

#[test]
fn a_mark_covers_the_text_selected_in_the_browser() {
    let fixture = Fixture::load("anchors");
    let ranges = fixture.all("start").into_iter().zip(fixture.all("end"));
    let ranges: Vec<_> = ranges
        .map(|(start, end)| TextRange {
            start: Anchor::decode(start).unwrap(),
            end: Anchor::decode(end).unwrap(),
        })
        .collect();
    // Before and after the browser has inserted a block and text in front of the selections.
    let later = fixture.all("later");
    for (later, texts) in [(&[][..], "text"), (&later, "later-text")] {
        for (range, text) in ranges.iter().zip(fixture.texts(texts)) {
            let mut engine = empty(1_000);
            for update in fixture.all("update").iter().chain(later) {
                let _ = apply(&mut engine, update);
            }
            let mark = Mark::overlapping("comment", &[("threadId", Some("t"))]);
            let name = mark.name.clone();
            let add = Edit::AddMark {
                range: range.clone(),
                mark,
            };
            let without_breaks = |text: &str| text.replace('|', "");
            if text.is_empty() {
                assert!(engine.edit(&add).is_err());
                continue;
            }
            let before = engine.tree().unwrap();
            assert!(engine.edit(&add).unwrap().is_some());
            assert_eq!(
                without_breaks(&marked(&engine, &name)),
                without_breaks(text)
            );

            let remove = Edit::RemoveMark {
                range: range.clone(),
                name,
            };
            assert!(engine.edit(&remove).unwrap().is_some());
            assert_eq!(engine.tree().unwrap(), before);
        }
    }
}
