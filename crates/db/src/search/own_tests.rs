use zettel_api::{AccessListId, WorkspaceRole};

use super::*;
use crate::{Committed, PageSet};

struct Stage {
    db: Db,
    ana: Scope,
    ben: Scope,
}

impl Stage {
    fn new() -> Self {
        let pool = zettel_test_support::unreachable_pool().unwrap();
        let workspace = WorkspaceId::generate();
        let person = || Scope::newcomer(workspace, UserId::generate(), WorkspaceRole::Member);
        Self {
            db: Db::from_pool(pool),
            ana: person(),
            ben: person(),
        }
    }

    fn workspace(&self) -> WorkspaceId {
        self.ana.workspace_id()
    }

    /// `who` has made these pages.
    fn makes(&self, who: &Scope, page_ids: Vec<PageId>) {
        let after = AccessListId::generate();
        let made = PageSet::Appeared { after, page_ids };
        let committed = Committed::Workspace {
            id: who.workspace_id(),
            signals: vec![WorkspaceSignal::Pages(made)],
        };
        let asked_by = AskedBy::Account(who.user_id());
        self.db.hub.announce(committed, asked_by);
    }

    fn types(&self, who: &Scope, page: PageId, to: Written) {
        let mut noted = self.db.hub.moves.noted();
        let who = (who.workspace_id(), who.user_id());
        noted.own.add(who, page, Lacks::Text(to));
        noted.own.keep_within_bounds();
    }

    /// The server has stored the text of a page for search, and says so.
    fn projects(&self, page: PageId) {
        let committed = Committed::Workspace {
            id: self.workspace(),
            signals: vec![WorkspaceSignal::BodyProjected(page)],
        };
        self.db.hub.announce(committed, AskedBy::Nobody);
    }

    fn is_stored(&self, page: PageId, up_to: Written) {
        let mut noted = self.db.hub.moves.noted();
        let workspace = self.workspace();
        noted
            .own
            .update(workspace, &[page], |lacks| lacks.is_stored(up_to));
    }

    fn of(&self, who: &Scope) -> usize {
        self.db.hub.moves.noted().own.of(who).len()
    }
}

fn pages(count: usize) -> Vec<PageId> {
    std::iter::repeat_with(PageId::generate)
        .take(count)
        .collect()
}

fn written(generation: u32, seq: u32) -> Written {
    Written::new(Generation::new(generation), LogSeq::new(seq))
}

#[tokio::test(start_paused = true)]
async fn a_page_is_remembered_for_whoever_changed_it_until_it_was_read_after_that() {
    let stage = Stage::new();
    let made = pages(1);
    let before = stage.db.mark();
    stage.makes(&stage.ana, made.clone());
    assert_eq!((stage.of(&stage.ana), stage.of(&stage.ben)), (1, 0));
    // It was read before, and that is only stored now.
    stage.db.have_settled(stage.workspace(), &made, before);
    assert_eq!(stage.of(&stage.ana), 1);
    let elsewhere = WorkspaceId::generate();
    stage.db.have_settled(elsewhere, &made, stage.db.mark());
    assert_eq!(stage.of(&stage.ana), 1);
    stage
        .db
        .have_settled(stage.workspace(), &made, stage.db.mark());
    assert_eq!(stage.of(&stage.ana), 0);

    // An index that was compared lacks whatever its keeper says that it lacks.
    stage.makes(&stage.ana, made);
    stage.db.have_compared(stage.workspace(), [], before);
    assert_eq!(stage.of(&stage.ana), 1);
    let now = stage.db.mark();
    stage.db.have_compared(stage.workspace(), [], now);
    assert_eq!(stage.of(&stage.ana), 0);
}

#[tokio::test(start_paused = true)]
async fn a_text_is_waited_for_until_it_is_stored_for_search_and_read() {
    let stage = Stage::new();
    let page = PageId::generate();
    let read = || {
        let now = stage.db.mark();
        stage.db.have_settled(stage.workspace(), &[page], now);
        stage.of(&stage.ana)
    };
    stage.types(&stage.ana, page, written(1, 3));
    stage.types(&stage.ana, page, written(1, 2));
    assert_eq!(read(), 1, "the index has read what was there before");
    stage.projects(page);
    stage.is_stored(page, written(1, 2));
    assert_eq!(read(), 1, "this is not all of it");
    stage.projects(page);
    stage.is_stored(page, written(1, 3));
    assert_eq!(stage.of(&stage.ana), 1, "nobody has read it");
    assert_eq!(read(), 0);

    // An edit that changes no word is announced to nobody.
    stage.types(&stage.ana, page, written(1, 4));
    stage.is_stored(page, written(2, 1));
    assert_eq!(stage.of(&stage.ana), 0);
    // And what others have typed is nothing to wait for.
    stage.types(&stage.ben, page, written(2, 2));
    stage.projects(page);
    assert_eq!((stage.of(&stage.ana), stage.of(&stage.ben)), (0, 1));
}

#[tokio::test(start_paused = true)]
async fn whoever_waits_is_told_as_soon_as_it_was_read() {
    let stage = Stage::new();
    let [mine, others] = [pages(2), pages(1)];
    stage.makes(&stage.ana, mine.clone());
    stage.makes(&stage.ben, others.clone());
    let wanted = mine.iter().copied().collect();
    let mut waiting = Box::pin(stage.db.own_changes_read(&stage.ana, &wanted));
    assert!(futures_util::poll!(&mut waiting).is_pending());
    let now = stage.db.mark();
    stage.db.have_settled(stage.workspace(), &others, now);
    stage.db.have_settled(stage.workspace(), &mine[..1], now);
    assert!(futures_util::poll!(&mut waiting).is_pending());
    // What they change meanwhile was not there when they asked.
    stage.makes(&stage.ana, pages(1));
    stage.db.have_settled(stage.workspace(), &mine[1..], now);
    assert!(futures_util::poll!(&mut waiting).is_ready());
}

#[tokio::test(start_paused = true)]
async fn what_is_remembered_has_an_end_and_is_never_much() {
    let stage = Stage::new();
    stage.makes(&stage.ana, pages(1));
    tokio::time::advance(KEPT / 2).await;
    stage.makes(&stage.ana, pages(1));
    tokio::time::advance(KEPT / 2).await;
    assert_eq!(stage.of(&stage.ana), 1);
    // The old one is not only not shown: it is gone.
    stage.makes(&stage.ben, pages(1));
    let all = || {
        let noted = stage.db.hub.moves.noted();
        noted.own.people.values().map(HashMap::len).sum::<usize>()
    };
    assert_eq!(all(), 2);

    // Too much of one person, and of all together. The numbers are others in tests.
    stage.makes(&stage.ana, pages(MOST));
    assert_eq!((stage.of(&stage.ana), stage.of(&stage.ben)), (0, 1));
    stage.makes(&stage.ana, pages(MOST));
    stage.makes(&stage.ben, pages(MOST_IN_ALL - MOST));
    assert_eq!((stage.of(&stage.ana), stage.of(&stage.ben)), (0, 4));
    assert!(all() <= MOST_IN_ALL);
}
