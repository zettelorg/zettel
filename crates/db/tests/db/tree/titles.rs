//! Changes of a title that say which titles they know.
//!
//! Somebody types "Fi", and then "Fish". Their first request knows the title that was there, and the second
//! one that and "Fi". So the first can come late, and does no harm.

use anyhow::Result;
use zettel_api::{ApiErrorCode, ChangedPage, KnownTitles, PageEdit, PageId, PageTitle};
use zettel_db::{Db, DbError, Scope};

use super::support::{Stage, announced, refusal, same_list};
use crate::support::{handle, refused_as};

const TITLE_CHANGED: Option<ApiErrorCode> = Some(ApiErrorCode::TitleChanged);

fn change(title: &str, known: &[&str]) -> Result<PageEdit> {
    let known = known
        .iter()
        .map(|title| PageTitle::try_from((*title).to_owned()));
    let known: Vec<PageTitle> = known.collect::<Result<_, _>>()?;
    let title = PageTitle::try_from(title.to_owned())?;
    let known = KnownTitles::try_from(known)?;
    Ok(PageEdit::of_title(title, Some(known)))
}

async fn title(stage: &Stage, page: PageId) -> Result<String> {
    let title = sqlx::query_scalar("SELECT title FROM pages WHERE id = $1").bind(page.0);
    Ok(title.fetch_one(stage.test_db.pool()).await?)
}

#[tokio::test]
async fn a_title_is_replaced_only_if_the_caller_knows_it() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    for (new, known, refused, then) in [
        // The first time, and any of several.
        ("Fi", &["Budget"][..], None, "Fi"),
        ("Fish", &["Budget", "Fi"], None, "Fish"),
        // Late: this is the first one again.
        ("Fi", &["Budget"], TITLE_CHANGED, "Fish"),
        // Every letter counts, and nothing around them: the type trims both.
        ("Whale", &["fish"], TITLE_CHANGED, "Fish"),
        ("Whale", &["Fis", "Fishes"], TITLE_CHANGED, "Fish"),
        (" Whale ", &["  Fish "], None, "Whale"),
        // No title is a title.
        ("", &["Whale"], None, ""),
        ("Carp", &["Whale"], TITLE_CHANGED, ""),
        ("Carp", &[""], None, "Carp"),
        // Nothing to change is no conflict, also for somebody who knows nothing.
        ("Carp", &["Whale"], None, "Carp"),
        ("Carp", &[], None, "Carp"),
        ("Trout", &[], TITLE_CHANGED, "Carp"),
    ] {
        let edit = change(new, known)?;
        let edited = stage.db.edit_page(&stage.member, page, &edit).await;
        let what = format!("{new:?}, knowing {known:?}");
        assert_eq!(refused_as(edited), refused, "{what}");
        assert_eq!(title(&stage, page).await?, then, "{what}");
    }
    stage.close().await
}

#[tokio::test]
async fn a_refused_title_leaves_no_trace_and_tells_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, member, page) = (&stage.db, &stage.member, stage.pages.child);
    let before = stage.read(member, page).await;
    let mut signals = db.signals();
    let refused = db
        .edit_page(member, page, &change("Fish", &["Money"])?)
        .await;
    let refused = refusal(refused).map(|refused| refused.message);
    assert_eq!(refused, Some("the page has another title by now"));
    assert!(signals.try_recv().is_err(), "it was announced");
    assert_eq!(stage.read(member, page).await, before);
    db.edit_page(member, page, &change("Fish", &["Budget"])?)
        .await?;
    let told = same_list(stage.pages.team.list, &[page]);
    assert_eq!(announced(&mut signals)?, [told]);

    // Who may not edit the page learns nothing about its title.
    let guess = change("Mine", &["Notes"])?;
    let forbidden = db
        .edit_page(&stage.guest, stage.pages.extended, &guess)
        .await;
    assert_eq!(refused_as(forbidden), Some(ApiErrorCode::Forbidden));
    let hidden = db.edit_page(&stage.guest, page, &guess).await;
    assert_eq!(refused_as(hidden), Some(ApiErrorCode::NotFound));
    stage.close().await
}

/// Two requests at once, each at a server of its own, so that only Postgres decides which one is first.
async fn at_once(
    servers: &[Db; 2],
    who: [&Scope; 2],
    page: PageId,
    [first, second]: [&PageEdit; 2],
) -> [Result<ChangedPage, DbError>; 2] {
    let [one, other] = servers;
    let (first, second) = tokio::join!(
        one.edit_page(who[0], page, first),
        other.edit_page(who[1], page, second)
    );
    [first, second]
}

#[tokio::test]
async fn the_newer_of_two_requests_wins_whichever_comes_first() -> Result<()> {
    let stage = Stage::new().await?;
    let servers = [handle(&stage.test_db), handle(&stage.test_db)];
    let (me, page) = (&stage.member, stage.pages.child);
    let mut there = "Budget".to_owned();
    for round in 0..20 {
        let (older, newer) = (format!("Fi {round}"), format!("Fish {round}"));
        let first = change(&older, &[&there])?;
        let second = change(&newer, &[&there, &older])?;
        // Whoever is asked first is often, but not always, the one that is served first.
        let (older_done, newer_done) = if round % 2 == 0 {
            let [older, newer] = at_once(&servers, [me, me], page, [&first, &second]).await;
            (older, newer)
        } else {
            let [newer, older] = at_once(&servers, [me, me], page, [&second, &first]).await;
            (older, newer)
        };
        newer_done?;
        let refused = refused_as(older_done.map(drop));
        assert!(refused.is_none() || refused == TITLE_CHANGED, "{refused:?}");
        assert_eq!(title(&stage, page).await?, newer, "round {round}");
        there = newer;
    }
    stage.close().await
}

#[tokio::test]
async fn of_two_people_at_once_one_is_told_that_there_is_another_title() -> Result<()> {
    let stage = Stage::new().await?;
    let servers = [handle(&stage.test_db), handle(&stage.test_db)];
    let (people, page) = ([&stage.member, &stage.owner], stage.pages.child);
    let mut there = "Budget".to_owned();
    for round in 0..10 {
        let mine = change(&format!("Mine {round}"), &[&there])?;
        let theirs = change(&format!("Theirs {round}"), &[&there])?;
        let done = at_once(&servers, people, page, [&mine, &theirs]).await;
        there = match done {
            [Ok(won), lost] | [lost, Ok(won)] => {
                assert_eq!(refused_as(lost), TITLE_CHANGED);
                won.node.title.into()
            }
            [Err(one), Err(other)] => panic!("{one:?}, {other:?}"),
        };
        assert_eq!(title(&stage, page).await?, there, "round {round}");
    }
    stage.close().await
}
