//! Which pages a link shows, for a tree with every kind of page in it.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{
    AccessLevel, ApiErrorCode, Block, BlockContent, Grantee, Inline, LinkHref, Mark, PageId,
    ParentRef, PublicPage, PublicPageList, PublicReach,
};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Bodies, PublicLinks, Tree, World};

use super::{page, visit};
use crate::support::App;
use crate::tenancy::{send, uri};

/// How the page with the link is shared itself. What is below it is shared like it in each case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Itself {
    Inherited,
    Extended,
    Restricted,
}

/// The title of every page, with what it is below, what it does with the access from there, and whether a link of
/// `Shared` shows it.
const PAGES: [(&str, Option<&str>, Itself, bool); 13] = [
    ("Above", None, Itself::Inherited, false),
    ("Beside", Some("Above"), Itself::Inherited, false),
    ("Shared", Some("Above"), Itself::Inherited, true),
    ("Like it", Some("Shared"), Itself::Inherited, true),
    ("For more", Some("Like it"), Itself::Extended, true),
    ("Like that", Some("For more"), Itself::Inherited, true),
    ("For even more", Some("Like that"), Itself::Extended, true),
    ("For few", Some("Like it"), Itself::Restricted, false),
    ("Like few", Some("For few"), Itself::Inherited, false),
    ("More than few", Some("For few"), Itself::Extended, false),
    ("Secret", Some("Shared"), Itself::Restricted, false),
    ("Trashed", Some("Shared"), Itself::Inherited, false),
    ("Trashed too", Some("Trashed"), Itself::Inherited, false),
];

struct Stage {
    db: TestDb,
    app: App,
    world: World,
    pages: BTreeMap<&'static str, PageId>,
}

/// A line with a link of every kind to each page.
fn links_to(pages: &BTreeMap<&'static str, PageId>) -> Vec<Block> {
    let mut blocks = Vec::new();
    for page_id in pages.values().copied() {
        blocks.push(Block::new(BlockContent::PageLink { page_id }));
        let word = Inline::Text {
            text: "a word".to_owned(),
            marks: vec![Mark::Link {
                href: LinkHref::page(page_id),
            }],
        };
        let text = vec![word, Inline::PageLink { page_id }];
        blocks.push(Block::new(BlockContent::Paragraph { text }));
    }
    blocks
}

impl Stage {
    async fn new(shared: Itself) -> Result<Self> {
        let db = TestDb::new().await?;
        let world = World::create(&db).await?;
        let tree = Tree::new(&db, &world.a);
        let space = tree.team_space("General").await?;
        tree.grant(space.list, Grantee::Everyone, AccessLevel::Edit)
            .await?;
        let owner = Grantee::User {
            user_id: world.a.owner.id,
        };
        tree.grant(space.list, owner, AccessLevel::Full).await?;
        let mut pages: BTreeMap<&'static str, PageId> = BTreeMap::new();
        for (title, above, itself, _) in PAGES {
            let parent = match above {
                None => space.top(),
                Some(above) => ParentRef::Page {
                    page_id: *pages.get(above).context("not there yet")?,
                },
            };
            let id = tree.page(parent, title).await?;
            let itself = if title == "Shared" { shared } else { itself };
            let list = match itself {
                Itself::Inherited => None,
                Itself::Extended => Some(tree.extend(id).await?),
                Itself::Restricted => Some(tree.restrict(id).await?),
            };
            if let Some(list) = list {
                tree.grant(list, owner, AccessLevel::Full).await?;
            }
            pages.insert(title, id);
        }
        tree.trash(pages["Trashed"]).await?;
        let bodies = Bodies::new(&db, &world.a).await?;
        for id in pages.values() {
            bodies.write(*id, &links_to(&pages)).await?;
        }
        Ok(Self {
            app: App::new(&db),
            db,
            world,
            pages,
        })
    }

    async fn publish(&self, shows: PublicReach) -> Result<String> {
        let links = PublicLinks::new(&self.db, &self.world.a);
        let page = self.pages["Shared"];
        links.publish(page, &self.world.a.owner, shows).await
    }

    /// Fails if `text` has the title or the id of a page that is not in `shown`.
    fn names_only(&self, shown: &BTreeSet<&str>, text: &str) -> Result<()> {
        for (title, id) in &self.pages {
            let is_named =
                text.contains(&format!("\"{title}\"")) || text.contains(&id.0.to_string());
            ensure!(!is_named || shown.contains(title), "{title} is in {text}");
        }
        Ok(())
    }
}

