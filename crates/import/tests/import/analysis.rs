//! A whole export, and the promise that no note goes missing in it.

use std::collections::BTreeMap;

use crate::support::{
    all, export, id, imported, meta, note, only_run, open, open_with, page, skipped, target, zip,
};
use anyhow::{Context as _, Result};
use serde_json::json;
use zettel_import::{
    ArchiveError, Block, EntryPath, EntryState, FileSource, ImageSource, ImportError, Limits,
    LinkTarget, LossKind, MetaError, SkipReason, UnresolvedReason, Warning,
};

/// A small export with one of everything: 15 notes, 2 of them cloned.
fn garden() -> Result<zettel_import::Export<crate::support::Reader>> {
    let mut plants = note("plants", "Plants", "text", "text/html", "Plants.html");
    plants["attributes"] = json!([
        {"type": "label", "name": "green", "value": ""},
        {"type": "label", "name": "green", "value": ""},
        {"type": "label", "name": "bed", "value": "north", "isInheritable": true},
        {"type": "relation", "name": "keeper", "value": "script"},
        {"type": "relation", "name": "keeper", "value": "elsewhere"},
    ]);
    let mut drawing = note(
        "drawing",
        "Drawing",
        "relationMap",
        "application/json",
        "Drawing.json",
    );
    drawing["dirFileName"] = json!("Drawing");
    drawing["children"] = json!([note(
        "under",
        "Under the drawing",
        "code",
        "text/x-rustsrc",
        "Under.rs"
    )]);
    let mut manual = note("manual", "Manual", "file", "application/pdf", "Manual.pdf");
    manual["attributes"] =
        json!([{"type": "label", "name": "originalFileName", "value": "manual v2.pdf"}]);
    let mut board = json!({"noteId": "board", "title": "Board", "type": "book", "mime": "",
        "dirFileName": "Board", "attributes": [
            {"type": "label", "name": "viewType", "value": "board"},
            {"type": "label", "name": "green", "value": ""}]});
    board["children"] = json!([
        {"isClone": true, "noteId": "plants", "title": "Plants", "prefix": "see", "type": "text",
         "dataFileName": "Plants.clone.html"},
        {"isClone": true, "noteId": "drawing", "title": "Drawing", "type": "relationMap",
         "dataFileName": "Drawing.clone.html"}
    ]);
    let mut markdown = note("markdown", "Markdown", "text", "text/html", "Markdown.md");
    markdown["format"] = json!("markdown");
    let tree = json!([{
        "noteId": "root1", "title": "Garden", "type": "text", "mime": "text/html",
        "format": "html", "dataFileName": "Garden.html", "dirFileName": "Garden",
        "children": [
            plants, drawing, manual, board, markdown,
            note("photo", "Photo", "image", "image/png", "Photo.png"),
            note("lost", "Lost", "image", "image/png", "Lost.png"),
            note("script", "Script", "code", "application/javascript;env=backend", "Script.js"),
            {"noteId": "hidden", "title": "[protected]", "type": "text", "mime": "text/html",
             "format": "html"},
            {"noteId": "secret", "title": "[protected]", "type": "file", "mime": ""},
            note("future", "Future", "hologram", "", "Future.bin"),
            note("damaged", "Damaged", "text", "text/html", "Damaged.html"),
            note("absent", "Absent", "text", "text/html", "Absent.html"),
        ]
    }, {"noImport": true, "dataFileName": "navigation.html"}]);
    export(
        &tree,
        &[
            ("Garden.html", page("Garden", "<p>hi</p>").as_bytes()),
            (
                "Garden/Plants.html",
                b"<p><a href=\"Drawing.json\">d</a> <a href=\"Photo.png\">p</a> \
                  <a href=\"#root/gone1\">g</a></p>",
            ),
            ("Garden/Drawing.json", b"{}"),
            ("Garden/Drawing/Under.rs", b"fn main() {}\n"),
            ("Garden/Manual.pdf", b"%PDF"),
            ("Garden/Board/Plants.clone.html", b""),
            ("Garden/Board/Drawing.clone.html", b""),
            ("Garden/Markdown.md", b"# hi"),
            ("Garden/Photo.png", b"png"),
            ("Garden/Script.js", b"api.log()"),
            ("Garden/Future.bin", b"?"),
            ("Garden/Damaged.html", b"<p>caf\xE9</p>"),
            ("navigation.html", b"<ul></ul>"),
        ],
    )
}

