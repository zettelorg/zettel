//! Which page a note has, by its number in the list.

use anyhow::Result;
use zettel_api::PageTitle;
use zettel_import::{Limits, NoteId};
use zettel_test_support::trilium::{TriliumNote, export};

use super::super::blocks::Neighbours as _;
use super::super::trilium::Around;
use super::*;

fn id(id: &str) -> NoteId {
    NoteId::parse(id).unwrap()
}

/// Of the three notes in each other, the second is no page.
fn stored(ids: &str) -> (ImportPlaces, [PageId; 2]) {
    let pages = [PageId::generate(), PageId::generate()];
    let place = |ordinal, page, parent: Option<u32>| NotePlace {
        ordinal: ItemOrdinal(ordinal),
        page,
        parent: parent.map(ItemOrdinal),
    };
    let stored = ImportPlaces {
        places: vec![place(0, pages[0], None), place(2, pages[1], Some(0))],
        fingerprint: Sha256::digest(ids).to_vec(),
    };
    (stored, pages)
}

fn opened() -> Result<Source<std::io::Cursor<Vec<u8>>>> {
    let inner = TriliumNote::text("c", "C", "");
    let middle = TriliumNote::other("b", "B", "canvas").child(inner);
    let notes = [TriliumNote::text("a", "A", "").child(middle)];
    let zip = std::io::Cursor::new(export(&notes)?);
    Ok(Source::open(zip, &Limits::default(), &|| false)?)
}

#[test]
fn a_link_leads_to_the_page_of_its_note_or_of_an_earlier_one() -> Result<()> {
    let export = opened()?;
    let Source::Trilium(notes) = &export else {
        anyhow::bail!("it is taken for the export of another program");
    };
    let tree = notes.tree();
    let (stored, [first, last]) = stored("a c");
    let before = PageId::generate();
    // What this export has counts more than what an earlier one had.
    let earlier = ["before", "a"].map(|note| (note.to_owned(), before));
    let places = Places::new(&export, stored, earlier.into())?;
    let around = Around {
        tree,
        places: &places,
    };
    let page = |note| around.page(&id(note));
    assert_eq!(page("a"), Some(first));
    assert_eq!(page("b"), None);
    assert_eq!(page("c"), Some(last));
    assert_eq!(page("before"), Some(before));
    assert_eq!(page("nobody"), None);
    let title = around.title(&id("c"));
    assert_eq!(title.as_ref().map(PageTitle::as_str), Some("C"));
    assert_eq!(around.title(&id("before")), None);
    let root = PageId::generate();
    assert_eq!(places.above(ItemOrdinal(2), root), [first, root]);
    assert_eq!(places.above(ItemOrdinal(0), root), [root]);
    Ok(())
}

/// Another version of the server may count them in another way. Every link would lead to another page then.
#[test]
fn an_export_that_is_counted_in_another_way_is_not_gone_on_with() -> Result<()> {
    let export = opened()?;
    for ids in ["a b", "c a", "a", ""] {
        let places = Places::new(&export, stored(ids).0, Vec::new());
        assert!(places.is_err(), "{ids}");
    }
    Ok(())
}