/// What the table says is below a page, in the order in which it was made.
fn below(title: &str) -> Vec<&'static str> {
    let below = PAGES.iter().filter(|(_, above, ..)| *above == Some(title));
    let shown = below.filter(|(.., is_shown)| *is_shown);
    shown.map(|(title, ..)| *title).collect()
}

/// The way from `Shared` to a page, without it.
fn path(title: &str) -> Vec<&'static str> {
    let above = |title: &str| PAGES.iter().find(|it| it.0 == title).and_then(|it| it.1);
    let mut path = Vec::new();
    let mut at = title;
    while at != "Shared"
        && let Some(next) = above(at)
    {
        path.insert(0, next);
        at = next;
    }
    path
}

/// Every page through every route, with a link that shows `shown`.
async fn look_at_all(stage: &Stage, secret: &str, shown: &BTreeSet<&str>) -> Result<()> {
    let nothing = visit(&stage.app, secret, &page(PageId::generate())).await?;
    assert_eq!(nothing.refused_as()?, (404, ApiErrorCode::NotFound));
    for (title, id) in &stage.pages {
        let answers = [
            visit(&stage.app, secret, &page(*id)).await?,
            visit(&stage.app, secret, &format!("{}/below", page(*id))).await?,
        ];
        for answer in &answers {
            let text = String::from_utf8(answer.body.to_vec())?;
            stage
                .names_only(shown, &text)
                .with_context(|| (*title).to_owned())?;
        }
        if !shown.contains(title) {
            for answer in &answers {
                let is_same = (answer.status, &answer.body) == (nothing.status, &nothing.body);
                ensure!(is_same, "{title} can be told from nothing: {answer:?}");
            }
            // Nor can anybody go on after it in the list that it is missing from.
            let after = format!("{}/below?after={}", page(stage.pages["Shared"]), id.0);
            let after = visit(&stage.app, secret, &after).await?;
            assert_eq!(after.body, nothing.body, "{title}");
            continue;
        }
        let [read, list] = answers;
        let read: PublicPage = read.json()?;
        assert_eq!((read.page.page_id, read.page.title.as_str()), (*id, *title));
        let titles = |refs: &[zettel_api::PublicPageRef]| -> Vec<String> {
            refs.iter().map(|it| it.title.as_str().to_owned()).collect()
        };
        assert_eq!(titles(&read.path), path(title));
        let linked: BTreeSet<_> = titles(&read.linked).into_iter().collect();
        let expected: BTreeSet<_> = shown.iter().map(|it| (*it).to_owned()).collect();
        assert_eq!(linked, expected);
        let list: PublicPageList = list.json()?;
        let expected = if shown.len() == 1 {
            Vec::new()
        } else {
            below(title)
        };
        assert_eq!(
            (titles(&list.items), list.next),
            (expected.into_iter().map(str::to_owned).collect(), None)
        );
    }
    Ok(())
}

#[tokio::test]
async fn a_link_shows_what_is_shared_like_its_page_and_nothing_else() -> Result<()> {
    for itself in [Itself::Inherited, Itself::Extended, Itself::Restricted] {
        for shows in [
            PublicReach::PageAndBelow,
            PublicReach::PageBelowAndValues,
            PublicReach::Page,
        ] {
            let stage = Stage::new(itself).await?;
            let secret = stage.publish(shows).await?;
            let shown: BTreeSet<&str> = match shows {
                PublicReach::Page => BTreeSet::from(["Shared"]),
                PublicReach::PageAndBelow | PublicReach::PageBelowAndValues => {
                    let shown = PAGES.iter().filter(|(.., is_shown)| *is_shown);
                    shown.map(|(title, ..)| *title).collect()
                }
            };
            let opened: PublicPage = visit(&stage.app, &secret, "").await?.json()?;
            assert_eq!(
                (opened.page.title.as_str(), opened.shows),
                ("Shared", shows)
            );
            look_at_all(&stage, &secret, &shown)
                .await
                .with_context(|| format!("{itself:?}, {shows:?}"))?;
            stage.db.close().await?;
        }
    }
    Ok(())
}

