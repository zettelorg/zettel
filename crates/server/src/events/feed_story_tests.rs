//! Pages that move about at random, and access that changes at any time.

use proptest::prelude::*;
use proptest::test_runner::TestRunner;

use super::*;

const PAGES: usize = 3;

/// What happens to a few pages, and when the access of the reader changes. `None` is the trash.
#[derive(Debug, Clone)]
struct Story {
    starts: Vec<Option<List>>,
    moves: Vec<(usize, Option<List>)>,
    access_changes_at: Option<usize>,
}

fn story() -> impl Strategy<Value = Story> {
    let places: Vec<_> = LISTS.into_iter().map(Some).chain([None]).collect();
    let place = move || prop::sample::select(places.clone());
    (
        prop::collection::vec(place(), PAGES),
        prop::collection::vec((0..PAGES, place()), 1..8),
        prop::option::of(0..8usize),
    )
        .prop_map(|(starts, moves, at)| Story {
            starts,
            access_changes_at: at.map(|at| at % (moves.len() + 1)),
            moves,
        })
}

/// One page, as somebody sees it who is the reader and looks after every step.
#[derive(Debug)]
struct Watched {
    id: PageId,
    place: Option<List>,
    was_seen: bool,
    has_moved: bool,
}

impl Watched {
    fn is_seen(&self, has_access_changed: bool) -> bool {
        self.place.is_some_and(|list| {
            if has_access_changed {
                list.reads_after()
            } else {
                list.reads_before()
            }
        })
    }
}

/// Plays a story by hand, and returns what was committed.
fn play(rig: &Rig, story: &Story, pages: &mut [Watched]) -> Vec<Vec<WorkspaceSignal>> {
    let mut commits = Vec::new();
    let mut has_changed = false;
    for step in 0..=story.moves.len() {
        if story.access_changes_at == Some(step) {
            has_changed = true;
            commits.push(vec![touching(rig)]);
        }
        if let Some((n, to)) = story.moves.get(step).copied() {
            commits.extend(go(rig, &mut pages[n], to));
        }
        for page in pages.iter_mut() {
            page.was_seen |= page.is_seen(has_changed);
        }
    }
    commits
}

fn go(rig: &Rig, page: &mut Watched, to: Option<List>) -> Option<Vec<WorkspaceSignal>> {
    if page.place.is_none() && to.is_none() {
        return None;
    }
    let signal = rig.moved(page.place, to, vec![page.id]);
    (page.place, page.has_moved) = (to, true);
    Some(vec![signal])
}

/// The pages that the events name: as changed, and as removed.
fn named(told: &[WorkspaceEvent]) -> (Vec<PageId>, Vec<PageId>) {
    let (mut changed, mut removed) = (Vec::new(), Vec::new());
    for event in told {
        if let WorkspaceEvent::PagesChanged { page_ids } = event {
            changed.extend(page_ids);
        }
        if let WorkspaceEvent::PagesRemoved { page_ids } = event {
            removed.extend(page_ids);
        }
    }
    (changed, removed)
}

fn check(rig: &Rig, story: &Story) -> Result<(), TestCaseError> {
    let start = |place: &Option<List>| Watched {
        id: PageId::generate(),
        place: *place,
        was_seen: false,
        has_moved: false,
    };
    let mut pages: Vec<Watched> = story.starts.iter().map(start).collect();
    for page in &mut pages {
        page.was_seen = page.is_seen(false);
    }
    let commits = play(rig, story, &mut pages);
    let has_changed = story.access_changes_at.is_some();
    let told = if has_changed {
        rig.told_after(commits)
    } else {
        rig.told(commits)
    };
    let (changed, removed) = named(&told);
    let drops_what_is_gone = told.contains(&WorkspaceEvent::AccessChanged);
    // Without a name, it fetches the tree.
    let refetches = told.contains(&WorkspaceEvent::TreeChanged)
        || (drops_what_is_gone && changed.is_empty() && removed.is_empty());
    for page in &pages {
        let (is_changed, is_removed) = (changed.contains(&page.id), removed.contains(&page.id));
        prop_assert!(
            page.was_seen || !(is_changed || is_removed),
            "it leaks: {told:?}"
        );
        let is_seen = page.is_seen(has_changed) && page.has_moved;
        let is_gone = page.was_seen && !page.is_seen(has_changed) && page.has_moved;
        prop_assert!(refetches || is_changed == is_seen, "{told:?}");
        prop_assert!(
            refetches || drops_what_is_gone || is_removed == is_gone,
            "{told:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn whatever_happens_no_hidden_page_is_named_and_no_change_is_lost() -> Result<()> {
    let rig = Rig::new().await?;
    let config = ProptestConfig::default();
    let mut runner = TestRunner::new(ProptestConfig {
        cases: config.cases.saturating_mul(8),
        failure_persistence: None,
        ..config
    });
    runner.run(&story(), |story| check(&rig, &story))?;
    rig.test_db.close().await
}
