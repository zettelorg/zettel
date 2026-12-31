//! Who is told that a page is public: whoever can open it, whether a person asks, a program with a token, or an AI
//! client. Nobody learns it of a page that they cannot open, and nothing but the page's own answer says it.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result, bail};
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use zettel_api::{
    Page, PageId, PageNode, PublicLinkEnding, TokenScope, TreePage, WorkspacePublicLinks,
};

use super::{Stage, links, page};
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
        StatusCode::OK => Ok(Some(answer.json::<Page>()?.node.is_public)),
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
        Told::Done(page) => Ok(Some(
            page["node"]["is_public"].as_bool().context("not said")?,
        )),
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
                    .then(|| person.json::<Page>().map(|page| page.node.is_public));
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

/// An admin sees every link, and can end only those of pages that they have full access to. The list says which.
#[tokio::test]
async fn the_list_of_links_says_what_the_admin_may_do_with_each_page() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, public) = (&stage.world.a, &stage.public);
    let at = uri(a, "/public-links");
    let mut endings = Vec::new();
    for actor in [&a.owner, &a.admin] {
        let listed = send(&stage.app, actor, Method::GET, &at, Value::Null).await?;
        let listed: WorkspacePublicLinks = listed.json()?;
        let pages: Vec<Value> = listed
            .items
            .iter()
            .map(|listed| serde_json::to_value(&listed.page))
            .collect::<Result<_, _>>()?;
        let open = pages
            .iter()
            .find(|page| page["page_id"] == json!(public.open));
        let ending = open.context("the page of the first link")?["ending"].clone();
        endings.push(serde_json::from_value::<PublicLinkEnding>(ending)?);
        // The page that only the member can open says nothing about that, like it has no name.
        let hidden = json!({ "kind": "hidden_page" });
        assert!(pages.contains(&hidden), "{pages:?}");
    }
    // Everybody may edit what is in that space, and its owner has full access.
    assert_eq!(
        endings,
        [PublicLinkEnding::Allowed, PublicLinkEnding::TakesFullAccess]
    );
    for one in [None, Some((public.link, ""))] {
        let link = links(a, public.open, one);
        let refused = send(&stage.app, &a.admin, Method::DELETE, &link, Value::Null).await?;
        assert_eq!(refused.status, StatusCode::FORBIDDEN);
    }
    assert!(stage.visit("").await?.status.is_success());
    stage.db.close().await
}