/// A page that gets a list of its own, or goes to the trash, is gone for visitors with the next request.
#[tokio::test]
async fn a_page_that_is_restricted_or_trashed_later_is_not_there_any_more() -> Result<()> {
    for (way, body) in [
        ("/access/restrict", json!({ "keep": "current_people" })),
        ("/trash", Value::Null),
    ] {
        let stage = Stage::new(Itself::Inherited).await?;
        let secret = stage.publish(PublicReach::PageAndBelow).await?;
        let (first, inner) = (stage.pages["Like it"], stage.pages["For more"]);
        for inside in [first, inner] {
            let read = visit(&stage.app, &secret, &page(inside)).await?;
            assert_eq!(read.status, StatusCode::OK);
        }
        // Not only the page itself: its list was above the one of the page inside of it.
        let a = &stage.world.a;
        let at = uri(a, &format!("{}{way}", page(first)));
        let done = send(&stage.app, &a.owner, Method::POST, &at, body).await?;
        assert!(done.status.is_success(), "{way}: {done:?}");
        for inside in [first, inner] {
            let read = visit(&stage.app, &secret, &page(inside)).await?;
            assert_eq!(read.refused_as()?, (404, ApiErrorCode::NotFound), "{way}");
        }
        let list = format!("{}/below", page(stage.pages["Shared"]));
        let list: PublicPageList = visit(&stage.app, &secret, &list).await?.json()?;
        assert!(list.items.is_empty(), "{way}: {list:?}");
        stage.db.close().await?;
    }
    Ok(())
}

/// More than one part of a list.
#[tokio::test]
async fn a_long_list_comes_in_parts_and_none_is_missing() -> Result<()> {
    let stage = Stage::new(Itself::Inherited).await?;
    let secret = stage.publish(PublicReach::PageAndBelow).await?;
    let page_id = stage.pages["Like that"];
    let tree = Tree::new(&stage.db, &stage.world.a);
    let mut expected = vec![stage.pages["For even more"]];
    for number in 0..205 {
        expected.push(
            tree.page(ParentRef::Page { page_id }, &format!("{number}"))
                .await?,
        );
    }
    let mut found = Vec::new();
    let mut after = String::new();
    loop {
        let part = format!("{}/below{after}", page(page_id));
        let part: PublicPageList = visit(&stage.app, &secret, &part).await?.json()?;
        found.extend(part.items.iter().map(|it| it.page_id));
        let Some(next) = part.next else {
            break;
        };
        after = format!("?after={}", next.0);
    }
    assert_eq!(found, expected);
    stage.db.close().await
}

/// The text is the one that was settled last, not what people type at this moment. A page that nobody has written
/// on is empty, and so is one of whose text nothing was made yet.
#[tokio::test]
async fn a_visitor_reads_what_is_settled() -> Result<()> {
    let stage = Stage::new(Itself::Inherited).await?;
    let secret = stage.publish(PublicReach::PageAndBelow).await?;
    let shared = stage.pages["Shared"];
    let before = visit(&stage.app, &secret, "").await?;
    let bodies = Bodies::new(&stage.db, &stage.world.a).await?;
    let read =
        async |rest: &str| -> Result<PublicPage> { visit(&stage.app, &secret, rest).await?.json() };
    let typed = "UPDATE page_doc SET snapshot_seq = snapshot_seq + 5 WHERE page_id = $1::uuid";
    stage.db.run(typed, &[&shared.0.to_string()]).await?;
    assert_eq!(visit(&stage.app, &secret, "").await?.body, before.body);

    let page_id = shared;
    let tree = Tree::new(&stage.db, &stage.world.a);
    let new = tree.page(ParentRef::Page { page_id }, "New").await?;
    assert!(read(&page(new)).await?.blocks.is_empty());
    bodies.log(new, &["Not settled"]).await?;
    assert!(read(&page(new)).await?.blocks.is_empty());

    // One that is longer than most is asked for again, with memory for it.
    let long = tree.page(ParentRef::Page { page_id }, "Long").await?;
    let words = zettel_test_support::fixtures::paragraph(&"long ".repeat(100_000));
    bodies.write(long, std::slice::from_ref(&words)).await?;
    let blocks = read(&page(long)).await?.blocks;
    assert_eq!(blocks.len(), 1);
    assert!(serde_json::to_string(&blocks)?.len() > 500_000);
    stage.db.close().await
}

/// One page with two links, as `PublicWorld` has it. Whoever has the one for the page alone reads that page and
/// none below it, though the other link of the same page shows them.
#[tokio::test]
async fn a_link_for_the_page_alone_shows_nothing_below_beside_one_that_does() -> Result<()> {
    let stage = super::Stage::new().await?;
    let (alone, with_below) = (&stage.public.alone_secret, &stage.public.secret);
    let inside = page(stage.public.inside);
    let read: PublicPage = visit(&stage.app, alone, "").await?.json()?;
    assert_eq!(read.page.page_id, stage.public.open);
    let below = visit(&stage.app, alone, &inside).await?;
    assert_eq!(below.refused_as()?, (404, ApiErrorCode::NotFound));
    let below = visit(&stage.app, with_below, &inside).await?;
    assert!(below.status.is_success());
    stage.db.close().await
}
