//! Exports of Zettel itself, as somebody can have written them.

use std::io::Cursor;

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_import::{
    Archive, Export, ImportError, Lack, Limits, MetaError, Moved, PageRoom, Program, SheetId,
    ZettelError, ZettelExport,
};

use crate::support::{Reader, meta, zip};

const SPACE: u32 = 900;

/// An id that is easy to read.
fn uuid(number: u32) -> String {
    format!("00000000-0000-7000-8000-{number:012}")
}

fn name(number: u32) -> String {
    format!("zettel/pages/{}.json", uuid(number))
}

/// The file of a page at the top of its space, or below another one.
fn page(number: u32, above: Option<u32>, position: &str) -> Value {
    let above = above.map(uuid);
    json!({
        "id": uuid(number),
        "path": format!("Page {number}.md"),
        "space_id": uuid(SPACE),
        "parent_id": above,
        "placement": match &above {
            Some(above) => json!({ "at": "child", "parent_id": above }),
            None => json!({ "at": "root" }),
        },
        "position": position,
        "title": format!("Page {number}"),
        "other_names": [],
        "icon": null,
        "tags": [],
        "created_at": "2026-12-27T10:00:00.000000Z",
        "created_by": null,
        "updated_at": "2026-12-27T10:00:00.000000Z",
        "edited_by": null,
        "files": [],
        "content": { "state": "whole", "blocks": [] },
        "threads": [],
    })
}

fn manifest(exported: Value) -> Value {
    json!({
        "format": "zettel-export",
        "version": 1,
        "doc_schema_version": 5,
        "app_version": "0.0.0",
        "exported_at": "2026-12-27T10:00:00.000000Z",
        "content": "markdown",
        "exported": exported,
        "workspace": { "id": uuid(1), "name": "Family" },
        "spaces": [{ "id": uuid(SPACE), "kind": { "kind": "team" }, "name": "Kitchen", "icon": "🍲", "position": "a1",
                     "folder": "Kitchen" }],
        "tags": [],
        "people": [],
        "counts": { "pages": 0, "files": 0, "file_bytes": 0 },
        "left_out": [],
    })
}

fn workspace() -> Value {
    manifest(json!({ "what": "workspace" }))
}

fn archive(manifest: &Value, pages: &[(String, Value)]) -> Result<Vec<u8>> {
    let pages = pages
        .iter()
        .map(|(name, page)| (name.clone(), page.to_string()));
    let mut files: Vec<(String, String)> = pages.collect();
    files.push(("zettel/export.json".to_owned(), manifest.to_string()));
    let files: Vec<_> = files
        .iter()
        .map(|(name, text)| (&**name, text.as_bytes()))
        .collect();
    zip(&files)
}

fn open_with(zip: Vec<u8>, limits: &Limits) -> Result<ZettelExport<Reader>, ImportError> {
    let archive = Archive::open(Cursor::new(zip), limits)?;
    assert_eq!(Program::of(&archive), Some(Program::Zettel));
    ZettelExport::of(archive, limits)
}

fn opened(manifest: &Value, pages: &[(String, Value)]) -> Result<ZettelExport<Reader>> {
    Ok(open_with(archive(manifest, pages)?, &Limits::default())?)
}

/// The pages of an export, each with its title and that of the page above it.
fn tree<'a>(export: &'a ZettelExport<Reader>) -> Vec<(&'a str, Option<&'a str>)> {
    let sheets = export.sheets();
    let title = |place: usize| sheets[place].title.as_str();
    let line = |sheet: &'a zettel_import::Sheet| (sheet.title.as_str(), sheet.parent.map(title));
    sheets.iter().map(line).collect()
}

