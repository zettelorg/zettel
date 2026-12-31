//! Who gets which pages.

use anyhow::Result;
use axum::http::{HeaderName, StatusCode, header};
use zettel_api::{ApiErrorCode, PageId, TokenScope};

use super::support::{By, Stage};

/// The one rule: an export has the pages that the tree shows to the same reader, all of them and no others, and
/// says nothing of the rest.
async fn has_what_the_tree_has(stage: &Stage, by: By<'_>, who: &str) -> Result<Vec<PageId>> {
    let tree = stage.tree(by).await?;
    for format in ["markdown", "html"] {
        let export = stage
            .export(by, &format!("/export?format={format}"))
            .await?;
        let records = export.records()?;
        let exported: Vec<PageId> = records.keys().copied().collect();
        let shown: Vec<PageId> = tree.iter().copied().collect();
        assert_eq!(exported, shown, "{who}, {format}");
        let manifest = export.manifest()?;
        assert_eq!(manifest.counts.pages, u64::try_from(shown.len())?, "{who}");
        for (page, title) in stage.titles() {
            assert_eq!(
                export.says(title),
                tree.contains(&page),
                "{who}, {format}: {title}"
            );
            // No page of the fixtures links to one that a reader of it cannot open.
            let id = page.0.to_string();
            assert_eq!(
                export.says(&id),
                tree.contains(&page),
                "{who}, {format}: the id of {title}"
            );
        }
    }
    Ok(tree.into_iter().collect())
}

#[tokio::test]
async fn everybody_gets_the_pages_that_they_can_open_and_hears_of_no_others() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    let owner = has_what_the_tree_has(&stage, By::Person(&a.owner), "the owner").await?;
    let admin = has_what_the_tree_has(&stage, By::Person(&a.admin), "the admin").await?;
    let member = has_what_the_tree_has(&stage, By::Person(&a.member), "the member").await?;
    let guest = has_what_the_tree_has(&stage, By::Person(&a.guest), "the guest").await?;
    // Whoever runs the workspace opens no page of others by exporting it.
    for (who, got) in [("the owner", &owner), ("the admin", &admin)] {
        assert!(got.contains(&pages.root), "{who}");
        assert!(
            !got.contains(&pages.diary),
            "{who} has the diary of the member"
        );
        assert!(
            !got.contains(&pages.restricted),
            "{who} has a page of the member alone"
        );
    }
    assert!(admin.contains(&pages.shared) && !owner.contains(&pages.shared));
    for mine in [pages.diary, pages.restricted, pages.shared, pages.root] {
        assert!(member.contains(&mine));
    }
    assert_eq!(guest, {
        let mut theirs = vec![pages.extended, stage.bodies.damaged];
        theirs.sort();
        theirs
    });
    stage.db.close().await
}

#[tokio::test]
async fn a_program_exports_what_its_token_reads_and_each_page_is_counted() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    let whole = stage
        .world
        .a
        .api_token(&stage.db, &a.member, TokenScope::Read)
        .await?;
    let by_member = has_what_the_tree_has(&stage, By::Person(&a.member), "the member").await?;
    let by_token = has_what_the_tree_has(&stage, By::Program(&whole), "a token").await?;
    assert_eq!(by_token, by_member);
    stage.state.store_token_reads().await;
    // Twice, as Markdown and as HTML. The token of the fixtures has read something before.
    let counted = "SELECT sum(pages)::text FROM token_reads WHERE token_id <> $1::uuid";
    let (pages_read, other) = ((2 * by_token.len()).to_string(), a.token.0.to_string());
    assert_eq!(
        stage.db.texts(counted, &[&other]).await?,
        [Some(pages_read)]
    );

    // One for a space gets that space, wherever it asks.
    let team = pages.team.id;
    let confined = a
        .space_token(&stage.db, &a.member, TokenScope::Read, team)
        .await?;
    let got =
        has_what_the_tree_has(&stage, By::Program(&confined), "a token for one space").await?;
    assert!(got.contains(&pages.root) && !got.contains(&pages.diary));
    let by = By::Program(&confined);
    let space = stage
        .export(by, &format!("/spaces/{}/export", team.0))
        .await?;
    assert_eq!(space.records()?.into_keys().collect::<Vec<_>>(), got);
    for elsewhere in [
        format!("/spaces/{}/export", pages.private.id.0),
        format!("/pages/{}/export", pages.diary.0),
        format!("/pages/{}/export", pages.shared.0),
    ] {
        let refused = stage.get(by, &elsewhere).await?;
        assert_eq!(
            refused.refused_as()?,
            (404, ApiErrorCode::NotFound),
            "{elsewhere}"
        );
    }
    stage.db.close().await
}

