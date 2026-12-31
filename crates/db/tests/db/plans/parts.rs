//! Long lists come in parts. Whoever is far down in one waits no longer than at its beginning: `later: …` is another part
//! of the same list, by the same statement, and must not be more work than the first one. `short: …` is a part that has one
//! item because somebody wants no more, which is not more work either.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result, ensure};
use uuid::Uuid;
use zettel_api::{
    ImportId, ItemOrdinal, Limit, NotificationId, PageId, PartOf, Position, RecentCursor,
    SpaceGroup, SpaceId, SpacePlace, ThreadId, ThreadState, TrashCursor, TreeCursor, TreePlace,
};
use zettel_db::{PageIds, Scope, TreeFrom, WantedTree};

use super::filled::Filled;
use super::{Asked, Round, Work};

/// What a later part may look at beyond the first one, because other pages are in it: a tenth more, and a few rows.
const TIMES: f64 = 1.1;
const MORE: f64 = 200.0;

pub(super) fn are_no_more_work(work: &BTreeMap<Asked, Work>) -> Result<()> {
    let mut compared = 0;
    for ((who, what, sql), later) in work {
        let list = what
            .strip_prefix("later: ")
            .or(what.strip_prefix("short: "));
        let Some(list) = list else { continue };
        let first = work.get(&(who.clone(), list.to_owned(), sql.clone()));
        let Some(first) = first else { continue };
        compared += 1;
        ensure!(
            later.looked_at / later.times <= TIMES * first.looked_at / first.times + MORE,
            "{who}, {what}: {later:?}, and the first part {first:?}\n{sql}"
        );
    }
    ensure!(compared > 30, "only {compared}");
    Ok(())
}

/// The lists that a reader has of a whole workspace.
pub(super) async fn of_everything(
    round: &mut Round,
    filled: &Filled,
    (who, scope): (&str, &Scope),
) -> Result<()> {
    let db = round.db().clone();
    round
        .ask((who, "the tree"), db.tree_page(scope, PartOf::default()))
        .await?;
    // One part of what a search has found.
    let found = filled.sheets((1..21).map(|n| n * 71))?;
    let said = db.said_about(scope, &found);
    round.ask((who, "what is said about results"), said).await?;
    let far = Some(filled.sheet(4000)?);
    round
        .ask(
            (who, "later: the tree"),
            db.tree_page(scope, PartOf::behind(far)),
        )
        .await?;
    let one = PartOf {
        after: far,
        limit: Limit::ONE,
    };
    round
        .ask((who, "short: the tree"), db.tree_page(scope, one))
        .await?;
    round
        .ask((who, "every page"), db.every_page(scope, PartOf::default()))
        .await?;
    round
        .ask(
            (who, "later: every page"),
            db.every_page(scope, PartOf::behind(far)),
        )
        .await?;

    round
        .ask(
            (who, "the inbox"),
            db.notifications(scope, None, PartOf::default()),
        )
        .await?;
    let one = PartOf {
        after: None,
        limit: Limit::ONE,
    };
    round
        .ask(
            (who, "short: the inbox"),
            db.notifications(scope, None, one),
        )
        .await?;
    let user = scope.user_id().0.to_string();
    if let Some(old) = filled.id(OLD_NOTIFICATION, &user).await? {
        let old = Some(NotificationId(old));
        round
            .ask(
                (who, "later: the inbox"),
                db.notifications(scope, None, PartOf::behind(old)),
            )
            .await?;
    }

    let trash = round
        .ask((who, "the trash"), db.trash(scope, PartOf::default()))
        .await?;
    let trash = trash.context("nobody is refused")?.items;
    if let Some(page) = trash.get(trash.len() / 2) {
        let after = Some(TrashCursor::after(page.at, page.id));
        round
            .ask(
                (who, "later: the trash"),
                db.trash(scope, PartOf::behind(after)),
            )
            .await?;
    }

    let recent = round
        .ask((who, "recent pages"), db.recent(scope, PartOf::default()))
        .await?;
    let recent = recent.context("nobody is refused")?.items;
    if let Some(page) = recent.get(recent.len() / 2) {
        let after = Some(RecentCursor::after(page.visited_at, page.page_id));
        round
            .ask(
                (who, "later: recent pages"),
                db.recent(scope, PartOf::behind(after)),
            )
            .await?;
    }

    let (popular, far) = (filled.sheet(7)?, filled.sheet(8000)?);
    let thread = filled.id(LATE_THREAD, &popular.0.to_string()).await?;
    for (what, after) in [
        ("threads of a page", None),
        ("later: threads of a page", thread.map(ThreadId)),
    ] {
        round
            .ask(
                (who, what),
                db.threads(scope, popular, ThreadState::Open, PartOf::behind(after)),
            )
            .await?;
    }
    let level = zettel_api::AccessLevel::View;
    if let Ok(popular) = db.page_access(scope, popular, level).await {
        round
            .ask(
                (who, "links to a page"),
                db.backlinks(&popular, PartOf::default()),
            )
            .await?;
        let one = PartOf {
            after: Some(far),
            limit: Limit::ONE,
        };
        round
            .ask((who, "short: links to a page"), db.backlinks(&popular, one))
            .await?;
        round
            .ask(
                (who, "later: links to a page"),
                db.backlinks(&popular, PartOf::behind(Some(far))),
            )
            .await?;
    }
    of_the_outline(round, filled, (who, scope)).await
}

