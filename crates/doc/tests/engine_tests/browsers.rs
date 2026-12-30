//! Documents that real Yjs and y-tiptap wrote.

use zettel_doc::blocks::COMMENT_RANGE;
use zettel_doc::engine::{
    Anchor, ApplyError, DocEngine, Edit, Mark, MarkName, Node, RangeLimit, Refusal, TextRange,
};

use crate::documents::{apply, empty, is_unchanged, loaded, writer};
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
        let log: Vec<_> = fixture
            .all("update")
            .into_iter()
            .map(<[u8]>::to_vec)
            .collect();
        let engine = loaded(None, &log);
        assert_eq!(tree_json(&engine.tree().unwrap()), fixture.tree(), "{name}");
    }
}

#[test]
fn concurrent_sessions_end_as_in_the_browser() {
    for name in SESSIONS {
        let fixture = Fixture::load(name);
        let mut engine = empty(1_000);
        for update in fixture.all("update") {
            let _ = apply(&mut engine, update);
        }
        assert_eq!(tree_json(&engine.tree().unwrap()), fixture.tree(), "{name}");
        assert_eq!(
            engine.state_vector().unwrap(),
            fixture.one("state-vector"),
            "{name}"
        );
    }
}

/// An update that comes too early is refused and leaves nothing behind, so it can come again.
#[test]
fn updates_that_come_too_early_can_come_again() {
    for (seed, name) in (1..).zip(SESSIONS) {
        let fixture = Fixture::load(name);
        let mut updates = fixture.all("update");
        Random::new(seed).shuffle(&mut updates);
        let mut engine = empty(1_000);
        let mut refused = 0;
        while !updates.is_empty() {
            updates.retain(|update| {
                let before = (engine.state_vector(), engine.revision());
                match engine.apply_update(update, writer(update)) {
                    Ok(_) => false,
                    Err(ApplyError::Refused(Refusal::WouldWait)) => {
                        assert_eq!((engine.state_vector(), engine.revision()), before);
                        refused += 1;
                        true
                    }
                    Err(error) => panic!("{error}"),
                }
            });
        }
        assert!(refused > 0);
        assert_eq!(tree_json(&engine.tree().unwrap()), fixture.tree(), "{name}");
    }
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
    fn collect(nodes: &[Node], name: &MarkName, texts: &mut Vec<String>) {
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
                most: COMMENT_RANGE,
                beside: zettel_doc::engine::Beside::Every,
            };
            let without_breaks = |text: &str| text.replace('|', "");
            if text.is_empty() {
                assert!(engine.edit(engine.revision(), &add).is_err());
                continue;
            }
            let before = engine.tree().unwrap();
            assert!(engine.edit(engine.revision(), &add).unwrap().is_some());
            assert_eq!(
                without_breaks(&marked(&engine, &name)),
                without_breaks(text)
            );

            let remove = Edit::RemoveMark {
                range: range.clone(),
                name,
            };
            assert!(engine.edit(engine.revision(), &remove).unwrap().is_some());
            assert_eq!(engine.tree().unwrap(), before);
        }
    }
}

/// The texts of a page that the binding of the editor wrote, each with the name of the element it is in and
/// whether some of it has the mark.
fn texts_with(nodes: &[Node], holder: &str, name: &MarkName, found: &mut Vec<(String, bool)>) {
    for node in nodes {
        match node {
            Node::Element(element) => texts_with(&element.children, &element.name, name, found),
            Node::Text(runs) if runs.iter().all(|run| run.text.is_empty()) => {}
            Node::Text(runs) => {
                let has = runs.iter().any(|run| run.marks.contains_key(name));
                found.push((holder.to_owned(), has));
            }
            Node::Foreign => {}
        }
    }
}

/// A mark from the first letter of a page to its last, on a page with every node as the editor stores it:
/// it is on every line and in every cell, and not on the code, which the editor would delete with it.
#[test]
fn a_mark_over_all_of_a_browsers_page_is_on_its_lines_and_not_on_its_code() {
    let fixture = Fixture::load("every-node");
    let log: Vec<_> = fixture
        .all("update")
        .into_iter()
        .map(<[u8]>::to_vec)
        .collect();
    let mut engine = loaded(None, &log);
    let mark = Mark::overlapping("comment", &[("threadId", Some("t"))]);
    let add = Edit::AddMark {
        range: TextRange::everything(),
        mark: mark.clone(),
        most: RangeLimit {
            units: 10_000,
            texts: 1_000,
            ..COMMENT_RANGE
        },
        beside: zettel_doc::engine::Beside::Every,
    };
    assert!(engine.edit(engine.revision(), &add).unwrap().is_some());
    let mut texts = Vec::new();
    texts_with(&engine.tree().unwrap().children, "", &mark.name, &mut texts);
    let holders = |has: bool| {
        let with = texts.iter().filter(|(_, with)| *with == has);
        let mut names: Vec<_> = with.map(|(holder, _)| holder.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        names
    };
    assert_eq!(holders(false), ["codeBlock"]);
    assert_eq!(holders(true), ["tableCell", "tableHeader", "textBlock"]);
}

/// Browsers send again what they do not know to be saved.
#[test]
fn what_a_browser_repeats_is_nothing_new() {
    for name in SESSIONS {
        let fixture = Fixture::load(name);
        let updates = fixture.all("update");
        let mut engine = empty(1_000);
        for (index, update) in updates.iter().enumerate() {
            let _ = apply(&mut engine, update);
            for again in [&updates[index / 2], update] {
                assert!(is_unchanged(&apply(&mut engine, again)), "{name}");
            }
        }
        assert_eq!(tree_json(&engine.tree().unwrap()), fixture.tree());
    }
}
