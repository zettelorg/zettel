//! What whoever reads the text of a page is told about it beside that.

use anyhow::{Context as _, Result};
use zettel_api::{AccessLevel, NewPlace, Page, PageId, PathStep, Subpage, Subpages};
use zettel_db::{PageFacts, Refusal, Scope};
use zettel_test_support::fixtures::{TagWorld, Tree};

use super::support::{Stage, below, new, refusal};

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
    let (page, about) = (stage.read(member, p.child).await, budget.about);
    let page: Page = page.context("the member reads it")?;
    assert_eq!(
        (&about.title, &about.icon),
        (&page.node.title, &page.node.icon)
    );
    assert_eq!(about.edited_at, page.node.updated_at);
    assert_eq!(names(&about.way.path), ["General", "Plan"]);
    let slug = "SELECT slug FROM workspaces WHERE id = $1::uuid";
    let workspace = stage.world.a.id.0.to_string();
    let slug = stage.test_db.texts(slug, &[&workspace]).await?;
    assert_eq!(slug, [Some(about.way.workspace.as_str().to_owned())]);
    let tags: Vec<_> = budget.tags.iter().map(|tag| tag.as_str()).collect();
    assert_eq!(tags, ["internal", "Read me"]);
    assert_eq!(titles(&budget.subpages), ["Salaries"]);
    assert_eq!(budget.subpages.count.get(), 1);

    // The owner cannot open `Salaries`, and nothing says that there is something below `Budget`.
    let budget = facts(&stage, &stage.owner, p.child).await?;
    assert_eq!(
        (budget.subpages.pages, budget.subpages.count.get()),
        (vec![], 0)
    );
    // What is above the one page that the guest has is hidden, however much that is.
    let notes = facts(&stage, guest, p.extended).await?;
    assert_eq!(names(&notes.about.way.path), ["?"]);
    let refused = stage.db.page_access(guest, p.child, AccessLevel::View);
    assert_eq!(refusal(refused.await), Some(Refusal::NO_PAGE));

    // One in the trash can be read as well. What went there with it is not counted.
    let old = facts(&stage, member, p.trashed).await?;
    assert_eq!(names(&old.about.way.path), ["General"]);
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
    assert_eq!(names(&made.way.path), ["General", "Plan", "Notes for Gus"]);
    let read = facts(&stage, &stage.member, made.page.node.id).await?;
    assert_eq!(read.about.way, made.way);
    stage.close().await
}
