//! Who is told that a page is public: whoever can open it, whether a person asks, a program with a token, or an AI
//! client. Nobody learns it of a page that they cannot open, and nothing but the page's own answer says it.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result, bail};
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, Page, PageId, PageNode, PublicLinkPage, TokenScope, TreePage,
    WorkspacePublicLinks,
};

use super::{Stage, links, page, visit};
use crate::mcp::{Assistant, Told};
use crate::tenancy::{send, uri};

/// What a caller is told about one page: `None` if it is not there for them.
async fn by_token(stage: &Stage, secret: &str, at: &str) -> Result<Option<bool>> {
    let call = stage.app.call(Method::GET, at);
    let answer = call
        .header(header::AUTHORIZATION, format!("Bearer {secret}"))
        .send()
        .await?;
    match answer.status {
        StatusCode::OK => Ok(Some(answer.json::<Page>()?.is_public)),
        StatusCode::NOT_FOUND => Ok(None),
        other => bail!("{at}: {other}"),
    }
}

async fn by_tool(stage: &Stage, secret: &str, page: PageId) -> Result<Option<bool>> {
    let assistant = Assistant::new(&stage.app, secret);
    match assistant
        .call("get_page", json!({ "page_id": page }))
        .await?
    {
        Told::Done(page) => Ok(Some(page["is_public"].as_bool().context("not said")?)),
        refused if refused.code() == "not_found" => Ok(None),
        other => bail!("{other:?}"),
    }
}

#[tokio::test]
async fn a_program_and_an_ai_client_are_told_that_a_page_is_public_like_their_person() -> Result<()>
{
    let stage = Stage::new().await?;
    let (a, pages, public) = (&stage.world.a, &stage.pages, &stage.public);
    let read = TokenScope::Read;
    let member = a.api_token(&stage.db, &a.member, read).await?;
    let owner = a.api_token(&stage.db, &a.owner, read).await?;
    // The member's, for a space that none of these pages is in.
    let elsewhere = a.space_token(&stage.db, &a.member, read, pages.private.id);
    let elsewhere = elsewhere.await?;
    for (asked, of_member, of_owner) in [
        // Below the page that has the link.
        (public.inside, Some(true), Some(true)),
        (pages.root, Some(false), Some(false)),
        // It has a link, and only the member can open it.
        (pages.restricted, Some(true), None),
    ] {
        let at = uri(a, &page(asked));
        for (actor, secret, expected) in [
            (Some(&a.member), &member, of_member),
            (Some(&a.owner), &owner, of_owner),
            (None, &elsewhere, None),
        ] {
            if let Some(actor) = actor {
                let person = send(&stage.app, actor, Method::GET, &at, Value::Null).await?;
                let told = (person.status == StatusCode::OK)
                    .then(|| person.json::<Page>().map(|page| page.is_public));
                assert_eq!(told.transpose()?, expected, "{asked:?} for the person");
            }
            let told = by_token(&stage, secret, &at).await?;
            assert_eq!(told, expected, "{asked:?} for a program");
            let told = by_tool(&stage, secret, asked).await?;
            assert_eq!(told, expected, "{asked:?} for an AI client");
        }
    }

    // The same in the list of all pages: the marks of the person, neither more nor fewer.
    let marked = |pages: Vec<PageNode>| -> BTreeSet<PageId> {
        let marked = pages.into_iter().filter(|page| page.is_public);
        marked.map(|page| page.id).collect()
    };
    let at = uri(a, "/tree");
    let person = send(&stage.app, &a.member, Method::GET, &at, Value::Null).await?;
    let all = person.json::<TreePage>()?.items;
    let ids: Vec<PageId> = all.iter().map(|page| page.id).collect();
    let person = marked(all);
    assert!(person.contains(&public.open) && person.contains(&pages.restricted));
    let call = stage.app.call(Method::GET, &at);
    let program = call
        .header(header::AUTHORIZATION, format!("Bearer {member}"))
        .send()
        .await?;
    assert_eq!(marked(program.json::<TreePage>()?.items), person);
    let tool = Assistant::new(&stage.app, member.as_str());
    let mut told = tool
        .call("list_pages", json!({ "ids": ids }))
        .await?
        .done()?;
    let told = serde_json::from_value(told["items"].take())?;
    assert_eq!(marked(told), person);
    stage.db.close().await
}

/// An admin sees every link, and ends any of them, whatever they may do with its page. They learn no more about that page, and can do
/// nothing else with a link.
#[tokio::test]
async fn an_admin_ends_a_link_of_a_page_that_they_cannot_open() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, public) = (&stage.world.a, &stage.public);
    let all = uri(a, "/public-links");
    let admin = async |method, at: &str| send(&stage.app, &a.admin, method, at, Value::Null).await;
    let listed: WorkspacePublicLinks = admin(Method::GET, &all).await?.json()?;
    let hidden = listed
        .items
        .iter()
        .find(|it| it.link.id == public.restricted_link);
    let hidden = hidden.context("it is not listed")?;
    assert_eq!(hidden.page, PublicLinkPage::HiddenPage);
    // By its page, which would be a way to ask about that, and for its address: no.
    for (method, rest) in [
        (Method::DELETE, ""),
        (Method::POST, "/address/read"),
        (Method::POST, "/keeper"),
    ] {
        let link = links(
            a,
            stage.pages.restricted,
            Some((public.restricted_link, rest)),
        );
        let refused = admin(method, &link).await?;
        assert_eq!(refused.status, StatusCode::NOT_FOUND, "{link}");
    }
    let one = format!("{all}/{}", public.restricted_link.0);
    for actor in [&a.member, &a.guest] {
        let refused = send(&stage.app, actor, Method::DELETE, &one, Value::Null).await?;
        assert_eq!(refused.status, StatusCode::FORBIDDEN);
    }
    assert!(
        visit(&stage.app, &public.restricted_secret, "")
            .await?
            .status
            .is_success()
    );
    let log = "SELECT concat_ws(' ', action, detail, actor_id = $1::uuid) FROM audit_log WHERE action = 'public_link_ended'";
    let log = async || stage.db.texts(log, &[&a.admin.id.0.to_string()]).await;
    // The second time there is no such link, which is what was wanted, and nothing more is written down.
    for _ in 0..2 {
        let ended = admin(Method::DELETE, &one).await?;
        assert_eq!(
            (ended.status, ended.body.len()),
            (StatusCode::NO_CONTENT, 0)
        );
        let gone = visit(&stage.app, &public.restricted_secret, "").await?;
        assert_eq!(gone.refused_as()?, (410, ApiErrorCode::LinkInvalid));
        assert_eq!(
            log().await?,
            [Some("public_link_ended withdrawn t".to_owned())]
        );
    }
    // The other links go on, and one of another workspace is none here.
    let elsewhere = format!("{}/{}", uri(&stage.world.b, "/public-links"), public.link.0);
    let owner_of_b = &stage.world.b.owner;
    let none = send(
        &stage.app,
        owner_of_b,
        Method::DELETE,
        &elsewhere,
        Value::Null,
    )
    .await?;
    assert_eq!(none.status, StatusCode::NO_CONTENT);
    assert!(stage.visit("").await?.status.is_success());
    stage.db.close().await
}
