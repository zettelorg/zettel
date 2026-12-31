//! The versions of a page: who sees them, how they are listed and named, and what the log says of a restore.

use std::sync::Arc;

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessLevel, ApiErrorCode, AuditAction, Grantee, PageId, PartOf, TokenScope, VersionCause,
    VersionId, VersionList, VersionName,
};
use zettel_collab::{Plan, SaveResult};
use zettel_db::body::PageHistory;
use zettel_db::{Refusal, Scope};
use zettel_test_support::fixtures::{Tree, paragraph};

use super::support::{Server, batch, fresh_client};
use crate::support::{refusal, refused_as, scope, token_scope};

/// Puts versions `1` to `count` on a page without any, a minute after each other, the last of them now. Each has ten
/// letters more than the one before, and is by the member.
pub(super) async fn many(server: &Server, page: PageId, count: i32) -> Result<()> {
    let made = sqlx::query(
        "INSERT INTO page_revision (workspace_id, id, page_id, generation, seq, writer, schema_version, cause, title,
                                    blocks, letters, contributors, created_at)
         SELECT workspace_id, uuidv7(), id, 1, n, uuidv7(), 1, 'auto', 'Then ' || n, '[]', n * 10, ARRAY[$3::uuid],
                now() - make_interval(mins => $2 - n)
           FROM pages, generate_series(1, $2) n WHERE id = $1",
    )
    .bind(page.0)
    .bind(count)
    .bind(server.member().0)
    .execute(server.test_db.pool())
    .await?;
    assert_eq!(made.rows_affected(), u64::try_from(count)?);
    Ok(())
}

async fn history(server: &Server, page: PageId) -> Result<PageHistory> {
    Ok(server.db().page_history(&server.scope, page).await?)
}

/// The numbers in the titles.
fn numbers(list: &VersionList) -> Result<Vec<i32>> {
    let titles = list.items.iter().map(|version| version.title.as_str());
    let numbers = titles.map(|title| title.trim_start_matches("Then ").parse());
    Ok(numbers.collect::<Result<_, _>>()?)
}

fn name(text: &str) -> Result<VersionName> {
    Ok(VersionName::try_from(text.to_owned())?)
}

#[tokio::test]
async fn versions_come_newest_first_and_in_parts_that_fit_together() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.restricted;
    many(&server, page, 120).await?;
    // The clock that makes the ids was set back meanwhile.
    server
        .run("UPDATE page_revision SET id = uuidv7(interval '-1 day') WHERE page_id = $1 AND seq > 60", page)
        .await?;
    let mine = history(&server, page).await?;
    let db = server.db();
    let first = db.versions(&mine, PartOf::default()).await?;
    assert_eq!(numbers(&first)?, (71..=120).rev().collect::<Vec<_>>());
    let newest = &first.items[0];
    assert_eq!(newest.letters_more, Some(10));
    assert_eq!((newest.cause, &newest.name), (VersionCause::Auto, &None));
    let by: Vec<_> = newest
        .contributors
        .iter()
        .map(|it| it.person.user_id)
        .collect();
    assert_eq!(by, [server.member()]);

    // One more is kept, and the one at the end of that part is deleted.
    for sql in [
        "INSERT INTO page_revision (workspace_id, id, page_id, generation, seq, writer, schema_version, cause, title,
                                    blocks, contributors)
         SELECT workspace_id, uuidv7(), id, 2, 1, uuidv7(), 1, 'auto', 'Then 121', '[]', '{}' FROM pages WHERE id = $1",
        "DELETE FROM page_revision WHERE page_id = $1 AND seq = 71",
    ] {
        server.run(sql, page).await?;
    }
    let second = db.versions(&mine, PartOf::behind(first.next)).await?;
    assert_eq!(numbers(&second)?, (21..=70).rev().collect::<Vec<_>>());
    let last = db.versions(&mine, PartOf::behind(second.next)).await?;
    assert_eq!(numbers(&last)?, (1..=20).rev().collect::<Vec<_>>());
    assert_eq!(last.next, None);
    // Before the first version the page was empty.
    assert_eq!(last.items[19].letters_more, Some(10));

    // Nobody has counted the letters of the new one, and the one after the gap is compared with what is there.
    let first = db.versions(&mine, PartOf::default()).await?;
    assert_eq!(numbers(&first)?[..2], [121, 120]);
    assert_eq!(first.items[0].letters_more, None);
    let after_the_gap = first.items.iter().find(|it| it.title.as_str() == "Then 72");
    assert_eq!(after_the_gap.context("no 72")?.letters_more, Some(20));

    // One by itself says the same.
    for wanted in first.items.iter().chain(&last.items) {
        let found = db.version(&mine, wanted.id).await?;
        assert_eq!(&found.version, wanted);
    }
    let oldest = db.version(&mine, last.items[19].id).await?;
    assert_eq!(oldest.before, None);
    let next = db.version(&mine, last.items[18].id).await?;
    assert_eq!(next.before, Some(last.items[19].id));
    server.close().await
}