#[test]
fn every_note_is_importable_or_skipped_with_a_reason() -> Result<()> {
    let mut garden = garden()?;
    assert_eq!(garden.tree().note_count(), 15);
    let outcomes = all(&mut garden)?;
    let ids: Vec<_> = imported(&outcomes).iter().map(|(id, _)| *id).collect();
    assert_eq!(
        ids,
        [
            "root1", "plants", "under", "manual", "board", "photo", "damaged", "absent"
        ]
    );
    let format = "markdown".to_owned();
    assert_eq!(
        skipped(&outcomes),
        [
            ("drawing", SkipReason::UnsupportedType),
            ("markdown", SkipReason::UnsupportedFormat { format }),
            ("lost", SkipReason::MissingFile),
            ("script", SkipReason::Script),
            ("hidden", SkipReason::Protected),
            ("secret", SkipReason::Protected),
            ("future", SkipReason::UnsupportedType),
        ]
    );
    Ok(())
}

#[test]
fn warnings_name_the_note_and_the_loss() -> Result<()> {
    let outcomes = all(&mut garden()?)?;
    let warnings: BTreeMap<_, Vec<_>> = imported(&outcomes)
        .into_iter()
        .filter(|(_, note)| !note.warnings.is_empty())
        .map(|(id, note)| {
            let warnings = note.warnings.iter().map(|w| w.warning.to_string());
            (id, warnings.collect())
        })
        .collect();
    let one = |warning: &str| vec![warning.to_owned()];
    assert_eq!(
        warnings,
        BTreeMap::from([
            ("board", one("the `board` layout is lost")),
            ("damaged", one("the content has undecodable characters")),
            ("absent", one("`Garden/Absent.html` is not in the archive")),
        ])
    );
    Ok(())
}

#[test]
fn clones_links_and_labels_are_listed() -> Result<()> {
    let mut garden = garden()?;
    let clones: Vec<_> = garden
        .tree()
        .clones()
        .iter()
        .map(|clone| {
            let parent = clone.parent.as_ref().map(|p| p.as_str());
            (clone.note.as_str(), parent, clone.prefix.as_deref())
        })
        .collect();
    assert_eq!(
        clones,
        [
            ("plants", Some("board"), Some("see")),
            ("drawing", Some("board"), None)
        ]
    );
    let plants = garden.tree().note(&id("plants")?).context("no plants")?;
    let labels: Vec<_> = plants.labels.iter().map(|label| &**label).collect();
    assert_eq!(
        (labels, plants.other_attributes),
        (vec!["green", "green"], 3)
    );
    let links = garden.convert(&id("plants")?)?.unresolved_links.items;
    let links: Vec<_> = links
        .iter()
        .map(|link| (link.text.as_str(), link.reason))
        .collect();
    assert_eq!(
        links,
        [
            ("d", UnresolvedReason::TargetSkipped),
            ("g", UnresolvedReason::NotInExport)
        ]
    );
    Ok(())
}

#[test]
fn links_to_notes_of_another_export_stay() -> Result<()> {
    let tree = json!([note("a", "A", "text", "text/html", "A.html")]);
    let html =
        b"<p><a href=\"#root/x/there\">see</a></p><p><a href=\"#root/x/nowhere\">not</a></p>";
    let mut export = export(&tree, &[("A.html", html)])?;
    assert_eq!(export.convert(&id("a")?)?.unresolved_links.total(), 2);
    export.know([id("there")?, id("a")?].into());
    let note = export.convert(&id("a")?)?;
    assert_eq!(note.unresolved_links.total(), 1);
    let link = target(only_run(&note.document.blocks[..1])?);
    assert!(matches!(link, Some(LinkTarget::Note { note, .. }) if note.as_str() == "there"));
    Ok(())
}

#[test]
fn the_metadata_of_each_note_can_be_had_again() -> Result<()> {
    let mut garden = garden()?;
    let notes = garden.tree().notes();
    let places =
        ["board", "photo", "root1"].map(|name| notes.iter().position(|it| it.id.as_str() == name));
    let lengths: Vec<_> = notes.iter().map(|note| note.raw_bytes as usize).collect();
    let raw = garden.raw_notes(0..15)?;
    assert_eq!(raw.iter().map(String::len).collect::<Vec<_>>(), lengths);
    for (place, name) in places.into_iter().zip(["board", "photo", "root1"]) {
        let place = place.context("no such note")?;
        assert_eq!(garden.raw_notes(place..place + 1)?, [raw[place].clone()]);
        let note: serde_json::Value = serde_json::from_str(&raw[place])?;
        assert_eq!(note["noteId"], name);
        assert_eq!(note.get("children"), None);
        assert!(note.get("type").is_some());
    }
    assert!(garden.raw_notes(15..15)?.is_empty());
    Ok(())
}

