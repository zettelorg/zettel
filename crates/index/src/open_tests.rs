use std::fs;
use std::path::{Path, PathBuf};

use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{AccessListId, PageId, SpaceId};
use zettel_find::Typing;

use super::*;
use crate::broken::Cause;
use crate::testing::{no_panic, panic_after};
use crate::{Asker, Comments, Coverage, Filters, Page, People, ReadableLists, Version};

pub(super) fn id(number: u32) -> Uuid {
    Uuid::from_u128(number.into())
}

pub(super) fn page(number: u32, title: &str) -> Page<'_> {
    let now = OffsetDateTime::UNIX_EPOCH.into();
    Page {
        id: PageId(id(number)),
        version: Version(id(number + 100)),
        list: AccessListId(id(1)),
        space: SpaceId(id(1)),
        parent: None,
        author: None,
        tags: &[],
        edited: now,
        created: now,
        title,
        names: &[],
        body: &[],
        comments: &[],
        comments_given: Coverage::Whole,
    }
}

/// An index with two segments, one of them with a deleted page.
pub(super) fn write(folder: &Path) {
    let index = Index::create(folder).unwrap();
    let mut writer = index.writer().unwrap();
    for number in 0..20 {
        writer.put(&page(number, "Winter garden")).unwrap();
    }
    writer.commit().unwrap();
    for number in 20..30 {
        writer.put(&page(number, "Summer garden")).unwrap();
    }
    writer.remove(PageId(id(3))).unwrap();
    writer.commit().unwrap();
    writer.close().unwrap();
}

fn reason(folder: &Path) -> Option<RebuildReason> {
    match Index::open(folder) {
        Opened::Ready(index) => {
            assert_eq!(index.stored().unwrap().len(), 29);
            None
        }
        Opened::Rebuild(reason) => Some(reason),
        Opened::Unavailable(cause) => panic!("{cause:?}"),
    }
}

/// Every file of the index but the locks, by what it is.
pub(super) fn files(folder: &Path) -> Vec<PathBuf> {
    let files = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path());
    let mut files: Vec<_> = files
        .filter(|file| file.extension().is_none_or(|extension| extension != "lock"))
        .collect();
    files.sort();
    files
}

#[test]
fn a_whole_index_is_opened() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path());
    assert_eq!(reason(folder.path()), None);
    let kinds = ["term", "idx", "pos", "fast", "store", "del"];
    for kind in kinds {
        let is_kind = |file: &PathBuf| file.extension().is_some_and(|extension| extension == kind);
        assert!(files(folder.path()).iter().any(is_kind), "no .{kind}");
    }
}

#[test]
fn where_there_is_no_index_one_is_made() {
    let folder = tempfile::tempdir().unwrap();
    assert_eq!(
        reason(&folder.path().join("nowhere")),
        Some(RebuildReason::Missing)
    );
    assert_eq!(reason(folder.path()), Some(RebuildReason::Missing));
}

#[test]
fn an_index_that_was_never_filled_is_made_again() {
    let folder = tempfile::tempdir().unwrap();
    drop(Index::create(folder.path()).unwrap());
    assert_eq!(reason(folder.path()), Some(RebuildReason::Unreadable));
}

/// Stores an index whose commit says something else.
fn write_stamped(folder: &Path, payload: Option<&str>) {
    write(folder);
    let sealed = Files::open(folder).unwrap();
    let meta = sealed.atomic_read(Path::new(META)).unwrap();
    let mut meta: serde_json::Value = serde_json::from_slice(&meta).unwrap();
    meta["payload"] = payload.into();
    sealed
        .atomic_write(Path::new(META), &serde_json::to_vec(&meta).unwrap())
        .unwrap();
}

#[test]
fn an_index_of_another_version_is_outdated() {
    let ours = Stamp::OURS.written().unwrap();
    let other = |field: &str| {
        let mut stamp: serde_json::Value = serde_json::from_str(&ours).unwrap();
        stamp[field] = (stamp[field].as_i64().unwrap() - 1).into();
        stamp.to_string()
    };
    for (payload, expected) in [
        (Some(ours.as_str()), None),
        (
            Some(other("format").as_str()),
            Some(RebuildReason::Outdated),
        ),
        (
            Some(other("analyzer").as_str()),
            Some(RebuildReason::Outdated),
        ),
        (Some("{"), Some(RebuildReason::Unreadable)),
        (None, Some(RebuildReason::Unreadable)),
    ] {
        let folder = tempfile::tempdir().unwrap();
        write_stamped(folder.path(), payload);
        assert_eq!(reason(folder.path()), expected, "{payload:?}");
    }
}

