//! What whoever reads the text of a page is told about it beside that.

use anyhow::{Context as _, Result};
use zettel_api::{AccessLevel, LiveOrTrashed, NewPlace, Page, PageId, PathStep, Subpage, Subpages};
use zettel_db::{PageFacts, Refusal, Scope};
use zettel_test_support::fixtures::{AssistantWorld, TagWorld, Tree};

use super::support::{Stage, below, new, refusal};
use crate::support::{scope, session_hash};

fn name(step: &PathStep) -> &str {
    match step {
        PathStep::Space { name } => name.as_str(),
        PathStep::Page { title } => title.as_str(),
        PathStep::Hidden => "?",
    }
}

/// Each step as its name, and `?` for one that is hidden.
fn names(path: &[PathStep]) -> Vec<&str> {
    path.iter().map(name).collect()
}

async fn facts(stage: &Stage, reader: &Scope, page: PageId) -> Result<PageFacts> {
    let access = stage.db.page_access(reader, page, AccessLevel::View);
    Ok(stage.db.page_facts(&access.await?).await?)
}

fn titles(subpages: &Subpages) -> Vec<&str> {
    let pages = subpages.pages.iter();
    pages.map(|Subpage { title, .. }| title.as_str()).collect()
}

#[tokio::test]
async fn a_page_says_where_it_is_and_what_is_below_it_as_far_as_its_reader_may_know() -> Result<()>
{
    let stage = Stage::new().await?;
    TagWorld::create(&stage.test_db, &stage.world.a, &stage.pages).await?;
    let (p, member, guest) = (&stage.pages, &stage.member, &stage.guest);

    let budget = facts(&stage, member, p.child).await?;
    let page = stage.read(member, p.child).await;
    let page: Page = page.context("the member reads it")?;
    assert_eq!(
        (&budget.title, &budget.icon),
        (&page.node.title, &page.node.icon)
    );
    assert_eq!(budget.edited_at, page.node.updated_at);
    assert_eq!(budget.state, LiveOrTrashed::Live);
    assert_eq!(names(&budget.way.path), ["General", "Plan"]);
    // This handle does not know where its server is.
    let address = format!("/w/{}/p/{}", stage.world.a.slug, p.child.0.simple());
    assert_eq!(budget.way.url, address);
    let tags: Vec<_> = budget.tags.iter().map(|tag| tag.as_str()).collect();
    assert_eq!(tags, ["internal", "Read me"]);
    assert_eq!(titles(&budget.subpages), ["Salaries"]);
    assert_eq!(budget.subpages.count.get(), 1);
    let told = budget;

    // The owner cannot open `Salaries`, and nothing says that there is something below `Budget`.
    let budget = facts(&stage, &stage.owner, p.child).await?;
    assert_eq!(
        (budget.subpages.pages, budget.subpages.count.get()),
        (vec![], 0)
    );
    // What is above the one page that the guest has is hidden, however much that is.
    let notes = facts(&stage, guest, p.extended).await?;
    assert_eq!(names(&notes.way.path), ["?"]);
    // Whatever answers with a page says the same of where it is.
    for (who, page, facts) in [(guest, p.extended, &notes), (member, p.child, &told)] {
        let read = stage.read(who, page).await.context("it is theirs")?;
        assert_eq!((&read.path, &read.url), (&facts.way.path, &facts.way.url));
    }
    let refused = stage.db.page_access(guest, p.child, AccessLevel::View);
    assert_eq!(refusal(refused.await), Some(Refusal::NO_PAGE));

    // One in the trash can be read as well. What went there with it is not counted.
    let old = facts(&stage, member, p.trashed).await?;
    assert_eq!(names(&old.way.path), ["General"]);
    assert_eq!(old.state, LiveOrTrashed::Trashed);
    assert_eq!(old.subpages.count.get(), 0);
    stage.close().await
}

/// It was let in, and has lost the page since.
#[tokio::test]
async fn whoever_has_lost_a_page_is_told_nothing_about_it() -> Result<()> {
    let stage = Stage::new().await?;
    let access = stage
        .db
        .page_access(&stage.guest, stage.pages.extended, AccessLevel::View)
        .await?;
    let id = stage.world.a.guest.id.0.to_string();
    let ends = "DELETE FROM access_grants WHERE user_id = $1::uuid";
    assert!(stage.test_db.run(ends, &[&id]).await? > 0);
    let told = stage.db.page_facts(&access).await;
    assert_eq!(refusal(told), Some(Refusal::NO_PAGE));
    stage.close().await
}

#[tokio::test]
async fn the_first_fifty_pages_below_are_named_and_all_are_counted() -> Result<()> {
    let stage = Stage::new().await?;
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let page = tree.page(stage.pages.team.top(), "Recipes").await?;
    let most = Subpages::MAX_SHOWN;
    let mut made = Vec::new();
    for number in 0..most + 3 {
        made.push(tree.page(below(page), &format!("Soup {number}")).await?);
    }
    // One of them is only for its author, and one is in the trash.
    tree.restrict(made[1]).await?;
    tree.trash(made[2]).await?;
    let told = facts(&stage, &stage.member, page).await?.subpages;
    assert_eq!(told.count.get(), most + 1);
    let ids: Vec<_> = told.pages.iter().map(|page| page.id).collect();
    let expected: Vec<_> = [&made[..1], &made[3..]].concat();
    assert_eq!(ids, expected[..usize::from(most)]);
    stage.close().await
}

/// The answer to whoever makes a page has it, so it is read before the page is stored for good.
#[tokio::test]
async fn a_new_page_says_where_it_is() -> Result<()> {
    let stage = Stage::new().await?;
    let new = new(NewPlace::last_in(below(stage.pages.extended)), "New")?;
    let made = stage.db.create_page(&stage.member, &new).await?;
    assert_eq!(names(&made.path), ["General", "Plan", "Notes for Gus"]);
    let read = facts(&stage, &stage.member, made.node.id).await?;
    assert_eq!((read.way.path, read.way.url), (made.path, made.url));
    stage.close().await
}

/// What a page is told of goes to a provider of language models if the assistant asks.
#[tokio::test]
async fn an_address_begins_with_the_server_but_for_the_assistant() -> Result<()> {
    let stage = Stage::new().await?;
    let origin = "https://notes.example.org";
    let db = stage.db.clone().with_origin(origin);
    let a = &stage.world.a;
    // The owner has agreed to be shown by it.
    AssistantWorld::create(&stage.test_db, a).await?;
    AssistantWorld::open(&stage.test_db, stage.pages.team.id).await?;
    let person = scope(&db, &a.owner, a.id).await?;
    let assistant = db.assistant_by_session(&session_hash(&a.owner)?).await?;
    let assistant = db.enter(&assistant.context("not signed in")?, a.id).await?;
    let path = format!("/w/{}/p/{}", a.slug, stage.pages.child.0.simple());
    for (who, url) in [(&person, format!("{origin}{path}")), (&assistant, path)] {
        let page = db.page_access(who, stage.pages.child, AccessLevel::View);
        let page = page.await?;
        assert_eq!(db.page_facts(&page).await?.way.url, url);
        assert_eq!(db.page(&page).await?.url, url);
    }
    stage.close().await
}