#[test]
fn code_files_and_images_become_one_block() -> Result<()> {
    let mut export = garden()?;
    let under = export.convert(&id("under")?)?.document.blocks;
    let [Block::Code(code)] = under.as_slice() else {
        anyhow::bail!("{under:?}");
    };
    assert_eq!(code.text, "fn main() {}\n");
    assert_eq!(code.language.as_ref().map(|l| l.as_str()), Some("rust"));

    let manual = export.convert(&id("manual")?)?.document.blocks;
    let [Block::File(file)] = manual.as_slice() else {
        anyhow::bail!("{manual:?}");
    };
    assert_eq!(file.name, "manual v2.pdf");
    assert_eq!(file.source, FileSource::Note(id("manual")?));
    let mut content = Vec::new();
    assert_eq!(export.copy_file(&file.entry, &mut content)?, 4);
    assert_eq!(content, b"%PDF");

    let photo = export.convert(&id("photo")?)?.document.blocks;
    assert!(matches!(photo.as_slice(), [Block::Image(image)]
            if matches!(&image.source, ImageSource::Archive(file) if file.name == "Photo")));
    Ok(())
}

#[test]
fn notes_that_cannot_be_converted_say_why() -> Result<()> {
    let mut export = garden()?;
    assert!(matches!(
        export.convert(&id("script")?),
        Err(ImportError::NotImportable {
            reason: SkipReason::Script,
            ..
        })
    ));
    assert!(matches!(
        export.convert(&id("nobody")?),
        Err(ImportError::UnknownNote { .. })
    ));
    Ok(())
}

#[test]
fn protected_notes_with_content_are_imported() -> Result<()> {
    let odd = note("odd", "[protected]", "text", "text/html", "Diary.html");
    let mut export = export(&json!([odd]), &[("Diary.html", b"<p>dear</p>")])?;
    assert!(skipped(&all(&mut export)?).is_empty());
    Ok(())
}

#[test]
fn an_oversized_body_skips_its_note_only() -> Result<()> {
    let tree = json!([
        note("big", "Big", "text", "text/html", "Big.html"),
        note("small", "Small", "text", "text/html", "Small.html"),
    ]);
    let bytes = zip(&[
        ("!!!meta.json", &meta(&tree)),
        ("Big.html", &[b'x'; 101]),
        ("Small.html", &[b'x'; 100]),
    ])?;
    let limits = Limits {
        max_body_bytes: 100,
        ..Limits::default()
    };
    let outcomes = all(&mut open_with(bytes, &limits)?)?;
    let too_large = SkipReason::ContentTooLarge { size: 101 };
    assert_eq!(skipped(&outcomes), [("big", too_large)]);
    Ok(())
}

#[test]
fn an_archive_without_metadata_is_not_an_export() -> Result<()> {
    let bytes = zip(&[("index.html", b"")])?;
    let opened = open_with(bytes, &Limits::default());
    assert!(matches!(opened, Err(ImportError::MissingMeta)));
    Ok(())
}

