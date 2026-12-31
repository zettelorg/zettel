use std::task::Poll;

use zettel_api::{AccessListId, ApiTokenId, TokenVia, UserId, WorkspaceRole};
use zettel_collab::{Generation, LogSeq, Through};
use zettel_test_support::passes;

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
        let asked_by = AskedBy::Somebody(who.author());
        self.db.hub.announce(committed, asked_by);
    }

    fn types(&self, who: &Scope, page: PageId, to: Written) {
        self.writes(who.author(), page, to);
    }

    fn writes(&self, author: Author, page: PageId, to: Written) {
        let mut noted = self.db.hub.moves.noted();
        let change = Change::now(Lacks::text(to));
        noted.own.add((self.workspace(), author), page, change);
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

    /// The index has read these pages, as they are now.
    fn reads(&self, pages: &[PageId]) {
        let now = self.db.mark();
        self.db.have_settled(self.workspace(), pages, now);
    }

    fn unread(&self, who: &Scope) -> OwnUnread {
        self.db.hub.moves.noted().own.of(who)
    }

    /// How many pages are remembered by name.
    fn of(&self, who: &Scope) -> usize {
        self.unread(who).pages.len()
    }

    /// What becomes of a search of theirs, and how many tenths of a second it waits.
    async fn search(&self, who: &Scope) -> (Result<(), StillUnread>, u128) {
        let began = Instant::now();
        let unread = self.unread(who);
        let read = self.db.own_changes_read(who, &unread, PATIENCE).await;
        (read, (began.elapsed().as_millis() + 50) / 100)
    }
}

const PATIENCE: Duration = Duration::from_millis(1_500);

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
        stage.reads(&[page]);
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
    let wanted = stage.unread(&stage.ana);
    let mut waiting = Box::pin(stage.db.own_changes_read(&stage.ana, &wanted, PATIENCE));
    assert!(futures_util::poll!(&mut waiting).is_pending());
    let now = stage.db.mark();
    stage.db.have_settled(stage.workspace(), &others, now);
    stage.db.have_settled(stage.workspace(), &mine[..1], now);
    assert!(futures_util::poll!(&mut waiting).is_pending());
    // What they change meanwhile was not there when they asked.
    stage.makes(&stage.ana, pages(1));
    stage.db.have_settled(stage.workspace(), &mine[1..], now);
    assert_eq!(futures_util::poll!(&mut waiting), Poll::Ready(Ok(())));
}

/// Somebody who types at a browser always has text that is not read. Their programs are not told that something is
/// missing because of that, nor one of them because of another.
#[tokio::test(start_paused = true)]
async fn nobody_waits_for_what_the_same_person_does_with_something_else() {
    let stage = Stage::new();
    let ana = stage.ana.user_id();
    let program = |token| {
        let via = TokenVia::Mcp;
        Author::of_edit(ana, Some(Through { via, token }))
    };
    let [one, other] = [(); 2].map(|()| program(ApiTokenId::generate()));
    let known = |author| {
        let noted = stage.db.hub.moves.noted();
        let known = noted.own.authors.get(&(stage.workspace(), author));
        known.map_or(0, |known| known.pages.len())
    };
    assert_eq!(Author::of_edit(ana, None), stage.ana.author());
    stage.types(&stage.ana, PageId::generate(), written(1, 1));
    assert_eq!([one, other].map(known), [0, 0]);
    stage.writes(one, PageId::generate(), written(1, 1));
    assert_eq!([one, other].map(known), [1, 0]);
    assert_eq!(stage.of(&stage.ana), 1);
}

/// A page can stay unread for long: somebody goes on typing there, or its text cannot be stored for search. That holds
/// back one search, and none of those that come after it.
#[tokio::test(start_paused = true)]
async fn a_change_that_nobody_reads_is_waited_for_once() {
    let stage = Stage::new();
    let page = PageId::generate();
    stage.types(&stage.ana, page, written(1, 1));
    assert_eq!(stage.search(&stage.ana).await, (Err(StillUnread), 15));
    for seq in 2..5 {
        stage.types(&stage.ana, page, written(1, seq));
        assert_eq!(stage.search(&stage.ana).await, (Err(StillUnread), 0));
    }
    // Another page is a change of its own, and nobody waits longer than for that.
    let made = pages(1);
    stage.makes(&stage.ana, made.clone());
    let reads = async {
        passes(Duration::from_millis(500)).await;
        stage.reads(&made);
    };
    let (found, ()) = tokio::join!(stage.search(&stage.ana), reads);
    assert_eq!(found, (Err(StillUnread), 5));

    // The first change is read. From now on the second one counts, which was made half a second ago.
    stage.projects(page);
    stage.is_stored(page, written(1, 1));
    stage.reads(&[page]);
    assert_eq!(stage.search(&stage.ana).await, (Err(StillUnread), 10));
    stage.projects(page);
    stage.is_stored(page, written(1, 4));
    stage.reads(&[page]);
    assert_eq!(stage.search(&stage.ana).await, (Ok(()), 0));
}