#[tokio::test]
async fn only_whoever_may_edit_a_page_learns_of_its_versions() -> Result<()> {
    let server = Server::start().await?;
    let (db, a) = (server.db(), &server.world.a);
    let page = server.pages.extended;
    let version = db
        .versions(&history(&server, page).await?, PartOf::default())
        .await?;
    let version = version.items[0].id;
    let ask = async |who: &Scope| {
        let history = refused_as(db.page_history(who, page).await);
        let known = refusal(db.rename_version(who, page, version, None).await)?;
        // What they hear does not depend on whether there is such a version.
        let unknown = db.rename_version(who, page, VersionId::generate(), None);
        assert_eq!(refusal(unknown.await)?, known);
        assert_eq!(history, Some(known.code));
        anyhow::Ok(known.code)
    };
    let guest = scope(db, &a.guest, a.id).await?;
    assert_eq!(ask(&guest).await?, ApiErrorCode::Forbidden, "may comment");
    let reader = token_scope(&server.test_db, db, a, &a.member, TokenScope::Read).await?;
    assert_eq!(ask(&reader).await?, ApiErrorCode::Forbidden);
    let stranger = scope(db, &server.world.b.owner, server.world.b.id).await?;
    assert_eq!(ask(&stranger).await?, ApiErrorCode::NotFound);

    // By the address of another page of theirs.
    let other = history(&server, server.pages.root).await?;
    let elsewhere = db.version(&other, version).await;
    assert_eq!(refusal(elsewhere)?, Refusal::NO_VERSION);
    let elsewhere = db.version_text(&other, version, usize::MAX).await;
    assert_eq!(refusal(elsewhere)?, Refusal::NO_VERSION);
    let elsewhere = db.rename_version(&server.scope, server.pages.root, version, None);
    assert_eq!(refusal(elsewhere.await)?, Refusal::NO_VERSION);

    // In the trash.
    let kept = name("Kept")?;
    let known = db.rename_version(&server.scope, page, version, Some(&kept));
    known.await?;
    Tree::new(&server.test_db, a).trash(page).await?;
    assert_eq!(ask(&server.scope).await?, ApiErrorCode::NotFound);
    server.close().await
}