#[test]
fn a_nul_never_reaches_the_caller() -> Result<()> {
    let tree = json!([{"noteId": "a", "title": "a\0b", "type": "code", "mime": "",
                       "dataFileName": "a.txt"}]);
    let mut export = export(&tree, &[("a.txt", b"x\0y")])?;
    let found = export.convert(&id("a")?)?;
    assert_eq!(found.document.plain_text(), "x\u{FFFD}y");
    assert_eq!(
        found.warnings.first().map(|w| &w.warning),
        Some(&Warning::InvalidUtf8)
    );
    let note = export.tree().note(&id("a")?).context("no note")?;
    assert_eq!(&*note.title, "a\u{FFFD}b");
    let raw = export.raw_notes(0..1)?;
    assert!(raw[0].contains(r#""title":"a\ufffdb""#), "{raw:?}");
    Ok(())
}

#[test]
fn an_oversized_file_skips_its_note_only() -> Result<()> {
    let tree = json!([
        note("movie", "Movie", "file", "video/mp4", "Movie.mp4"),
        note("text", "Text", "text", "text/html", "Text.html"),
    ]);
    let bytes = zip(&[
        ("!!!meta.json", &meta(&tree)),
        ("Movie.mp4", &[0; 5000]),
        ("Text.html", b"<p><a href=\"Movie.mp4\">watch</a></p>"),
    ])?;
    let limits = Limits {
        max_entry_bytes: 4999,
        ..Limits::default()
    };
    let mut export = open_with(bytes, &limits)?;
    let outcomes = all(&mut export)?;
    let too_large = SkipReason::ContentTooLarge { size: 5000 };
    assert_eq!(skipped(&outcomes), [("movie", too_large)]);
    let [(_, text)] = imported(&outcomes)[..] else {
        anyhow::bail!("{outcomes:?}");
    };
    let link = text.unresolved_links.items.first().context("no link")?;
    assert_eq!(link.reason, UnresolvedReason::TargetSkipped);
    assert_eq!(export.archive().ignored().len(), 1);
    Ok(())
}

#[test]
fn a_damaged_body_leaves_an_empty_page_with_a_warning() -> Result<()> {
    let tree = json!([note("a", "A", "text", "text/html", "A.html")]);
    let bytes = damage(zip(&[
        ("!!!meta.json", &meta(&tree)),
        ("A.html", b"<p>the content</p>"),
    ])?)?;
    let outcomes = all(&mut open(bytes)?)?;
    let [(_, page)] = imported(&outcomes)[..] else {
        anyhow::bail!("{outcomes:?}");
    };
    let warnings: Vec<_> = page.warnings.iter().map(|w| &w.warning).collect();
    assert_eq!(warnings, [&Warning::DamagedContent]);
    Ok(())
}

#[test]
fn data_of_a_special_editor_is_not_a_code_note() -> Result<()> {
    let mime = "application/vnd.triliumnotes.handwriting+json";
    let tree = json!([note("a", "A", "code", mime, "A.dat")]);
    let outcomes = all(&mut export(&tree, &[("A.dat", b"{}")])?)?;
    assert_eq!(skipped(&outcomes), [("a", SkipReason::UnsupportedType)]);
    Ok(())
}

/// Whoever unpacks an export and packs it again can get that. Windows uses Deflate64 for large files.
#[test]
fn content_that_is_packed_in_an_unknown_way_skips_its_note_only() -> Result<()> {
    let mut linked = note("text", "Text", "text", "text/html", "Text.html");
    linked["attachments"] = json!([{"attachmentId": "x", "title": "x", "dataFileName": "x.bin"}]);
    let tree = json!([
        note("odd", "Odd", "text", "text/html", "Odd.html"),
        note("movie", "Movie", "file", "video/mp4", "Movie.mp4"),
        linked,
    ]);
    let bytes = repack(
        &zip(&[
            ("!!!meta.json", &meta(&tree)),
            ("Odd.html", b"<p>x</p>"),
            ("Movie.mp4", b"x"),
            ("Text.html", b"<p><a href=\"x.bin\">x</a></p>"),
            ("x.bin", b"x"),
        ])?,
        &["Odd.html", "Movie.mp4", "x.bin"],
        9,
    )?;
    let mut export = open(bytes)?;
    let outcomes = all(&mut export)?;
    let packed = SkipReason::UnknownPacking;
    assert_eq!(
        skipped(&outcomes),
        [("odd", packed.clone()), ("movie", packed)]
    );
    let [(_, text)] = imported(&outcomes)[..] else {
        anyhow::bail!("{outcomes:?}");
    };
    let losses: Vec<_> = text
        .losses
        .iter()
        .map(|loss| (loss.kind, loss.count))
        .collect();
    assert_eq!(
        losses,
        [(LossKind::LinkedFiles, 1), (LossKind::Attachments, 1)]
    );
    let entry = EntryPath::parse("x.bin")?;
    assert_eq!(
        export.archive().state(&entry, 100),
        EntryState::UnknownPacking
    );
    let copied = export.copy_file(&entry, &mut Vec::new());
    assert!(matches!(copied, Err(ArchiveError::Unsupported { .. })));
    Ok(())
}

#[test]
fn metadata_that_is_packed_in_an_unknown_way_says_so() -> Result<()> {
    let bytes = repack(
        &zip(&[("!!!meta.json", &meta(&json!([])))])?,
        &["!!!meta.json"],
        99,
    )?;
    let opened = open_with(bytes, &Limits::default());
    let is_unsupported = matches!(
        opened,
        Err(ImportError::Archive(ArchiveError::Unsupported { .. }))
    );
    assert!(is_unsupported, "{opened:?}");
    Ok(())
}

/// Says in the directory that these files are packed by another method.
fn repack(bytes: &[u8], names: &[&str], method: u8) -> Result<Vec<u8>> {
    let mut bytes = bytes.to_vec();
    for name in names {
        // The name follows 46 bytes, of which the first ones are the signature.
        let place = (0..bytes.len()).find(|at| {
            let entry = bytes.get(*at..).unwrap_or_default();
            entry.starts_with(b"PK\x01\x02")
                && entry
                    .get(46..)
                    .is_some_and(|rest| rest.starts_with(name.as_bytes()))
        });
        bytes[place.context("no such file")? + 10] = method;
    }
    Ok(bytes)
}

/// Whatever the largest file on a page is: the metadata is none.
#[test]
fn the_metadata_has_a_limit_of_its_own() -> Result<()> {
    let tree = json!([note("a", "A", "text", "text/html", "A.html")]);
    let meta = meta(&tree);
    let bytes = zip(&[("!!!meta.json", &meta), ("A.html", b"x")])?;
    let size = meta.len() as u64;
    let limits = |max_meta_bytes| Limits {
        max_entry_bytes: 5,
        max_meta_bytes,
        ..Limits::default()
    };
    let mut export = open_with(bytes.clone(), &limits(size))?;
    assert!(skipped(&all(&mut export)?).is_empty());
    let opened = open_with(bytes, &limits(size - 1));
    assert!(matches!(
        opened,
        Err(ImportError::Archive(ArchiveError::EntryTooLarge { size: found, .. })) if found == size
    ));
    Ok(())
}

#[test]
fn metadata_that_is_cut_off_or_damaged_is_told_from_bad_json() -> Result<()> {
    let tree = json!([note("a", "the content", "text", "text/html", "A.html")]);
    let bytes = zip(&[("!!!meta.json", &meta(&tree))])?;
    let opened = open_with(damage(bytes.clone())?, &Limits::default());
    assert!(matches!(
        opened,
        Err(ImportError::Archive(ArchiveError::Corrupt { .. }))
    ));
    let opened = open_with(zip(&[("!!!meta.json", b"{")])?, &Limits::default());
    assert!(matches!(
        opened,
        Err(ImportError::Meta(MetaError::InvalidJson { .. }))
    ));
    Ok(())
}

/// Changes one byte of `the content` in an uncompressed archive.
fn damage(mut bytes: Vec<u8>) -> Result<Vec<u8>> {
    let position = bytes
        .windows(11)
        .position(|window| window == b"the content")
        .context("no content")?;
    bytes[position] = b'T';
    Ok(bytes)
}

#[test]
fn losses_in_the_metadata_belong_to_their_notes() -> Result<()> {
    let long = "t".repeat(600);
    let mut code = note("code", &long, "code", "text/plain", "code.txt");
    code["children"] = json!("nothing of the kind");
    let mut text = note("text", &long, "text", "text/html", "text.html");
    text["attachments"] = json!([
        {"title": "no id"},
        {"attachmentId": "gone", "dataFileName": "gone.bin"},
        {"attachmentId": "here", "dataFileName": "here.bin"},
    ]);
    let folder = json!({"noteId": "folder", "title": long, "type": "book", "dirFileName": "x"});
    let mut export = export(
        &json!([code, text, folder]),
        &[
            ("code.txt", b"x"),
            ("text.html", page(&long, "x").as_bytes()),
            ("here.bin", b""),
        ],
    )?;
    let outcomes = all(&mut export)?;
    let losses: Vec<_> = imported(&outcomes)
        .into_iter()
        .map(|(id, note)| {
            let losses = note.losses.iter().map(|l| (l.kind, l.count));
            (id.to_owned(), losses.collect::<Vec<_>>())
        })
        .collect();
    assert_eq!(
        losses,
        [
            (
                "code".to_owned(),
                vec![(LossKind::Title, 1), (LossKind::Children, 1)]
            ),
            // The full title is a heading in the text.
            ("text".to_owned(), vec![(LossKind::Attachments, 2)]),
            ("folder".to_owned(), vec![(LossKind::Title, 1)]),
        ]
    );
    Ok(())
}
