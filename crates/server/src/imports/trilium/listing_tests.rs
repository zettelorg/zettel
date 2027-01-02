//! The list accounts for every note, whatever is in the export.

use std::collections::BTreeMap;

use anyhow::Result;
use proptest::prelude::*;
use zettel_api::{ReportedLabels, WarningCount};
use zettel_test_support::trilium::{EVERYTHING, Expected, TriliumNote, everything, export};

use super::super::super::testing::{Found, read, session};
use super::*;

/// What became of an item, as [`EVERYTHING`] says it.
fn fate(found: &Found, item: &NewItem) -> Option<Expected> {
    match &item.state {
        NewItemState::Pending { .. } if found.is_hopeless(item) => Some(Expected::Failed),
        NewItemState::Pending { .. } => Some(Expected::Page),
        NewItemState::Skipped(reason) => Some(Expected::Skipped(*reason)),
        NewItemState::CloneOf(_) => None,
    }
}

#[test]
fn every_note_of_an_export_with_everything_is_accounted_for() -> Result<()> {
    let found = read(everything()?)?;
    let items = &found.items;
    let mut left: Vec<_> = items
        .iter()
        .filter_map(|item| {
            Some((
                item.source_id.as_str(),
                item.note_type.as_str(),
                fate(&found, item)?,
            ))
        })
        .collect();
    for expected in EVERYTHING {
        let at = left.iter().position(|it| *it == expected);
        let at = at.unwrap_or_else(|| panic!("{expected:?} is not among {left:?}"));
        left.remove(at);
    }
    let without_id = ("", "text", Expected::Skipped(ImportSkip::InvalidId));
    assert_eq!(left, [without_id]);

    let report = &found.report;
    let skipped = Expected::count(|it| matches!(it, Expected::Skipped(_))) + Expected::WITHOUT_ID;
    let importable = Expected::count(|it| matches!(it, Expected::Page | Expected::Failed));
    assert_eq!((report.importable, report.skipped), (importable, skipped));
    assert_eq!(report.notes_in_export, importable + skipped);
    assert_eq!(report.clones, Expected::CLONES);
    let session = session(everything()?)?;
    let list = &session.export;
    assert!(!list.is_in_wrong_format());
    // By type as well.
    let mut by_type = BTreeMap::<&str, (u32, u32)>::new();
    for (_, note_type, expected) in EVERYTHING {
        let count = by_type.entry(note_type).or_default();
        match expected {
            Expected::Page | Expected::Failed => count.0 += 1,
            Expected::Skipped(_) => count.1 += 1,
        }
    }
    by_type.get_mut("text").unwrap().1 += Expected::WITHOUT_ID;
    let reported = report.by_type.iter();
    let reported = reported.map(|it| (it.note_type.as_str(), (it.importable, it.skipped)));
    assert_eq!(reported.collect::<BTreeMap<_, _>>(), by_type);
    Ok(())
}

#[test]
fn what_will_be_lost_is_said_before() -> Result<()> {
    let found = read(everything()?)?;
    let warned = |id: &str| -> Vec<(ImportWarning, u32)> {
        let item = found.items.iter().find(|item| item.source_id == id);
        let warnings = found.warnings(item.unwrap()).into_iter();
        warnings
            .map(|WarningCount { warning, count }| (warning, count))
            .collect()
    };
    use ImportWarning as W;
    assert_eq!(
        warned("formats00000"),
        [
            (W::FormattingLost, 2),
            (W::CommentRemoved, 1),
            (W::CustomTaskState, 1),
            (W::FormulaAsText, 1),
            (W::HeadingLevelLost, 1),
            (W::ColorChanged, 2),
        ]
    );
    assert_eq!(
        warned("tables000000"),
        [(W::MergedCells, 2), (W::CellFlattened, 3)]
    );
    assert_eq!(
        warned("pictures0000"),
        [
            (W::MissingAttachment, 1),
            (W::RemoteImageAsLink, 1),
            (W::LinkUnresolved, 1),
            (W::AttachmentWithoutContent, 1),
        ]
    );
    assert_eq!(
        warned("links0000000"),
        [
            (W::IncludedNoteAsLink, 1),
            (W::LinkRemoved, 1),
            (W::AddressAsText, 1),
            (W::LinkUnresolved, 1),
        ]
    );
    assert_eq!(
        warned("relations000"),
        [
            (W::LinkUnresolved, 1),
            (W::RelationMapRedrawn, 1),
            (W::RelationMapNotesGone, 1),
        ]
    );
    assert_eq!(warned("soup00000000"), [(W::PrefixLeftOut, 1)]);
    assert_eq!(warned("board0000000"), [(W::CollectionLayoutLost, 1)]);
    assert_eq!(warned("belowcanvas0"), [(W::ParentNotImported, 1)]);
    assert_eq!(warned("damaged00000"), [(W::DamagedContent, 1)]);
    assert_eq!(warned("widget000000"), [(W::ScriptAsCode, 1)]);
    assert_eq!(warned("backend00000"), []);
    assert_eq!(warned("missing00000"), [(W::MissingFile, 1)]);

    let report = &found.report;
    // The author, the relations, the names of files and layouts, what makes a note a program, and what a search or a web
    // view is about.
    assert_eq!(report.kept_attributes, 11);
    let ReportedLabels::Shown { tags } = &report.labels else {
        panic!("{report:?}");
    };
    let tags = tags.iter().map(|tag| (tag.name.as_str(), tag.pages));
    // "Food" and "food" of one note are one tag.
    assert_eq!(tags.collect::<Vec<_>>(), [("Food", 2), ("cooking", 1)]);
    Ok(())
}

