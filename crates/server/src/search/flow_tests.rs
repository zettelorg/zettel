use std::collections::HashSet;

use anyhow::{Result, anyhow};
use serde_json::json;
use zettel_api::{PageId, QueryRead, RestrictKeep, SearchCertainty, SearchCount, SearchRank};
use zettel_find::Whole;

use zettel_test_support::fixtures::Tree;

use super::super::desk::{Job, Rebuild};
use super::super::look::{Detail, Row};
use super::super::marks::Marks;
use super::super::testing::{Stage, query};
use super::*;

fn row(page: PageId, score: f64) -> Row {
    Row {
        page,
        rank: SearchRank::Best {
            certainty: SearchCertainty::Complete,
            score,
        },
        name: Some("Not any more".to_owned()),
        detail: Detail::default(),
        whole: Whole::AsTyped,
        marks: Arc::new(Marks::none()),
    }
}

/// A step asks the index for 200 pages at a time. Whoever goes on finds those after them as well, each once.
#[tokio::test]
async fn whoever_goes_on_gets_to_every_page() -> Result<()> {
    let stage = Stage::new().await?;
    stage.many(450, "Harbour", "The lighthouse").await?;
    let member = stage.scope(&stage.world.a.member).await?;
    let (mut found, mut parts) = (Vec::new(), 0);
    let mut search = query("harbour");
    loop {
        let answer = stage.ask(&member, search.clone()).await;
        let answer = answer.map_err(|error| anyhow!("{error:?}"))?;
        found.extend(answer.items.iter().map(|hit| hit.id));
        parts += 1;
        let Some(next) = answer.next else { break };
        search["after"] = serde_json::to_value(next)?;
    }
    let different: HashSet<_> = found.iter().collect();
    assert_eq!((found.len(), different.len(), parts), (450, 450, 23));
    stage.close().await
}

/// Access goes away after pages were found, and before they are shown.
#[tokio::test]
async fn a_page_that_goes_before_it_is_shown_is_in_no_part_of_the_answer() -> Result<()> {
    let stage = Stage::new().await?;
    let owner = stage.scope(&stage.world.a.owner).await?;
    let member = stage.scope(&stage.world.a.member).await?;
    let [first, second, third] = [
        stage.page("One", &["Harbour"]).await?,
        stage.page("Two", &["Harbour"]).await?,
        stage.page("Three", &["Harbour"]).await?,
    ];
    let request = serde_json::from_value(query("harbour"))?;
    let wanted = Wanted::read(request, Called::default(), OffsetDateTime::now_utc())
        .map_err(|it| anyhow!("{it:?}"))?;
    let wanted = Arc::new(wanted);
    let shown = async |has_more| {
        let results = Results {
            rows: vec![row(first, 3.0), row(second, 2.0), row(third, 1.0)],
            has_more,
            query: QueryRead::default(),
            complete: SearchCount::All { pages: 3 },
            sure: HashSet::new(),
            effort: 0,
            files: 1,
        };
        let shown = show(&stage.state, &member, &wanted, results).await;
        anyhow::Ok(shown.map_err(|it| anyhow!("{it:?}"))?)
    };
    let next = |shown: Option<Shown>| {
        let Shown { items, next, .. } = shown?;
        let ids: Vec<_> = items.iter().map(|hit| hit.id).collect();
        // Nobody is told of a name that the page has no more.
        assert!(items.iter().all(|hit| hit.found_as.is_none()));
        Some((ids, next.map(|next| next.read().unwrap().page_id)))
    };
    assert_eq!(
        next(shown(true).await?),
        Some((vec![first, second, third], Some(third)))
    );
    // The next part begins after a page that this person knows.
    let only_me = RestrictKeep::OnlyMe;
    stage.db().restrict_page(&owner, third, only_me).await?;
    assert_eq!(
        next(shown(true).await?),
        Some((vec![first, second], Some(second)))
    );
    stage.db().restrict_page(&owner, first, only_me).await?;
    assert_eq!(next(shown(false).await?), Some((vec![second], None)));
    stage.db().trash_page(&owner, second).await?;
    // Nothing is left of this part. If there is more, it is looked for again.
    assert_eq!(next(shown(true).await?), None);
    assert_eq!(next(shown(false).await?), Some((vec![], None)));
    stage.close().await
}