/// A tag has another name: its pages are read again some time after that, and what an index reads before says nothing.
#[tokio::test(start_paused = true)]
async fn what_is_read_again_later_is_waited_for_until_it_was() {
    let stage = Stage::new();
    let of_tag = pages(2);
    let tells = |signal, asked_by| {
        let committed = Committed::Workspace {
            id: stage.workspace(),
            signals: vec![signal],
        };
        stage.db.hub.announce(committed, asked_by);
    };
    let renamed = AskedBy::Somebody(stage.ana.author());
    tells(WorkspaceSignal::SearchedLater(of_tag.clone()), renamed);
    stage.reads(&of_tag);
    stage
        .db
        .have_compared(stage.workspace(), [], stage.db.mark());
    assert_eq!(stage.of(&stage.ana), 2);
    assert_eq!(stage.search(&stage.ana).await, (Err(StillUnread), 15));
    assert_eq!(stage.search(&stage.ben).await, (Ok(()), 0));
    tells(
        WorkspaceSignal::SearchedAnew(of_tag.clone()),
        AskedBy::Nobody,
    );
    assert_eq!(stage.of(&stage.ana), 2);
    stage.reads(&of_tag);
    assert!(stage.unread(&stage.ana).is_empty());
}

/// Several searches at the same time wait for the same moment, so one change never holds more of the places that a
/// person has for requests than for that long.
#[tokio::test(start_paused = true)]
async fn searches_that_come_later_wait_for_what_is_left() {
    let stage = Stage::new();
    stage.makes(&stage.ana, pages(1));
    let later = async {
        passes(Duration::from_secs(1)).await;
        stage.search(&stage.ana).await
    };
    let both = tokio::join!(stage.search(&stage.ana), later);
    assert_eq!(both, ((Err(StillUnread), 15), (Err(StillUnread), 5)));
}

/// Which pages they were is forgotten, and not that there were some: a search would call its answer complete.
#[tokio::test(start_paused = true)]
async fn whoever_has_changed_too_many_pages_waits_until_all_are_compared() {
    let stage = Stage::new();
    let compared = |since| stage.db.have_compared(stage.workspace(), [], since);
    let [first, many] = [pages(1), pages(MOST)];
    stage.makes(&stage.ana, first);
    // This one began to wait when all were known by name.
    let wanted = stage.unread(&stage.ana);
    let mut waiting = Box::pin(stage.db.own_changes_read(&stage.ana, &wanted, PATIENCE));
    let before = stage.db.mark();
    stage.makes(&stage.ana, many.clone());
    assert_eq!(stage.of(&stage.ana), 0);
    stage.reads(&many);
    compared(before);
    assert!(!stage.unread(&stage.ana).is_empty());
    assert!(futures_util::poll!(&mut waiting).is_pending());
    assert_eq!(stage.search(&stage.ben).await, (Ok(()), 0));
    // What comes after them has its name.
    let new = pages(1);
    stage.makes(&stage.ana, new.clone());
    stage.reads(&new);
    assert_eq!(stage.of(&stage.ana), 0);
    assert!(!stage.unread(&stage.ana).is_empty());
    compared(stage.db.mark());
    assert!(stage.unread(&stage.ana).is_empty());
    assert_eq!(futures_util::poll!(&mut waiting), Poll::Ready(Ok(())));

    // A comparison does not find a text that is not stored for search.
    for page in pages(MOST + 1) {
        stage.types(&stage.ana, page, written(1, 1));
    }
    assert_eq!(stage.of(&stage.ana), 0);
    compared(stage.db.mark());
    assert_eq!(stage.search(&stage.ana).await, (Err(StillUnread), 15));
    tokio::time::advance(KEPT).await;
    assert_eq!(stage.search(&stage.ana).await, (Ok(()), 0));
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
    let all = || stage.db.hub.moves.noted().own.named();
    assert_eq!(all(), 2);

    // Too much of one person, and of all together. The numbers are others in tests.
    stage.makes(&stage.ana, pages(MOST));
    assert_eq!((stage.of(&stage.ana), stage.of(&stage.ben)), (0, 1));
    let now = stage.db.mark();
    stage.db.have_compared(stage.workspace(), [], now);
    stage.makes(&stage.ana, pages(MOST));
    stage.makes(&stage.ben, pages(MOST_IN_ALL - MOST + 1));
    assert_eq!((stage.of(&stage.ana), stage.of(&stage.ben)), (0, 4));
    assert!(all() <= MOST_IN_ALL);
    assert!(
        !stage.unread(&stage.ana).is_empty(),
        "it was much, and is not nothing"
    );
    // Nothing is left of somebody who has changed nothing for a while.
    tokio::time::advance(KEPT).await;
    stage.makes(&stage.ben, pages(1));
    assert_eq!(stage.db.hub.moves.noted().own.authors.len(), 1);
}
