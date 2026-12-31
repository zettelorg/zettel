use zettel_api::AccessListId;

use super::*;

/// Two lists of which somebody can read the first, some pages, and a workspace that is followed and compared.
struct Stage {
    db: Db,
    workspace: WorkspaceId,
    lists: [AccessListId; 2],
    pages: [PageId; 8],
}

impl Stage {
    fn new() -> Self {
        let pool = zettel_test_support::unreachable_pool().unwrap();
        let stage = Self {
            db: Db::from_pool(pool),
            workspace: WorkspaceId::generate(),
            lists: [AccessListId::generate(), AccessListId::generate()],
            pages: std::array::from_fn(|_| PageId::generate()),
        };
        stage.db.follow_moves(stage.workspace);
        stage.db.have_compared(stage.workspace, [], stage.db.mark());
        stage
    }

    fn announce(&self, workspace: WorkspaceId, set: PageSet) {
        let committed = Committed::Workspace {
            id: workspace,
            signals: vec![WorkspaceSignal::MembersChanged, WorkspaceSignal::Pages(set)],
        };
        self.db.hub.announce(committed, AskedBy::Nobody);
    }

    fn moves(&self, pages: &[PageId]) {
        let [before, after] = self.lists;
        let page_ids = pages.to_vec();
        let set = PageSet::Changed {
            before,
            after,
            page_ids,
        };
        self.announce(self.workspace, set);
    }

    /// What somebody has to leave out who can read the first list.
    fn moved(&self) -> Moved {
        let lists = ReadableLists::of([self.lists[0]]);
        self.db.moved(self.workspace, &lists)
    }
}

fn these(pages: &[PageId]) -> Moved {
    Moved::Pages(pages.iter().copied().collect())
}

fn differs(page: PageId, had: AccessListId, list: Option<AccessListId>) -> Differs {
    Differs { page, had, list }
}

/// Moves between lists that somebody could never read are nothing that their search looks at.
#[tokio::test]
async fn whoever_searches_looks_at_pages_that_were_on_their_own_lists() {
    let stage = Stage::new();
    let ([mine, hidden], [a, b, c, d, ..]) = (stage.lists, stage.pages);
    let elsewhere = AccessListId::generate();
    let moves = |before, after, page_ids| PageSet::Changed {
        before,
        after,
        page_ids,
    };
    let looked_at = || {
        let noted = stage.db.hub.moves.noted();
        let lists = &noted.workspaces[&stage.workspace].by_list;
        lists.get(&mine).map_or(0, HashSet::len)
    };
    stage.announce(stage.workspace, moves(hidden, elsewhere, vec![a, b]));
    assert_eq!((stage.moved(), looked_at()), (these(&[]), 0));
    // From theirs to a hidden list, and on to another one: the index may still have it on theirs.
    stage.announce(stage.workspace, moves(mine, hidden, vec![c]));
    stage.announce(stage.workspace, moves(hidden, elsewhere, vec![c]));
    assert_eq!((stage.moved(), looked_at()), (these(&[c]), 1));
    // Nobody heard of the first of two moves, and the comparison finds where the index has it.
    stage.db.follow_moves(stage.workspace);
    let read = stage.db.mark();
    stage.announce(stage.workspace, moves(hidden, elsewhere, vec![d]));
    let differ = [differs(d, mine, Some(hidden))];
    stage.db.have_compared(stage.workspace, differ, read);
    assert_eq!((stage.moved(), looked_at()), (these(&[d]), 1));
    let now = stage.db.mark();
    stage.db.have_settled(stage.workspace, &[d], now);
    assert_eq!((stage.moved(), looked_at()), (these(&[]), 0));
}

