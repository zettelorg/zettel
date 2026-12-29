use std::os::unix::fs::symlink;

use tempfile::TempDir;
use zettel_test_support::passes;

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
    let open_to_others = [
        make("read", 0o744),
        make("entered", 0o711),
        make("group", 0o770),
    ];
    let mut refused = vec![
        home.path().join("link"),
        home.path().join("file"),
        PathBuf::from("/proc"),
    ];
    // What root makes counts as provided by root, and in some containers root runs the tests. The next test has the rule itself.
    if fs::metadata(home.path()).unwrap().uid() != 0 {
        refused.extend(open_to_others);
    }
    for cache in refused {
        let taken = try_take(&cache);
        assert!(taken.is_err(), "{}: {taken:?}", cache.display());
    }
    assert!(try_take(&own).unwrap().is_some());
}

/// Such as an `emptyDir` in Kubernetes. A test cannot make one of root, but `scripts/ci/image-smoke.sh` does.
#[test]
fn one_that_root_has_provided_is_taken_whoever_can_write_there() {
    const ME: u32 = 65532;
    for (owner, mode, is_fine) in [
        (ME, 0o700, true),
        (ME, 0o2700, true),
        (ME, 0o770, false),
        (0, 0o2777, true),
        (0, 0o2775, true),
        (0, 0o755, true),
        (1000, 0o700, false),
        (1000, 0o2775, false),
    ] {
        let found = is_trusted(Found { owner, mode }, ME);
        assert_eq!(found.is_ok(), is_fine, "{owner} {mode:o}: {found:?}");
    }
}

/// Kubernetes may open what is in a volume to its group when it hands it out again.
#[test]
fn the_folder_of_the_indexes_is_closed_again() {
    let home = TempDir::new().unwrap();
    let folder = try_take(&home.path().join("zettel")).unwrap().unwrap();
    fs::create_dir(folder.path.join("kept")).unwrap();
    let path = folder.path.clone();
    drop(folder);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o2770)).unwrap();
    let folder = try_take(&home.path().join("zettel")).unwrap().unwrap();
    assert_eq!(mode(&path), 0o700);
    assert!(folder.path.join("kept").exists());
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
        passes(PAUSE * 3).await;
        drop(before);
    });
    next.unwrap();
}
