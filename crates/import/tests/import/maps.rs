//! Relation maps: which notes belong together, and how.

use anyhow::Result;
use serde_json::{Value, json};
use zettel_import::{Block, ConvertedNote, LinkTarget, UnresolvedReason, Warning};

use crate::support::{all, counted, export, id, note, target, warnings};

/// What the app draws as well, in `web/tooling/relation-map.test.ts`.
const DRAWN: &str = include_str!("relation-map.mmd");

fn relation(name: &str, to: &str) -> Value {
    json!({"type": "relation", "name": name, "value": to})
}

/// What becomes of a map with this content, beside notes with these relations.
fn map(content: &str) -> Result<ConvertedNote> {
    map_with(content, json!([]))
}

/// The same with these attributes of the map itself.
fn map_with(content: &str, attributes: Value) -> Result<ConvertedNote> {
    let text = |id: &str, title: &str, relations: Value| {
        let mut note = note(id, title, "text", "text/html", &format!("{id}.html"));
        note["attributes"] = relations;
        note
    };
    let hostile = "1. \"Plan\" [a] \n%%{init: {}}%% <b>`x`</b> #quot; end";
    let mut map = note("map", "Map", "relationMap", "application/json", "map.json");
    map["attributes"] = attributes;
    let tree = json!([
        map,
        text(
            "plan",
            hostile,
            json!([
                relation("leads to", "trip"), relation("leads to", "trip"), relation("internalLink", "trip"),
                relation("relationMapLink", "trip"), relation("needs", "elsewhere"), relation("style: a#b;", "plan"),
                {"type": "label", "name": "note", "value": "trip"}
            ])
        ),
        text(
            "trip",
            "Trip",
            json!([relation("part|of \"it\"", "plan"), relation("is", "launch")])
        ),
        // It is not on the map.
        text("elsewhere", "Elsewhere", json!([relation("is", "trip")])),
        note(
            "launch",
            "Launcher",
            "launcher",
            "application/json",
            "launch.json"
        ),
    ]);
    let files: [(&str, &[u8]); 5] = [
        ("map.json", content.as_bytes()),
        ("plan.html", b"<p>a</p>"),
        ("trip.html", b"<p>b <a href=\"map.json\">the map</a></p>"),
        ("elsewhere.html", b"<p>c</p>"),
        ("launch.json", b"{}"),
    ];
    let mut export = export(&tree, &files)?;
    // A link to a map leads to its page.
    let linking = export.convert(&id("trip")?)?;
    assert_eq!(linking.unresolved_links.total(), 0);
    Ok(export.convert(&id("map")?)?)
}

/// The notes that the list leads to, each by its words.
fn list(blocks: &[Block]) -> Vec<(String, Option<String>)> {
    let lines = blocks.iter().filter_map(|block| match block {
        Block::Text(text) => match text.line.as_slice() {
            [zettel_import::Inline::Text(run)] => {
                let to = target(run).and_then(|to| match to {
                    LinkTarget::Note { note, .. } => Some(note.as_str().to_owned()),
                    LinkTarget::File(_) | LinkTarget::External(_) => None,
                });
                Some((run.text.clone(), to))
            }
            _ => None,
        },
        Block::Code(_)
        | Block::Divider
        | Block::Table(_)
        | Block::Image(_)
        | Block::File(_)
        | Block::Database { .. } => None,
    });
    lines.collect()
}

fn on(ids: &[&str]) -> String {
    let notes: Vec<_> = ids
        .iter()
        .map(|id| json!({"noteId": id, "x": 1, "y": 2.5}))
        .collect();
    json!({"notes": notes, "transform": {"x": 0, "y": 0, "scale": 1}}).to_string()
}

