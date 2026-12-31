//! What is stored, and what is left after a change.

use std::collections::BTreeMap;

use zettel_api::PageId;
use zettel_find::Typing;
use zettel_index::{Broken, Filters, Index, Opened, People, Size};

use crate::support::{Sheet, asker, id, index, lists};

/// The pages with a text in any form, by all steps that find something.
fn found(index: &Index, text: &str) -> Vec<u32> {
    let view = index.view(&lists([0]), People::default()).unwrap();
    let (filters, asker) = (Filters::default(), asker(0));
    let search = view.search(text, Typing::Finished, &filters, &asker);
    let mut search = search.unwrap();
    let mut found = Vec::new();
    while let Some(step) = search.next(100).unwrap() {
        let candidates = search.find(&step).unwrap().next_candidates().unwrap();
        found.extend(candidates.iter().map(|candidate| number(candidate.page)));
    }
    found.sort_unstable();
    found.dedup();
    found
}

fn number(PageId(page): PageId) -> u32 {
    u32::try_from(page.as_u128()).unwrap()
}

fn versions(index: &Index) -> BTreeMap<u32, u128> {
    let versions = index.stored().unwrap();
    let count = versions.len();
    let versions = versions
        .into_iter()
        .map(|it| (number(it.page), it.version.0.as_u128()));
    let versions: BTreeMap<_, _> = versions.collect();
    assert_eq!(versions.len(), count, "a page is there twice");
    versions
}

#[test]
fn a_page_that_is_written_again_is_there_once() {
    let index = index(
        &[Sheet::new(1, "Winter garden"), Sheet::new(2, "Garden")],
        2,
    );
    let mut writer = index.writer().unwrap();
    for (version, title) in [(1, "Autumn"), (2, "Summer garden")] {
        Sheet {
            version,
            ..Sheet::new(1, title)
        }
        .put(&mut writer);
    }
    // Nothing is there before it is stored.
    assert_eq!(versions(&index), BTreeMap::from([(1, 0), (2, 0)]));
    assert_eq!(found(&index, "winter"), [1]);
    writer.commit().unwrap();
    assert_eq!(versions(&index), BTreeMap::from([(1, 2), (2, 0)]));
    assert_eq!(found(&index, "garden"), [1, 2]);
    assert_eq!(found(&index, "winter"), [0; 0]);
    assert_eq!(found(&index, "autumn"), [0; 0]);
}

#[test]
fn a_page_that_is_removed_is_gone() {
    let index = index(
        &[Sheet::new(1, "Winter garden"), Sheet::new(2, "Garden")],
        1,
    );
    let mut writer = index.writer().unwrap();
    writer.remove(PageId(id(1))).unwrap();
    writer.remove(PageId(id(77))).unwrap();
    writer.commit().unwrap();
    assert_eq!(found(&index, "garden"), [2]);
    assert_eq!(versions(&index).len(), 1);
    assert_eq!(index.size().unwrap().pages, 1);
}

/// Dropping the writer waits until the files are joined and the old ones are removed, and shows nobody the new ones.
#[test]
fn the_size_can_be_asked_for_after_the_files_were_joined() {
    let pages = [Sheet::new(1, "Winter garden"), Sheet::new(2, "Garden")];
    let folder = tempfile::tempdir().unwrap();
    for index in [
        Index::create(folder.path()).unwrap(),
        Index::in_memory().unwrap(),
    ] {
        let mut writer = index.writer().unwrap();
        for page in &pages {
            page.put(&mut writer);
        }
        writer.commit().unwrap();
        writer.remove(PageId(id(1))).unwrap();
        writer.commit().unwrap();
        drop(writer);
        assert_eq!(index.size().unwrap().pages, 1);
        assert_eq!(found(&index, "garden"), [2]);
    }
}