#[tokio::test]
async fn a_page_is_left_out_from_its_move_until_the_index_has_read_it_again() {
    let stage = Stage::new();
    let ([list, _], [a, b, c, d, ..]) = (stage.lists, stage.pages);
    assert_eq!(stage.moved(), these(&[]));
    // Another text, and a new page, are nothing to leave out.
    let page_ids = vec![c];
    stage.announce(
        stage.workspace,
        PageSet::Changed {
            before: list,
            after: list,
            page_ids: page_ids.clone(),
        },
    );
    stage.announce(
        stage.workspace,
        PageSet::Appeared {
            after: list,
            page_ids,
        },
    );
    assert_eq!(stage.moved(), these(&[]));
    stage.moves(&[a]);
    let gone = PageSet::Disappeared {
        before: list,
        page_ids: vec![b],
    };
    stage.announce(stage.workspace, gone);
    stage.announce(
        WorkspaceId::generate(),
        PageSet::Disappeared {
            before: list,
            page_ids: vec![d],
        },
    );
    assert_eq!(stage.moved(), these(&[a, b]));

    let read = stage.db.mark();
    // It is moved once more while the index is being written with what was read before.
    stage.moves(&[a]);
    stage.db.have_settled(stage.workspace, &[a, b, c], read);
    assert_eq!(stage.moved(), these(&[a]));
    stage
        .db
        .have_settled(stage.workspace, &[a], stage.db.mark());
    assert_eq!(stage.moved(), these(&[]));
}

#[tokio::test]
async fn whoever_does_not_know_the_pages_says_so_until_the_index_is_compared() {
    let stage = Stage::new();
    let [a, b, c, d, ..] = stage.pages;
    let (db, workspace) = (&stage.db, stage.workspace);
    for lose in [
        // The outcome of a commit is not known.
        &(|| db.hub.announce(Committed::Resync, AskedBy::Nobody)) as &dyn Fn(),
        // Too many. The number is another one in tests.
        &|| stage.moves(&stage.pages),
        &|| db.unfollow_moves(workspace),
    ] {
        stage.moves(&[a]);
        lose();
        assert_eq!(stage.moved(), Moved::Unknown);
        stage.moves(&[a]);
        assert_eq!(stage.moved(), Moved::Unknown);
        db.follow_moves(workspace);
        let read = db.mark();
        // While it is being compared.
        stage.moves(&[b]);
        let [first, other] = stage.lists;
        db.have_compared(
            workspace,
            [
                differs(a, first, None),
                differs(c, first, Some(other)),
                differs(d, first, Some(first)),
            ],
            read,
        );
        assert_eq!(stage.moved(), these(&[a, b, c]));
        db.have_settled(workspace, &[a, b, c, d], db.mark());
        assert_eq!(stage.moved(), these(&[]));
    }
    // It was lost again while it was being compared.
    db.follow_moves(workspace);
    let read = db.mark();
    db.hub.announce(Committed::Resync, AskedBy::Nobody);
    let [first, _] = stage.lists;
    db.have_compared(workspace, [differs(a, first, None)], read);
    assert_eq!(stage.moved(), Moved::Unknown);
}

/// Whoever can read a page where it is now would miss it, if it were left out for them.
#[tokio::test]
async fn a_page_is_left_out_only_for_those_who_cannot_read_it_any_more() {
    let stage = Stage::new();
    let ([list, other], [a, b, ..]) = (stage.lists, stage.pages);
    let left_out = |lists: &[AccessListId]| {
        let lists = ReadableLists::of(lists.iter().copied());
        stage.db.moved(stage.workspace, &lists)
    };
    stage.moves(&[a]);
    assert_eq!(left_out(&[list]), these(&[a]));
    assert_eq!(left_out(&[list, other]), these(&[]));
    let gone = |page_ids| PageSet::Disappeared {
        before: list,
        page_ids,
    };
    stage.announce(stage.workspace, gone(vec![b]));
    assert_eq!(left_out(&[list, other]), these(&[b]));
    // Out of the trash again, and to where it was. The index has not even heard that it was away.
    let back = |after, page_ids| PageSet::Appeared { after, page_ids };
    stage.announce(stage.workspace, back(list, vec![b]));
    assert_eq!(left_out(&[list]), these(&[a]));
    // A new one is in no index.
    stage.announce(stage.workspace, back(other, vec![PageId::generate()]));
    assert_eq!(left_out(&[list]), these(&[a]));
}