#[test]
fn a_map_is_a_diagram_and_links() -> Result<()> {
    let note = map(&on(&["plan", "trip", "gone1", "launch", "plan", "gone2"]))?;
    let [Block::Code(diagram), rest @ ..] = note.document.blocks.as_slice() else {
        anyhow::bail!("{:?}", note.document);
    };
    assert_eq!(
        diagram.language.as_ref().map(|it| it.as_str()),
        Some("mermaid")
    );
    assert_eq!(diagram.text, DRAWN);
    let found = list(rest);
    let leads: Vec<_> = found.iter().map(|(_, to)| to.as_deref()).collect();
    assert_eq!(leads, [Some("plan"), Some("trip"), None]);
    assert_eq!(found[2].0, "Launcher");
    let gone: Vec<_> = note
        .warnings
        .iter()
        .map(|it| (&it.warning, it.count))
        .collect();
    assert_eq!(
        gone,
        [
            (&Warning::RelationMapRedrawn, 1),
            (&Warning::RelationMapNotesGone, 2)
        ]
    );
    let skipped: Vec<_> = note
        .unresolved_links
        .items
        .iter()
        .map(|it| it.reason)
        .collect();
    assert_eq!(skipped, [UnresolvedReason::TargetSkipped]);
    Ok(())
}

/// What its owner has hidden stays hidden, and a map that names what it shows has nothing else, as in Trilium.
#[test]
fn a_map_shows_the_relations_that_its_labels_say() -> Result<()> {
    let arrows = |labels: &[(&str, &str)]| {
        let labels = labels
            .iter()
            .map(|(name, value)| json!({"type": "label", "name": name, "value": value}));
        let note = map_with(&on(&["plan", "trip", "launch"]), labels.collect())?;
        let Some(Block::Code(diagram)) = note.document.blocks.first() else {
            anyhow::bail!("{:?}", note.document);
        };
        let arrows = diagram
            .text
            .lines()
            .filter_map(|line| Some(line.split_once("|\"")?.1.split_once("\"|")?.0));
        anyhow::Ok(arrows.map(str::to_owned).collect::<Vec<_>>())
    };
    let (part, style) = ("part#124;of #34;it#34;", "style#58; a#35;b#59;");
    assert_eq!(arrows(&[("hideRelations", "leads to, is")])?, [style, part]);
    assert_eq!(
        arrows(&[("displayRelations", "is ,leads to")])?,
        ["leads to", "is"]
    );
    // One that Trilium makes by itself is there if the map names it.
    let both = [
        ("hideRelations", "is"),
        ("displayRelations", "is,internalLink"),
    ];
    assert_eq!(arrows(&both)?, ["internalLink", "is"]);
    assert_eq!(
        arrows(&[("displayRelations", ""), ("hideRelations", "")])?.len(),
        4
    );
    assert!(arrows(&[("displayRelations", "nothing")])?.is_empty());
    Ok(())
}

#[test]
fn a_map_without_notes_is_an_empty_page() -> Result<()> {
    for content in ["", "{}", "{\"notes\": []}"] {
        let note = map(content)?;
        assert!(
            note.document.blocks.is_empty() && note.warnings.is_empty(),
            "{content}"
        );
    }
    let note = map(&on(&["gone1", "no id!"]))?;
    assert!(note.document.blocks.is_empty());
    assert_eq!(warnings(&note), [Warning::RelationMapNotesGone]);
    Ok(())
}

/// Nobody can say what is on it, so whoever wants to know gets the file.
#[test]
fn a_map_that_cannot_be_read_is_a_file() -> Result<()> {
    let long = on(&vec!["plan"; 20_000]);
    for content in ["{\"notes\": [", "[1]", &long] {
        let note = map(content)?;
        let [Block::File(file)] = note.document.blocks.as_slice() else {
            anyhow::bail!("{:.80}: {:?}", content, note.document);
        };
        assert_eq!(file.name, "Map.json");
        assert_eq!(warnings(&note), [Warning::DrawingAsText]);
    }
    Ok(())
}

/// Nobody can read a diagram of a thousand boxes, and nothing could draw it.
#[test]
fn a_large_map_is_only_a_list() -> Result<()> {
    let place = |at: usize| format!("note{at}");
    let many = |count: usize, relations: usize| {
        let notes = (0..count).map(|at| {
            let mut one = note(
                &place(at),
                &format!("Note {at}"),
                "text",
                "",
                &format!("{at}.html"),
            );
            let all = (1..=relations).map(|by| relation("to", &place((at + by) % count)));
            one["attributes"] = all.collect();
            one
        });
        let map = note("map", "Map", "relationMap", "application/json", "map.json");
        let tree: Value = notes.chain([map]).collect();
        let ids: Vec<String> = (0..count).map(place).collect();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let content = on(&ids);
        let note = export(&tree, &[("map.json", content.as_bytes())])?.convert(&id("map")?)?;
        anyhow::Ok(note.document.blocks)
    };
    for (count, relations, is_drawn) in [(200, 2, true), (201, 1, false), (100, 5, false)] {
        let blocks = many(count, relations)?;
        assert_eq!(
            matches!(blocks[0], Block::Code(_)),
            is_drawn,
            "{count} {relations}"
        );
        assert_eq!(list(&blocks).len(), count);
    }
    Ok(())
}