/// Only so many are kept with what they are about, and every one is counted.
#[test]
fn a_note_with_very_many_warnings_has_the_right_number_of_each() -> Result<()> {
    let lines = (0..250).map(|line| {
        format!("<a href=\"javascript:{line}\">line</a><!-- {line} --><a href=\"#l{line}\">x</a>\n")
    });
    let html = format!("<pre><code>{}</code></pre>", lines.collect::<String>());
    let found = read(export(&[TriliumNote::text("a00000000000", "A", &html)])?)?;
    let warnings = found.warnings(&found.items[0]).into_iter();
    let warnings = warnings.map(|WarningCount { warning, count }| (warning, count));
    use ImportWarning as W;
    assert_eq!(
        warnings.collect::<Vec<_>>(),
        [
            (W::CommentRemoved, 250),
            (W::LinkRemoved, 250),
            (W::AnchorLost, 250)
        ]
    );
    Ok(())
}

/// A note can have another prefix at each of its places, and a page is at one.
#[test]
fn the_prefix_of_a_further_place_is_told_of() -> Result<()> {
    let note = TriliumNote::text("a00000000000", "A", "<p>a</p>");
    let again = TriliumNote::clone_of("a00000000000", "A").prefix("see also");
    let found = read(export(&[note, again])?)?;
    let told = |at: usize| found.items[at].warnings.clone();
    let warning = ImportWarning::PrefixLeftOut;
    assert_eq!(told(0), []);
    assert_eq!(told(1), [WarningCount { warning, count: 1 }]);
    Ok(())
}

#[test]
fn an_export_as_markdown_is_told_from_one_that_has_some() -> Result<()> {
    let markdown = |id| TriliumNote::text(id, "A", "# A").as_markdown();
    let picture = TriliumNote::picture("picture00000", "p.png", b"p");
    let is_wrong = |notes: &[TriliumNote]| -> Result<bool> {
        let session = session(export(notes)?)?;
        Ok(session.export.is_in_wrong_format())
    };
    assert!(is_wrong(&[markdown("a00000000000"), picture])?);
    let html = TriliumNote::text("b00000000000", "B", "<p>B</p>");
    assert!(!is_wrong(&[markdown("a00000000000"), html])?);
    assert!(!is_wrong(&[TriliumNote::code(
        "c00000000000",
        "C",
        "",
        "c"
    )])?);
    Ok(())
}

/// The report is one answer, whatever somebody has written into the metadata.
#[test]
fn a_report_tells_only_so_many_types_apart() -> Result<()> {
    let notes = (0..80).map(|number| {
        let note_type = format!("{number}{}", "x".repeat(10_000));
        TriliumNote::other(&format!("note{number}"), "Odd", &note_type)
    });
    let session = session(export(&notes.collect::<Vec<_>>())?)?;
    let list = &session.export;
    let types = list.report(&|| false).by_type;
    assert_eq!(types.len(), 51);
    assert!(types.iter().all(|it| it.note_type.chars().count() <= 100));
    let others = types.iter().find(|it| it.note_type == "…");
    assert_eq!(others.map(|it| it.skipped), Some(30));
    Ok(())
}