/// Twenty at once for one person, and the next one is told to come back. Nobody else is.
#[tokio::test]
async fn whoever_searches_too_much_at_once_waits_and_nobody_else_does() -> Result<()> {
    let stage = Stage::new().await?;
    let member = stage.scope(&stage.world.a.member).await?;
    let guest = stage.scope(&stage.world.a.guest).await?;
    stage.settle().await?;
    let line = &stage.search().shared.line;
    let turn = |who: &Scope| line.turn(who.user_id(), PATIENCE);
    let mut running = Vec::new();
    for _ in 0..4 {
        running.push(turn(&member).await.map_err(|it| anyhow!("{it:?}"))?);
    }
    let mut waiting: Vec<_> = (0..16).map(|_| Box::pin(turn(&member))).collect();
    for turn in &mut waiting {
        assert!(futures_util::poll!(turn).is_pending());
    }
    let refused = stage.ask(&member, query("plan")).await.unwrap_err();
    assert!(
        matches!(refused, AppError::RateLimited { .. }),
        "{refused:?}"
    );
    let answer = stage.ask(&guest, json!(query("notes"))).await;
    assert_eq!(answer.map_err(|it| anyhow!("{it:?}"))?.items.len(), 1);
    drop((running, waiting));
    assert_eq!(stage.titles(&member, "plan").await?, ["Plan"]);
    stage.close().await
}

/// Giving up is the index's to decide, by the work on pages that this person can read. Whoever asked is told what
/// to do. What is wrong with the index is not their business.
#[test]
fn a_search_that_is_too_much_says_what_to_do() {
    let index = Arc::new(Index::in_memory().unwrap());
    let desk = Desk::new(zettel_api::WorkspaceId::generate());
    desk.put(Some(Arc::clone(&index)));
    let sent = |error: AppError| crate::ApiError::from(error);
    let too_much = failed(Broken::TooMuch, &desk, &index)
        .err()
        .map(sent)
        .unwrap();
    assert_eq!(too_much.status().as_u16(), 422);
    let cause = || zettel_index::Cause::File;
    for broken in [Broken::Unavailable(cause()), Broken::NotWritten(cause())] {
        let refused = failed(broken, &desk, &index).err().map(sent).unwrap();
        assert_eq!(refused.status().as_u16(), 503);
    }
    assert_eq!(desk.take(), None, "nothing is wrong with the index");
    let again = failed(Broken::Damaged(cause()), &desk, &index)
        .ok()
        .unwrap();
    assert!(matches!(again, Err(Again::Index(_))));
    assert_eq!(desk.take(), Some(Job::Replace));
}

/// A search that makes the program panic would do so in any index. So it must not take the index from everybody else,
/// each time that somebody asks for it.
#[test]
fn a_search_that_panics_takes_the_index_from_nobody() {
    let index = Arc::new(Index::in_memory().unwrap());
    let desk = Desk::new(zettel_api::WorkspaceId::generate());
    desk.put(Some(Arc::clone(&index)));
    for job in [Some(Job::Rebuild), None, None] {
        let panic = Broken::Damaged(Cause::Panic("as the test wants it".to_owned()));
        let answer = failed(panic, &desk, &index);
        assert!(matches!(answer, Err(AppError::SearchUnavailable(_))));
        // Another one is made beside it, and only once.
        assert_eq!(desk.take(), job);
        desk.rebuilds(Rebuild::No);
    }
}

/// A list by date has no place to say that a title was only guessed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_is_guessed_in_a_list_by_date() -> Result<()> {
    let stage = Stage::new().await?;
    let member = stage.scope(&stage.world.a.member).await?;
    stage.page("Harbour", &["The lighthouse"]).await?;
    stage.settle().await?;
    for (sort, count) in [("best", 1), ("edited_newest", 0), ("created_oldest", 0)] {
        let mut search = query("harbuor");
        search["sort"] = json!(sort);
        let answer = stage.ask(&member, search).await;
        let answer = answer.map_err(|error| anyhow!("{error:?}"))?;
        assert_eq!(answer.items.len(), count, "{sort}");
    }
    stage.close().await
}

/// The index puts equal titles in the order of their ids, and does not know how deep in the tree a page is. The best one
/// is on the first part all the same, though hundreds come before it in the index.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_best_of_many_with_one_title_is_the_first() -> Result<()> {
    let stage = Stage::new().await?;
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    tree.many(stage.pages.child, 450).await?;
    let same = "UPDATE pages SET title = 'Guide' WHERE title LIKE 'Page %'";
    stage.test_db.run(same, &[]).await?;
    let best = stage.page("Guide", &["Read this first"]).await?;
    stage.settle().await?;
    let member = stage.scope(&stage.world.a.member).await?;
    let answer = stage.ask(&member, query("guide")).await;
    let answer = answer.map_err(|error| anyhow!("{error:?}"))?;
    assert_eq!(answer.items.first().map(|hit| hit.id), Some(best));
    stage.close().await
}