/// A file can say that every note has a million relations. They cost no more than their share, and the page is there.
#[test]
fn hostile_relations_take_no_more_than_their_share() -> Result<()> {
    let relations: Vec<Value> = (0..300_000)
        .map(|at| relation(&format!("r{at}"), "b"))
        .collect();
    let mut a = note("a", "A", "text", "text/html", "a.html");
    a["attributes"] = json!(relations);
    let tree = json!([
        a,
        note("b", "B", "text", "text/html", "b.html"),
        note("map", "Map", "relationMap", "application/json", "map.json"),
    ]);
    let content = on(&["a", "b"]);
    let files: [(&str, &[u8]); 2] = [("map.json", content.as_bytes()), ("a.html", b"<p>x</p>")];
    let (made, _bytes) = counted(|| export(&tree, &files))?;
    let mut made = made?;
    assert!(made.held_bytes() < 1 << 20, "{}", made.held_bytes());
    let blocks = made.convert(&id("map")?)?.document.blocks;
    assert_eq!(list(&blocks).len(), 2);
    Ok(())
}

/// Trilium gives an empty note no file if there are notes below it. What the plan takes for a page is one.
#[test]
fn a_map_without_a_file_is_an_empty_page() -> Result<()> {
    let mut without = note("map", "Map", "relationMap", "application/json", "map.json");
    without["dataFileName"] = Value::Null;
    without["dirFileName"] = json!("Map");
    without["children"] = json!([note("below", "Below", "text", "text/html", "below.html")]);
    let gone = note(
        "gone",
        "Gone",
        "relationMap",
        "application/json",
        "gone.json",
    );
    let files: [(&str, &[u8]); 1] = [("Map/below.html", b"<p>a</p>")];
    let mut export = export(&json!([without, gone]), &files)?;
    // It insists that the plan and the conversion agree.
    let outcomes = all(&mut export)?;
    let of = |wanted: &str| {
        let mut outcomes = outcomes.iter();
        let found = outcomes.find(|(id, _)| id.as_str() == wanted);
        found
            .and_then(|(_, outcome)| outcome.as_ref().ok())
            .cloned()
    };
    let (map, gone) = (of("map").unwrap(), of("gone").unwrap());
    assert!(
        map.document.blocks.is_empty() && map.warnings.is_empty(),
        "{map:?}"
    );
    assert!(gone.document.blocks.is_empty());
    assert!(
        matches!(warnings(&gone)[..], [Warning::MissingFile { .. }]),
        "{gone:?}"
    );
    Ok(())
}

/// Of a small map whose notes say very much of each other nothing is written that is not shown.
#[test]
fn a_diagram_that_is_too_large_is_not_made() -> Result<()> {
    let name = "#".repeat(80);
    let ids: Vec<String> = (0..150).map(|at| format!("note{at}")).collect();
    let notes = ids.iter().map(|id| {
        let mut one = note(id, id, "text", "", &format!("{id}.html"));
        one["attributes"] = ids.iter().map(|to| relation(&name, to)).collect();
        one
    });
    let map = note("map", "Map", "relationMap", "application/json", "map.json");
    let tree: Value = notes.chain([map]).collect();
    let on_it: Vec<&str> = ids.iter().map(String::as_str).collect();
    let content = on(&on_it);
    let mut export = export(&tree, &[("map.json", content.as_bytes())])?;
    let map = id("map")?;
    let (made, bytes) = counted(|| export.convert(&map))?;
    assert_eq!(list(&made?.document.blocks).len(), 150);
    assert!(bytes < 4 << 20, "{bytes}");
    Ok(())
}