fn pages(
    pages: impl IntoIterator<Item = (u32, Option<u32>, &'static str)>,
) -> Vec<(String, Value)> {
    let pages = pages.into_iter();
    pages
        .map(|(number, above, at)| (name(number), page(number, above, at)))
        .collect()
}

#[test]
fn an_archive_says_which_program_has_made_it() -> Result<()> {
    let of = |files: &[(&str, &[u8])]| -> Result<Option<Program>> {
        let archive = Archive::open(Cursor::new(zip(files)?), &Limits::default())?;
        Ok(Program::of(&archive))
    };
    let meta = meta(&json!([]));
    assert_eq!(of(&[("!!!meta.json", &meta)])?, Some(Program::Trilium));
    assert_eq!(of(&[("zettel/export.json", b"{}")])?, Some(Program::Zettel));
    // A note in Trilium can be called like this, and have such a file.
    let both: [(&str, &[u8]); 2] = [("zettel/export.json", b"{}"), ("!!!meta.json", &meta)];
    assert_eq!(of(&both)?, Some(Program::Trilium));
    assert!(Export::open(Cursor::new(zip(&both)?), &Limits::default()).is_ok());
    assert_eq!(
        of(&[("Family/zettel/export.json", b"{}"), ("a.md", b"a")])?,
        None
    );
    Ok(())
}

#[test]
fn the_tree_comes_back_in_its_order() -> Result<()> {
    let of = [
        (5, None, "a2"),
        (1, None, "a1"),
        (3, Some(1), "a3"),
        (2, Some(1), "a4"),
        (4, Some(3), "a1"),
    ];
    let expected = [
        ("Kitchen", None),
        ("Page 1", Some("Kitchen")),
        ("Page 3", Some("Page 1")),
        ("Page 4", Some("Page 3")),
        ("Page 2", Some("Page 1")),
        ("Page 5", Some("Kitchen")),
    ];
    let export = opened(&workspace(), &pages(of))?;
    assert_eq!(tree(&export), expected);
    assert!(export.sheets().iter().all(|sheet| sheet.moved.is_none()));
    let kitchen = &export.sheets()[0];
    assert!(matches!(kitchen.id, SheetId::Space(_)));
    assert_eq!(kitchen.icon.as_ref().map(|icon| icon.as_str()), Some("🍲"));

    // Of one space there are only its pages.
    let space = manifest(json!({ "what": "space", "space_id": uuid(SPACE) }));
    let titles = tree(&opened(&space, &pages(of))?).len();
    assert_eq!(titles, 5);
    // And of one page what is below it: nobody has asked for what was above.
    let one = manifest(json!({ "what": "page", "page_id": uuid(3) }));
    let export = opened(&one, &pages([(3, Some(1), "a3"), (4, Some(3), "a1")]))?;
    assert_eq!(
        tree(&export),
        [("Page 3", None), ("Page 4", Some("Page 3"))]
    );
    assert_eq!(export.sheets()[0].moved, None);
    Ok(())
}

/// No tree that somebody can write loses a page, or has the server go round for ever.
#[test]
fn a_tree_that_cannot_be_is_made_into_one() -> Result<()> {
    let whole = manifest(json!({ "what": "space", "space_id": uuid(SPACE) }));
    let export = opened(
        &whole,
        &pages([
            // Two below each other, one below itself, one below nothing that is there.
            (1, Some(2), "a1"),
            (2, Some(1), "a2"),
            (3, Some(3), "a3"),
            (4, Some(77), "a4"),
        ]),
    )?;
    let found = tree(&export);
    assert_eq!(found.len(), 4);
    assert!(found.contains(&("Page 2", Some("Page 1"))), "{found:?}");
    assert!(found.contains(&("Page 3", None)), "{found:?}");
    let moved = export
        .sheets()
        .iter()
        .filter(|it| it.moved == Some(Moved::ParentMissing));
    assert_eq!(moved.count(), 2, "{found:?}");

    // A thousand levels, and the rest beside the last of them.
    let deep = (1..=1_010).map(|number| (number, (number > 1).then(|| number - 1), "a1"));
    let export = opened(&whole, &pages(deep))?;
    let sheets = export.sheets();
    assert_eq!(sheets.len(), 1_010);
    for (at, sheet) in sheets.iter().enumerate() {
        let expected = (at >= 1_000).then_some(Moved::TooDeep);
        assert_eq!(sheet.moved, expected, "{at}");
        assert_eq!(sheet.parent, at.min(999).checked_sub(1), "{at}");
    }
    Ok(())
}

#[test]
fn a_page_that_cannot_be_read_is_named() -> Result<()> {
    let mut left = workspace();
    left["left_out"] = json!([
        { "why": "gone", "page_id": uuid(8), "title": "Went away", "path": "Went away.md", "file": null },
        { "why": "file_lost", "page_id": uuid(1), "title": "Page 1", "path": "Page 1.md",
          "file": { "id": uuid(50), "name": "map.png" } },
    ]);
    let mut other = page(3, None, "a3");
    // It says that it is another one.
    other["id"] = uuid(1).into();
    let mut found = pages([(1, None, "a1")]);
    found.push((name(2), json!({ "id": uuid(2) })));
    found.push((name(3), other));
    found.push((
        "zettel/pages/notes.txt".to_owned(),
        json!("somebody has put this here"),
    ));
    let export = opened(&left, &found)?;
    let missing: Vec<_> = export
        .missing()
        .iter()
        .map(|it| (it.id.clone(), it.title.as_str(), it.lack))
        .collect();
    assert_eq!(
        missing,
        [
            (uuid(8), "Went away", Lack::Gone),
            (uuid(2), "", Lack::Damaged),
            (uuid(3), "", Lack::Damaged),
        ]
    );
    let sheets = export.sheets();
    assert_eq!((sheets.len(), sheets[1].lost_files), (2, 1));
    assert_eq!(export.unknown_files(), 1);
    Ok(())
}

#[test]
fn what_is_no_export_or_a_later_one_says_so() -> Result<()> {
    let open = |manifest: &Value, limits: &Limits| {
        open_with(archive(manifest, &pages([(1, None, "a1")]))?, limits)
            .map(|_export| ())
            .map_err(anyhow::Error::from)
    };
    let why = |manifest: &Value, limits: &Limits| -> Option<ZettelError> {
        let refused = open(manifest, limits).err()?;
        let refused = refused.downcast_ref();
        let Some(ImportError::Zettel(why)) = refused else {
            return None;
        };
        Some(*why)
    };
    let usual = Limits::default();
    assert_eq!(why(&workspace(), &usual), None);
    for (field, value, expected) in [
        ("version", json!(2), ZettelError::Newer),
        ("doc_schema_version", json!(1_000), ZettelError::Newer),
        ("format", json!("another"), ZettelError::NotRead),
        ("spaces", json!("none"), ZettelError::NotRead),
    ] {
        let mut other = workspace();
        other[field] = value;
        assert_eq!(why(&other, &usual), Some(expected), "{field}");
    }
    assert_eq!(why(&json!([]), &usual), Some(ZettelError::NotRead));

    // And one with more than a server takes.
    for max_held_bytes in [2_000, 1_000] {
        let limits = Limits {
            max_held_bytes,
            ..usual
        };
        let refused = open(&workspace(), &limits).err().context("it is taken")?;
        let refused = refused.downcast_ref::<ImportError>();
        assert!(
            matches!(
                refused,
                Some(ImportError::Meta(
                    MetaError::TooManyNotes { .. } | MetaError::TooManyDetails
                ))
            ),
            "{refused:?}"
        );
    }
    Ok(())
}

fn room(bytes: usize) -> PageRoom {
    PageRoom {
        kept: bytes,
        all: bytes,
        is_last: false,
    }
}

/// A page is read from its own file within the memory that there is, and what is damaged is nothing.
#[test]
fn a_page_is_read_or_there_is_nothing_of_it() -> Result<()> {
    let mut found = pages([(1, None, "a1"), (2, None, "a2")]);
    let blocks = json!({ "id": null, "indent": 0, "content": { "type": "divider" } });
    found[0].1["content"]["blocks"] = vec![blocks; 1_000].into();
    found[1].1["content"]["blocks"] = json!([{ "id": null }]);
    let space = manifest(json!({ "what": "space", "space_id": uuid(SPACE) }));
    let mut export = opened(&space, &found)?;
    let refused = export.page(0, room(10_000));
    assert!(
        matches!(refused, Err(ImportError::NoRoom { .. })),
        "{refused:?}"
    );
    let pieces = export.page(0, room(10 << 20))?.context("nothing of it")?;
    assert_eq!(
        pieces.blocks.map(|blocks| blocks.to_translate().len()),
        Some(1_000)
    );
    assert_eq!(export.page(1, room(10 << 20))?, None);
    assert_eq!(export.page(2, room(10 << 20))?, None);
    Ok(())
}