#[test]
fn a_view_stays_as_it_was_made() {
    let index = index(&[Sheet::new(1, "Winter garden")], 1);
    let view = index.view(&lists([0]), People::default()).unwrap();
    let mut writer = index.writer().unwrap();
    writer.remove(PageId(id(1))).unwrap();
    writer.commit().unwrap();
    let (filters, asker) = (Filters::default(), asker(0));
    let mut search = view
        .search("garden", Typing::Finished, &filters, &asker)
        .unwrap();
    let step = search.next(0).unwrap().unwrap();
    assert_eq!(
        search.find(&step).unwrap().next_candidates().unwrap().len(),
        0,
        "no title is just that"
    );
    let step = search.next(0).unwrap().unwrap();
    assert_eq!(
        search.find(&step).unwrap().next_candidates().unwrap().len(),
        1
    );
}

#[test]
fn what_was_stored_is_there_after_opening_it_again() {
    let folder = tempfile::tempdir().unwrap();
    {
        let index = Index::create(folder.path()).unwrap();
        let mut writer = index.writer().unwrap();
        // An empty workspace has an index too.
        writer.commit().unwrap();
        Sheet::new(1, "Winter garden").put(&mut writer);
        writer.commit().unwrap();
        // As in a crash: this is never stored.
        Sheet::new(2, "Summer garden").put(&mut writer);
    }
    let Opened::Ready(index) = Index::open(folder.path()) else {
        panic!("nothing is wrong with it");
    };
    assert_eq!(found(&index, "garden"), [1]);
    let Size { pages, bytes } = index.size().unwrap();
    assert_eq!(pages, 1);
    assert!(bytes > 100);
    let mut writer = index.writer().unwrap();
    Sheet::new(3, "Garden").put(&mut writer);
    writer.commit().unwrap();
    assert_eq!(found(&index, "garden"), [1, 3]);
}

#[test]
fn there_is_one_index_in_a_folder_and_one_writer() {
    let folder = tempfile::tempdir().unwrap();
    let index = Index::create(folder.path()).unwrap();
    assert!(matches!(
        Index::create(folder.path()),
        Err(Broken::NotWritten(_))
    ));
    let writer = index.writer().unwrap();
    assert!(matches!(index.writer(), Err(Broken::NotWritten(_))));
    drop(writer);
    index.writer().unwrap();
}

#[test]
fn a_very_long_page_is_found_by_its_last_words() {
    let text = format!("{} zebra crossing", "stripes ".repeat(120_000));
    let long = Sheet {
        blocks: vec![String::new(), text],
        ..Sheet::new(1, "Africa")
    };
    // A word may have any length as well.
    let word = "x".repeat(100_000);
    let wide = Sheet::new(2, &format!("{word} narrow"));
    let index = index(&[long, wide], 1);
    assert_eq!(found(&index, "\"zebra crossing\""), [1]);
    assert_eq!(found(&index, "\"crossing zebra\""), [0; 0]);
    assert_eq!(found(&index, "narrow"), [2]);
    assert_eq!(found(&index, &format!("{word} narrow")), [2]);
}

/// A new index is put in the place of an old one, which is still searched. Writing in the old one would remove the
/// files of the new one.
#[test]
fn an_index_whose_place_another_one_has_is_not_written() {
    let home = tempfile::TempDir::new().unwrap();
    let [place, next, old] = ["index", "next", "old"].map(|name| home.path().join(name));
    let make = |folder: &std::path::Path, title| {
        let index = Index::create(folder).unwrap();
        let mut writer = index.writer().unwrap();
        Sheet::new(1, title).put(&mut writer);
        writer.commit().unwrap();
        writer.close().unwrap();
        index
    };
    let before = make(&place, "Winter");
    drop(make(&next, "Summer"));
    assert!(before.writer().is_ok());
    std::fs::rename(&place, &old).unwrap();
    assert!(
        matches!(before.writer(), Err(Broken::Elsewhere)),
        "nothing is there"
    );
    std::fs::rename(&next, &place).unwrap();
    assert!(matches!(before.writer(), Err(Broken::Elsewhere)));
    assert_eq!(found(&before, "winter"), [1]);
    let Opened::Ready(now) = Index::open(&place) else {
        panic!("the new one is damaged");
    };
    assert_eq!(found(&now, "summer"), [1]);
    assert!(now.writer().is_ok());
}