const OLD_NOTIFICATION: &str =
    "SELECT id::text FROM notifications WHERE user_id = $1::uuid ORDER BY id OFFSET 200 LIMIT 1";

const LATE_THREAD: &str =
    "SELECT id::text FROM comment_threads WHERE page_id = $1::uuid ORDER BY id OFFSET 90 LIMIT 1";

/// Some levels of the tree in one answer, from everywhere that somebody can begin.
async fn of_the_outline(
    round: &mut Round,
    filled: &Filled,
    (who, scope): (&str, &Scope),
) -> Result<()> {
    let db = round.db().clone();
    let team = filled.pages.team.id;
    let position = |text: &str| Position::try_from(text.to_owned());
    let top = |text: &str| {
        let position = position(text)?;
        anyhow::Ok(TreePlace::Top {
            space_id: team,
            position,
        })
    };
    let detached = |id| TreePlace::Detached { space_id: None, id };
    let space = TreePlace::Space(SpacePlace {
        group: SpaceGroup::Private,
        position: position("00")?,
        id: SpaceId(Uuid::nil()),
    });
    let after = |place: TreePlace| TreeFrom::After(TreeCursor::from(place));
    let some = PageIds::try_from(filled.sheets((1..100).map(|n| n * 83))?)?;
    let one = PageIds::try_from(vec![filled.sheet(7)?])?;
    for (what, from) in [
        ("an outline", TreeFrom::Everything),
        ("an outline of private spaces", after(space)),
        ("an outline of a space", TreeFrom::Space(team)),
        ("an outline of pages", TreeFrom::Pages(some)),
        ("an outline of a page", TreeFrom::Pages(one)),
        ("a long list", after(top("00")?)),
        ("later: a long list", after(top("h00000280")?)),
        ("pages in hidden ones", after(detached(PageId(Uuid::nil())))),
        (
            "later: pages in hidden ones",
            after(detached(filled.sheet(5500)?)),
        ),
    ] {
        let wanted = WantedTree {
            depth: from.usual_depth(),
            from,
            limit: Limit::USUAL,
        };
        round.ask((who, what), db.page_tree(scope, &wanted)).await?;
    }
    Ok(())
}

/// What the server goes through by itself.
pub(super) async fn of_the_server(round: &mut Round, filled: &Filled) -> Result<()> {
    let (db, who) = (round.db().clone(), "the server");
    let far = Some(filled.sheet(8000)?);
    round
        .ask((who, "unsettled pages"), db.bodies_behind(None, 100))
        .await?;
    round
        .ask((who, "later: unsettled pages"), db.bodies_behind(far, 100))
        .await?;
    let all = db.marks_left(None, 10_000).await?;
    let last = all.iter().rev().nth(50).context("there are marks")?;
    round.ask((who, "marks"), db.marks_left(None, 100)).await?;
    round
        .ask((who, "later: marks"), db.marks_left(Some(last), 100))
        .await?;
    Ok(())
}

pub(super) async fn of_an_import(round: &mut Round, owner: &Scope, import: ImportId) -> Result<()> {
    let db = round.db().clone();
    round
        .ask(
            ("an import", "later: those that wait"),
            db.imports(owner, PartOf::behind(Some(import))),
        )
        .await?;
    for (what, after) in [
        ("its notes", None),
        ("later: its notes", Some(ItemOrdinal(2_000))),
    ] {
        round
            .ask(
                ("an import", what),
                db.import_items(owner, import, (None, None), PartOf::behind(after)),
            )
            .await?;
    }
    Ok(())
}