#[test]
fn a_missing_file_is_noticed() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path());
    for file in files(folder.path()) {
        let content = fs::read(&file).unwrap();
        fs::remove_file(&file).unwrap();
        let expected = if file.ends_with(META) {
            RebuildReason::Missing
        } else {
            RebuildReason::Damaged
        };
        assert_eq!(reason(folder.path()), Some(expected), "{file:?}");
        fs::write(&file, content).unwrap();
    }
    assert_eq!(reason(folder.path()), None);
}

/// One bit anywhere. Both lists of files are read completely, of the others the places where most depends
/// on one byte: the first and the last ones, with the checksum among them.
#[test]
fn a_changed_byte_is_noticed_in_every_file() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path());
    for file in files(folder.path()) {
        let content = fs::read(&file).unwrap();
        let step = (content.len() / 150).max(1);
        let ends =
            (0..content.len().min(40)).chain(content.len().saturating_sub(150)..content.len());
        for at in (0..content.len()).step_by(step).chain(ends) {
            let mut changed = content.clone();
            changed[at] ^= 1 << (at % 8);
            fs::write(&file, &changed).unwrap();
            assert!(reason(folder.path()).is_some(), "byte {at} of {file:?}");
        }
        fs::write(&file, content).unwrap();
    }
    assert_eq!(reason(folder.path()), None);
}

#[test]
fn a_file_that_was_cut_off_is_noticed() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path());
    for file in files(folder.path()) {
        let content = fs::read(&file).unwrap();
        for length in [
            0,
            1,
            7,
            content.len() / 2,
            content.len() - 40,
            content.len() - 1,
        ] {
            fs::write(&file, &content[..length]).unwrap();
            assert!(
                reason(folder.path()).is_some(),
                "{length} bytes of {file:?}"
            );
        }
        fs::write(&file, content).unwrap();
    }
}

/// Tantivy's own check says that all is well then.
#[test]
fn a_list_without_some_files_is_noticed() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path());
    let sealed = Files::open(folder.path()).unwrap();
    let list = Path::new(".managed.json");
    let all: Vec<String> = serde_json::from_slice(&sealed.atomic_read(list).unwrap()).unwrap();
    for missing in &all {
        let less: Vec<&String> = all.iter().filter(|file| *file != missing).collect();
        sealed
            .atomic_write(list, &serde_json::to_vec(&less).unwrap())
            .unwrap();
        let own = tantivy::Index::open(sealed.clone())
            .unwrap()
            .validate_checksum()
            .unwrap();
        assert!(own.is_empty());
        // It is needless to have this one in the list.
        let expected = (missing != META).then_some(RebuildReason::Damaged);
        assert_eq!(reason(folder.path()), expected, "{missing}");
    }
}

#[test]
fn a_panic_is_an_error_wherever_it_happens() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path());
    let Opened::Ready(index) = Index::open(folder.path()) else {
        panic!("it is whole");
    };
    let search = || -> Result<usize, Broken> {
        let lists = ReadableLists::new([AccessListId(id(1))], Comments::Told);
        let view = index.view(&lists, People::default())?;
        let asker = Asker {
            user: zettel_api::UserId(id(1)),
            now: OffsetDateTime::UNIX_EPOCH.into(),
            own: std::iter::empty().collect(),
        };
        let mut search = view.search(
            "wintre gard",
            Typing::InProgress,
            &Filters::default(),
            &asker,
        )?;
        let mut found = 0;
        while let Some(step) = search.next(found)? {
            found += search.find(&step)?.next_candidates()?.len();
        }
        Ok(found)
    };
    let found = search().unwrap();
    assert!(found > 0);
    let mut panics = 0;
    loop {
        panic_after(panics);
        match search() {
            Err(Broken::Damaged(Cause::Panic(text))) => assert_eq!(text, "as the test wants it"),
            Err(other) => panic!("{other:?}"),
            Ok(again) => {
                assert_eq!(again, found);
                break;
            }
        }
        panics += 1;
    }
    // Making the view, reading the words, each step and each of its results.
    assert!(panics > 12, "{panics}");

    no_panic();
    let mut writer = index.writer().unwrap();
    panic_after(0);
    let put = writer.put(&page(1, "Spring"));
    assert!(matches!(put, Err(Broken::Damaged(Cause::Panic(_)))));
    panic_after(0);
    assert!(matches!(
        writer.commit(),
        Err(Broken::Damaged(Cause::Panic(_)))
    ));
    panic_after(0);
    assert_eq!(reason(folder.path()), Some(RebuildReason::Unreadable));
}
