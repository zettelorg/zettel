use std::os::unix::fs::{PermissionsExt as _, symlink};

use tempfile::TempDir;

use super::*;

fn try_take(cache: &Path) -> anyhow::Result<Option<Folder>> {
    Folder::try_take(cache)
}

fn mode(folder: &Path) -> u32 {
    fs::metadata(folder).unwrap().mode() & 0o777
}

#[test]
fn a_folder_is_made_for_this_server_alone() {
    let home = TempDir::new().unwrap();
    let cache = home.path().join("some/where/zettel");
    let folder = try_take(&cache).unwrap().unwrap();
    assert_eq!((mode(&cache), mode(&folder.path)), (0o700, 0o700));
    // Not while this one has it, and then again with what is in it.
    assert!(try_take(&cache).unwrap().is_none());
    fs::create_dir(folder.path.join("kept")).unwrap();
    drop(folder);
    let folder = try_take(&cache).unwrap().unwrap();
    assert!(folder.path.join("kept").exists());
}

#[test]
fn one_that_others_could_have_a_part_in_is_refused() {
    let home = TempDir::new().unwrap();
    let make = |name: &str, mode: u32| {
        let folder = home.path().join(name);
        fs::create_dir(&folder).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap();
        folder
    };
    let own = make("own", 0o700);
    symlink(&own, home.path().join("link")).unwrap();
    fs::write(home.path().join("file"), "").unwrap();
    make("inner", 0o700);
    let inner = make("inner/search", 0o750);
    let refused = [
        make("read", 0o744),
        make("entered", 0o711),
        make("group", 0o770),
        home.path().join("link"),
        home.path().join("file"),
        inner.parent().unwrap().to_owned(),
        // Of somebody else, unless the tests are run by root.
        PathBuf::from("/proc"),
    ];
    for cache in refused {
        let taken = try_take(&cache);
        assert!(taken.is_err(), "{}: {taken:?}", cache.display());
    }
    assert!(try_take(&own).unwrap().is_some());
}

#[test]
fn what_belongs_to_no_workspace_or_is_not_finished_goes() {
    let home = TempDir::new().unwrap();
    let folder = try_take(&home.path().join("zettel")).unwrap().unwrap();
    let [here, gone] = [WorkspaceId::generate(), WorkspaceId::generate()];
    for workspace in [here, gone] {
        let index = folder.index(workspace);
        for part in [&index.current, &index.next, &index.old] {
            fs::create_dir(part).unwrap();
            fs::write(part.join("meta.json"), "{}").unwrap();
        }
    }
    folder.tidy(&[here]).unwrap();
    let left = fs::read_dir(&folder.path).unwrap();
    let mut left: Vec<_> = left.map(|entry| entry.unwrap().file_name()).collect();
    left.sort_unstable();
    assert_eq!(left, [here.0.to_string().as_str(), "lock"]);

    let index = folder.index(here);
    fs::create_dir(&index.next).unwrap();
    index.swap(&Ended::never_began()).unwrap();
    assert!(!index.current.join("meta.json").exists(), "the old one");
    assert!(!index.next.exists() && !index.old.exists());
    index.clear().unwrap();
    index.clear().unwrap();
    assert!(!index.current.exists());

    // Somebody deletes the whole cache while the server runs. It is not left open to others afterwards.
    fs::remove_dir_all(home.path().join("zettel")).unwrap();
    IndexFolder::prepare(&index.current).unwrap();
    assert_eq!(
        (mode(&home.path().join("zettel")), mode(&folder.path)),
        (0o700, 0o700)
    );
}

#[tokio::test(start_paused = true)]
async fn it_is_taken_when_the_server_before_this_one_is_gone() {
    let home = TempDir::new().unwrap();
    let cache = home.path().join("zettel");
    let before = Folder::take(cache.clone()).await.unwrap();
    assert!(Folder::take(cache.clone()).await.is_err());
    let next = Folder::take(cache);
    let (next, ()) = tokio::join!(next, async {
        tokio::time::sleep(PAUSE * 3).await;
        drop(before);
    });
    next.unwrap();
}
