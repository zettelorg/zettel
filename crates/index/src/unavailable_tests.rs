//! Files that cannot be opened just now, and files that somebody still reads.

use std::fs;

use time::OffsetDateTime;
use zettel_api::{PageId, UserId};
use zettel_find::{Typing, Vocabulary as _, WordEnd};

use super::damage_tests::{change, open};
use super::tests::{files, id, page, write};
use super::*;
use crate::{Asker, Comments, Filters, Order, People, ReadableLists, ReadableView};

const TOO_MANY_OPEN_FILES: i32 = 24;
const DISK_CANNOT_READ: i32 = 5;

fn view(index: &Index) -> Result<ReadableView, Broken> {
    let lists = ReadableLists::new([zettel_api::AccessListId(id(1))], Comments::Told);
    index.view(&lists, People::default())
}

fn asker() -> Asker {
    Asker {
        user: UserId(id(0)),
        now: OffsetDateTime::UNIX_EPOCH.into(),
        own: std::iter::empty().collect(),
    }
}

fn found(view: &ReadableView) -> Result<Vec<PageId>, Broken> {
    let (filters, asker) = (Filters::default(), asker());
    let mut search = view.search("garden", Typing::InProgress, &filters, &asker)?;
    let mut found = Vec::new();
    while let Some(step) = search.next(found.len())? {
        let candidates = search.find(&step)?.next_candidates()?;
        found.extend(candidates.into_iter().map(|found| found.page));
    }
    Ok(found)
}

fn search(index: &Index) -> Result<Vec<PageId>, Broken> {
    found(&view(index)?)
}

/// An index in `folder` that can read so many times.
fn with_reads(folder: &Path, left: u64) -> (Result<Index, Opened>, Files) {
    let files = Files::open(folder).unwrap();
    files.reads_left().set(left, TOO_MANY_OPEN_FILES);
    (from_files(files.clone()), files)
}

#[test]
fn an_index_that_cannot_be_opened_now_is_not_built_again() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path());
    let mut reads = 0;
    loop {
        match with_reads(folder.path(), reads).0 {
            Ok(index) => {
                assert!(search(&index).is_ok_and(|found| found.len() == 29));
                break;
            }
            Err(Opened::Unavailable(_)) => reads += 1,
            Err(other) => panic!("{reads}: {other:?}"),
        }
    }
    assert!(reads > 20, "{reads}");
}

#[test]
fn a_search_without_open_files_can_be_tried_again() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path());
    let mut reads = 0;
    loop {
        let (index, files) = with_reads(folder.path(), u64::MAX);
        let index = index.unwrap();
        crate::cache::CACHE.clear();
        files.reads_left().set(reads, TOO_MANY_OPEN_FILES);
        let first = search(&index);
        files.reads_left().set(u64::MAX, TOO_MANY_OPEN_FILES);
        assert_eq!(search(&index).unwrap().len(), 29, "{reads}");
        match first {
            Ok(found) => {
                assert_eq!(found.len(), 29);
                break;
            }
            Err(Broken::Unavailable(_)) => reads += 1,
            Err(other) => panic!("{reads}: {other:?}"),
        }
    }
    assert!(reads > 2, "{reads}");
}

/// Wherever a change ends for that, also while files are joined, the index is healthy.
#[test]
fn a_change_without_open_files_can_be_made_again() {
    let mut refused = 0;
    for reads in (0..).step_by(7) {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path());
        let (index, files) = with_reads(folder.path(), u64::MAX);
        let index = index.unwrap();
        files.reads_left().set(reads, TOO_MANY_OPEN_FILES);
        match change(&index) {
            Ok(()) => {}
            Err(Broken::Unavailable(_) | Broken::NotWritten(_)) => refused += 1,
            Err(other) => panic!("{reads}: {other:?}"),
        }
        let is_over = files.reads_left().is_over();
        files.reads_left().set(u64::MAX, TOO_MANY_OPEN_FILES);
        change(&index).unwrap();
        assert_eq!(search(&index).unwrap().len(), 29, "{reads}");
        drop(index);
        assert!(open(folder.path()).is_some(), "{reads}");
        if !is_over {
            break;
        }
    }
    assert!(refused > 5, "{refused}");
}

/// What a disk cannot give back is gone.
#[test]
fn a_disk_that_cannot_read_is_damage() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path());
    let files = Files::open(folder.path()).unwrap();
    files.reads_left().set(9, DISK_CANNOT_READ);
    let opened = from_files(files);
    assert!(matches!(opened, Err(Opened::Rebuild(_))), "{opened:?}");
}

#[test]
fn a_file_that_was_removed_is_damage() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path());
    let index = open(folder.path()).unwrap();
    crate::cache::CACHE.clear();
    for file in files(folder.path()) {
        fs::remove_file(file).unwrap();
    }
    let found = search(&index);
    assert!(matches!(found, Err(Broken::Damaged(_))), "{found:?}");
    // It stays so, for whoever reads something else too.
    let other = index.view(&ReadableLists::new([], Comments::Told), People::default());
    assert!(matches!(other, Err(Broken::Damaged(_))), "{other:?}");
}

/// A view goes on reading files that were joined into others since. They go when it does.
#[test]
fn a_view_keeps_its_files() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path());
    let index = open(folder.path()).unwrap();
    // Which pages are deleted is read as a whole when a view is made.
    let is_kept = |file: &PathBuf| file.extension().is_none_or(|kind| kind != "del");
    let old: Vec<_> = files(folder.path()).into_iter().filter(is_kept).collect();
    let of_then = view(&index).unwrap();
    let mut writer = index.writer().unwrap();
    for number in 0..12 {
        writer.put(&page(number, "Spring")).unwrap();
        writer.commit().unwrap();
    }
    writer.close().unwrap();
    let left = || old.iter().filter(|file| file.exists()).count();
    let gone: Vec<_> = old.iter().filter(|file| !file.exists()).collect();
    assert_eq!(gone, [""; 0]);

    crate::cache::CACHE.clear();
    assert_eq!(of_then.count("garden", WordEnd::Whole), 29);
    let newest = of_then.by_date(&Filters::default(), &asker(), Order::EditedNewest, None, 50);
    assert_eq!(newest.unwrap().len(), 29);
    assert_eq!(found(&of_then).unwrap().len(), 29);
    drop(of_then);
    assert_eq!(
        left(),
        2,
        "only the two lists have names that stay: {old:?}"
    );
}

/// A new index takes the place of an old one while somebody still searches there.
#[test]
fn an_index_is_read_wherever_its_folder_is() {
    let folder = tempfile::tempdir().unwrap();
    let [here, there] = ["here", "there"].map(|name| folder.path().join(name));
    write(&here);
    let index = open(&here).unwrap();
    let of_then = view(&index).unwrap();
    fs::rename(&here, &there).unwrap();
    write(&here);
    change(&open(&here).unwrap()).unwrap();
    crate::cache::CACHE.clear();
    assert_eq!(found(&of_then).unwrap().len(), 29);
    assert_eq!(search(&index).unwrap().len(), 29);
    drop((index, of_then));
    assert!(open(&here).is_some() && open(&there).is_some());
}

/// The program ended while somebody read a file that was not needed any more.
#[test]
fn the_next_writer_removes_what_nobody_needs() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path());
    let left = folder.path().join("0123456789abcdef0123456789abcdef.idx");
    fs::write(&left, "words").unwrap();
    let index = open(folder.path()).unwrap();
    index.writer().unwrap();
    assert!(!left.exists());
    assert_eq!(search(&open(folder.path()).unwrap()).unwrap().len(), 29);
}
