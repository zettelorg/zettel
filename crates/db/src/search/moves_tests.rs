use zettel_api::AccessListId;

use super::*;

/// Two lists, some pages, and a workspace that is followed and compared.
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
        stage
            .db
            .have_compared(stage.workspace, &[], stage.db.mark());
        stage
    }

    fn announce(&self, workspace: WorkspaceId, set: PageSet) {
        self.db.hub.announce(Committed::Workspace {
            id: workspace,
            signals: vec![WorkspaceSignal::MembersChanged, WorkspaceSignal::Pages(set)],
        });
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

    fn moved(&self) -> Moved {
        self.db.moved(self.workspace)
    }
}

fn these(pages: &[PageId]) -> Moved {
    Moved::Pages(pages.iter().copied().collect())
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
    let [a, b, c, ..] = stage.pages;
    let (db, workspace) = (&stage.db, stage.workspace);
    for lose in [
        // The outcome of a commit is not known.
        &(|| db.hub.announce(Committed::Resync)) as &dyn Fn(),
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
        db.have_compared(workspace, &[a, c], read);
        assert_eq!(stage.moved(), these(&[a, b, c]));
        db.have_settled(workspace, &[a, b, c], db.mark());
        assert_eq!(stage.moved(), these(&[]));
    }
    // It was lost again while it was being compared.
    db.follow_moves(workspace);
    let read = db.mark();
    db.hub.announce(Committed::Resync);
    db.have_compared(workspace, &[a], read);
    assert_eq!(stage.moved(), Moved::Unknown);
}