#[tokio::test]
async fn a_name_can_be_given_changed_and_taken_away() -> Result<()> {
    let server = Server::start().await?;
    let (db, page) = (server.db(), server.pages.restricted);
    many(&server, page, 2).await?;
    server
        .run(
            "UPDATE page_revision SET thinned = 2 WHERE page_id = $1",
            page,
        )
        .await?;
    let mine = history(&server, page).await?;
    let version = db.versions(&mine, PartOf::default()).await?.items[1].id;
    let thinned = async || {
        let thinned =
            "SELECT thinned::text FROM page_revision WHERE page_id = $1::uuid ORDER BY seq";
        let thinned = server
            .test_db
            .texts(thinned, &[&page.0.to_string()])
            .await?;
        anyhow::Ok(thinned.into_iter().flatten().collect::<Vec<_>>())
    };
    for text in ["Before the move", "Vor dem Umzug"] {
        let name = name(text)?;
        let renamed = db.rename_version(&server.scope, page, version, Some(&name));
        let renamed = renamed.await?;
        let named = db.version(&mine, version).await?.version;
        assert_eq!(renamed, named);
        assert_eq!(named.name, Some(name));
        assert_eq!(thinned().await?, ["2", "2"]);
    }
    db.rename_version(&server.scope, page, version, None)
        .await?;
    assert_eq!(db.version(&mine, version).await?.version.name, None);
    // It is as old as before, and nobody has looked at it as one without a name.
    assert_eq!(thinned().await?, ["0", "2"]);
    server.close().await
}

/// A room saves the text of several people together, and the line stands or falls with it.
#[tokio::test]
async fn a_restore_is_in_the_log_exactly_if_it_is_stored() -> Result<()> {
    let server = Server::start().await?;
    let (db, a) = (server.db(), &server.world.a);
    let page = server.pages.restricted;
    let program = token_scope(&server.test_db, db, a, &a.member, TokenScope::Write).await?;
    let restore = async |who: &Scope| {
        let (mut open, _tab) = server.typist(page, fresh_client()).await?;
        let receipt = who.logged_receipt(AuditAction::PageVersionRestored);
        let plan = Plan::append(vec![paragraph("As it was")], drop);
        open.edit_as_server(who.user_id(), plan.with(Arc::new(receipt)));
        batch(&open)
    };
    let log = async |who: &Scope| {
        let log = db.audit(who, PartOf::default()).await?.items.into_iter();
        let restores = log.filter(|it| it.action == AuditAction::PageVersionRestored);
        anyhow::Ok(restores.collect::<Vec<_>>())
    };
    let admin = scope(db, &a.admin, a.id).await?;

    let lost = restore(&server.scope).await?;
    server.write(page, &["Somebody was faster"]).await?;
    assert_eq!(server.save(&[&lost]).await?, [SaveResult::Conflict]);
    assert_eq!(log(&admin).await?, []);

    let stored = restore(&server.scope).await?;
    for _ in 0..2 {
        // The first answer was lost.
        assert_eq!(server.save(&[&stored]).await?, [SaveResult::Saved]);
    }
    let lines = log(&admin).await?;
    let [line] = &lines[..] else {
        anyhow::bail!("not one line: {lines:?}");
    };
    let actor = line.actor.as_ref().context("by nobody")?;
    assert_eq!(actor.user_id, server.member());
    // The page is the member's alone, and an admin is not told which one it is.
    assert_eq!((&line.subject, &line.detail), (&None, &None));
    let list = Tree::new(&server.test_db, a);
    let own = sqlx::query_scalar("SELECT access_list_id FROM pages WHERE id = $1");
    let own = own.bind(page.0).fetch_one(server.test_db.pool()).await?;
    let to = Grantee::User {
        user_id: a.admin.id,
    };
    list.grant(zettel_api::AccessListId(own), to, AccessLevel::View)
        .await?;
    assert_eq!(log(&admin).await?[0].subject, Some(page.0.to_string()));

    // The token is revoked while the text is on its way, and all of it is stored.
    let by_program = restore(&program).await?;
    server.test_db.run("DELETE FROM api_tokens", &[]).await?;
    assert_eq!(server.save(&[&by_program]).await?, [SaveResult::Saved]);
    let lines = log(&admin).await?;
    assert_eq!(lines.len(), 2);
    assert!(
        matches!(lines[0].via, zettel_api::AuditVia::Rest { .. }),
        "{lines:?}"
    );
    server.close().await
}