/// A tree of notes, some of which cannot be imported or are further places of others.
fn trees() -> impl Strategy<Value = Vec<TriliumNote>> {
    let kind = 0..12_u8;
    let leaf = (kind.clone(), 0..40_u32).prop_map(|(kind, id)| note(kind, id));
    let tree = leaf.prop_recursive(6, 60, 6, move |inner| {
        let children = prop::collection::vec(inner, 0..6);
        (kind.clone(), 0..40_u32, children)
            .prop_map(|(kind, id, children)| note(kind, id).children(children))
    });
    prop::collection::vec(tree, 1..5)
}

/// Few ids, so that some come twice, and links lead to all kinds of notes.
fn note(kind: u8, id: u32) -> TriliumNote {
    let name = format!("note{id}");
    let link = format!(
        "<p>word <a href=\"#root/note{}\">there</a></p>",
        (id * 7) % 40
    );
    match kind {
        0..=3 => TriliumNote::text(&name, "Text", &link).label("some"),
        4 => TriliumNote::text(&name, "Damaged", &format!("<p>only here {id}</p>")).damaged(),
        5 => TriliumNote::book(&name, "Book"),
        6 => TriliumNote::picture(&name, "p.png", b"png"),
        7 => TriliumNote::picture(&name, "p.png", b"png").missing(),
        8 => TriliumNote::other(&name, "Canvas", "canvas"),
        9 => TriliumNote::protected(&name),
        10 => TriliumNote::text(&name, "Markdown", "#").as_markdown(),
        _ => TriliumNote::clone_of(&name, "Again"),
    }
}

/// Every entry of a tree. Places of a note that is nowhere in it are one note that is missing.
fn entries(notes: &[TriliumNote]) -> usize {
    let (mut count, mut originals, mut places) = (0, HashSet::new(), Vec::new());
    let mut open: Vec<&TriliumNote> = notes.iter().collect();
    while let Some(note) = open.pop() {
        count += 1;
        open.extend(note.below());
        if note.is_clone() {
            places.push(note.id());
        } else {
            originals.insert(note.id());
        }
    }
    places.retain(|id| !originals.contains(id));
    let missing: HashSet<_> = places.iter().collect();
    count + missing.len() - places.len()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn every_entry_of_any_tree_is_in_the_list_once(notes in trees()) {
        // Two damaged notes with the same text cannot be told apart, so one of them may stay whole.
        let Ok(zip) = export(&notes) else { return Ok(()) };
        let Ok(found) = read(zip) else { return Ok(()) };
        let (items, report) = (&found.items, &found.report);
        prop_assert_eq!(items.len(), entries(&notes));
        prop_assert_eq!(report.importable + report.skipped, report.notes_in_export);
        let by_type = report.by_type.iter().map(|it| it.importable + it.skipped).sum::<u32>();
        prop_assert_eq!(by_type, report.notes_in_export);
        let mut reasons = BTreeMap::new();
        let mut pending = 0;
        for item in items {
            match item.state {
                NewItemState::Skipped(reason) => *reasons.entry(reason).or_insert(0) += 1,
                NewItemState::Pending { .. } => pending += 1,
                NewItemState::CloneOf(_) => {}
            }
        }
        prop_assert_eq!(report.importable, pending);
        let told = report.skipped_by.iter().map(|it| (it.reason, it.notes));
        prop_assert_eq!(told.collect::<BTreeMap<_, _>>(), reasons);
        prop_assert_eq!(report.skipped_by.iter().map(|it| it.notes).sum::<u32>(), report.skipped);

        for (place, item) in items.iter().enumerate() {
            prop_assert_eq!(item.ordinal, ordinal(place));
            match &item.state {
                NewItemState::Pending { .. } => {
                    let raw: serde_json::Value = serde_json::from_str(item.raw.as_ref().unwrap())?;
                    prop_assert_eq!(raw["noteId"].as_str(), Some(item.source_id.as_str()));
                    // Parents come first, and are pages.
                    if let Some(parent) = item.parent {
                        prop_assert!(parent < item.ordinal);
                        let parent = &items[usize::try_from(parent.0)?];
                        let is_page = matches!(parent.state, NewItemState::Pending { .. });
                        prop_assert!(is_page, "a page is in something that is none");
                    }
                }
                NewItemState::CloneOf(of) => {
                    prop_assert_eq!(&items[usize::try_from(of.0)?].source_id, &item.source_id);
                }
                NewItemState::Skipped(_) => {}
            }
        }
    }
}