#[tokio::test]
async fn a_space_and_a_page_are_exported_with_what_their_reader_can_open_below() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    let ids = |mut pages: Vec<PageId>| {
        pages.sort();
        pages
    };
    let team = format!("/spaces/{}/export", pages.team.id.0);
    let of_member = stage.export(By::Person(&a.member), &team).await?;
    let all = ids(vec![
        pages.root,
        pages.child,
        pages.restricted,
        pages.extended,
        stage.bodies.damaged,
    ]);
    assert_eq!(of_member.records()?.into_keys().collect::<Vec<_>>(), all);
    // Without a folder for the space.
    assert_eq!(of_member.names[0], "Plan.md");
    assert!(of_member.entries.contains_key("Plan/Budget/Salaries.md"));

    let budget = format!("/pages/{}/export", pages.child.0);
    let of_member = stage.export(By::Person(&a.member), &budget).await?;
    let below = ids(vec![pages.child, pages.restricted]);
    assert_eq!(of_member.records()?.into_keys().collect::<Vec<_>>(), below);
    assert_eq!(of_member.names[0], "Budget.md");
    // The owner cannot open what is below it, and is told nothing of it.
    let of_owner = stage.export(By::Person(&a.owner), &budget).await?;
    assert_eq!(
        of_owner.records()?.into_keys().collect::<Vec<_>>(),
        [pages.child]
    );
    assert!(!of_owner.says("Salaries") && !of_owner.says(&pages.restricted.0.to_string()));
    assert!(of_owner.manifest()?.left_out.is_empty());
    assert!(!of_owner.entries.contains_key("Left out.txt"));
    stage.db.close().await
}

#[tokio::test]
async fn nobody_exports_what_they_cannot_open() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, b, pages) = (&stage.world.a, &stage.world.b, &stage.pages);
    let page = |page: PageId| format!("/pages/{}/export", page.0);
    let space = |space| format!("/spaces/{}/export", space);
    let not_found = (404, ApiErrorCode::NotFound);
    let mut answers = Vec::new();
    for (who, what) in [
        (&a.guest, page(pages.root)),
        (&a.owner, page(pages.diary)),
        (&a.admin, page(pages.restricted)),
        (&a.owner, page(pages.orphaned)),
        (&a.owner, page(PageId::generate())),
        (&a.member, space(pages.closed.id.0)),
        (&a.owner, space(pages.private.id.0)),
        // Of another workspace, whose pages they can open there.
        (&b.owner, "/export".to_owned()),
        (&b.member, page(pages.root)),
    ] {
        let refused = stage.get(By::Person(who), &what).await?;
        assert_eq!(refused.refused_as()?, not_found, "{what}");
        answers.push(String::from_utf8(refused.body.to_vec())?);
    }
    // What is there and what is not are refused in the same words, by kind.
    answers.sort();
    answers.dedup();
    assert_eq!(answers.len(), 3, "{answers:?}");

    let nobody = stage
        .app
        .get(&format!("/api/workspaces/{}/export", a.id.0))
        .await?;
    assert_eq!(nobody.refused_as()?, (401, ApiErrorCode::Unauthenticated));
    // A guest has pages, and no spaces.
    let team = space(pages.team.id.0);
    let guest = stage.get(By::Person(&a.guest), &team).await?;
    assert_eq!(guest.refused_as()?, (403, ApiErrorCode::Forbidden));
    let trashed = stage
        .get(By::Person(&a.owner), &page(pages.trashed))
        .await?;
    assert_eq!(trashed.refused_as()?, (409, ApiErrorCode::PageTrashed));
    let unknown = stage
        .get(By::Person(&a.owner), "/export?format=pdf")
        .await?;
    assert_eq!(unknown.refused_as()?, (400, ApiErrorCode::BadRequest));
    stage.db.close().await
}

/// Another site can make a browser follow a link, and the cookie goes along. It would read nothing, but the
/// person has one turn to export, so that link begins nothing. A program is not a browser that was sent.
#[tokio::test]
async fn a_link_on_another_site_begins_no_export() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let sent = |by, rest: &str, from: &'static str| {
        let call = stage.call(by, rest);
        call.header(HeaderName::from_static("sec-fetch-site"), from)
            .send()
    };
    let page = format!("/pages/{}/export", stage.pages.root.0);
    let space = format!("/spaces/{}/export", stage.pages.team.id.0);
    for rest in ["/export", page.as_str(), space.as_str()] {
        for from in ["cross-site", "same-site"] {
            let answer = sent(By::Person(&a.member), rest, from).await?;
            let refused = (403, ApiErrorCode::CrossOrigin);
            assert_eq!(answer.refused_as()?, refused, "{rest} {from}");
        }
        for from in ["same-origin", "none"] {
            let answer = sent(By::Person(&a.member), rest, from).await?;
            assert_eq!(answer.status, StatusCode::OK, "{rest} {from}");
        }
        // Somebody who clicks on such a link gets the app, in place of the page that they were on.
        let mut click = stage.call(By::Person(&a.member), rest);
        for (name, said) in [
            ("sec-fetch-site", "cross-site"),
            ("sec-fetch-mode", "navigate"),
            ("sec-fetch-dest", "document"),
        ] {
            click = click.header(HeaderName::from_static(name), said);
        }
        let answer = click.send().await?;
        assert_eq!(answer.status, StatusCode::SEE_OTHER, "{rest}");
        assert_eq!(answer.headers[header::LOCATION], "/", "{rest}");
    }
    // What a browser may read from elsewhere is as it was.
    let tree = sent(By::Person(&a.member), "/tree", "cross-site").await?;
    assert_eq!(tree.status, StatusCode::OK);
    stage.db.close().await
}
