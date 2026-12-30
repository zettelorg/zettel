//! A place beside another page, and what is said about one that the caller cannot have.

use anyhow::{Context as _, Result};
use zettel_api::{AccessChangeConsent, ApiErrorCode, NewPlace, PageMove, Placement, TokenScope};

use super::support::{Stage, below, refusal};
use crate::support::{program, refused_as};

const ASK: AccessChangeConsent = AccessChangeConsent::Ask;
const ACCEPT: AccessChangeConsent = AccessChangeConsent::Accept;

/// Whoever is refused reads what they can do instead. A program hears whether it is its token that is not enough.
#[tokio::test]
async fn a_move_that_takes_full_access_says_so() -> Result<()> {
    let stage = Stage::new().await?;
    let pages = &stage.pages;
    let a = &stage.world.a;
    let secret = a.api_token(&stage.test_db, &a.owner, TokenScope::Write);
    let program = program(&stage.db, a, secret.await?).await?;
    // Each can put pages there, and other people read them.
    for (who, there, takes) in [
        (&stage.member, pages.private.top(), "full access"),
        (&program, pages.empty.top(), "the scope `full`"),
    ] {
        let to = PageMove {
            place: NewPlace::last_in(there),
            access_change: ACCEPT,
        };
        let moved = stage.db.move_page(who, pages.child, &to).await;
        let refused = refusal(moved).context("it is moved")?;
        assert_eq!(refused.code, ApiErrorCode::Forbidden);
        for word in ["who can see the page", takes, "choose a place"] {
            assert!(refused.message.contains(word), "{}", refused.message);
        }
    }
    stage.close().await
}

/// The place beside a page is found under the lock: where that page is when the other one gets there.
#[tokio::test]
async fn a_page_goes_beside_another_one_into_another_space() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        db, pages, owner, ..
    } = &stage;
    let there = stage
        .create(owner, NewPlace::last_in(pages.empty.top()), "There")
        .await?;
    let to = PageMove {
        place: NewPlace::before(there.node.id),
        access_change: ASK,
    };
    let asked = db.move_page(owner, pages.child, &to).await;
    assert_eq!(refused_as(asked), Some(ApiErrorCode::AccessWouldChange));
    let access_change = ACCEPT;
    let to = PageMove {
        access_change,
        ..to
    };
    let moved = db.move_page(owner, pages.child, &to).await?;
    assert_eq!(moved.node.space_id, Some(pages.empty.id));
    let titles = stage.titles(pages.empty.top()).await?;
    assert_eq!(titles, ["Budget", "There"]);
    stage.close().await
}

/// The page beside which it goes says what it goes into, wherever that is.
#[tokio::test]
async fn a_neighbour_alone_says_where_a_page_goes() -> Result<()> {
    let stage = Stage::new().await?;
    let pages = &stage.pages;
    let mut made = Vec::new();
    for (place, title) in [
        (NewPlace::before(pages.child), "up"),
        (NewPlace::after(pages.child), "down"),
        (NewPlace::after(pages.root), "top"),
    ] {
        let page = stage.create(&stage.member, place, title).await?;
        made.push(page.node.placement);
    }
    let parent_id = pages.root;
    let below_root = Placement::Child { parent_id };
    assert_eq!(made, [below_root, below_root, Placement::Root]);
    let titles = stage.titles(below(pages.root)).await?;
    let at = |title: &str| titles.iter().position(|it| it == title);
    let child = at("Budget").context("it is there")?;
    assert_eq!((at("up"), at("down")), (Some(child - 1), Some(child + 1)));
    stage.close().await
}

/// A guest sees this page and nothing of what it is in. They are told no more than that, and put nothing there.
#[tokio::test]
async fn nothing_goes_beside_a_page_that_is_in_something_hidden() -> Result<()> {
    let stage = Stage::new().await?;
    let pages = &stage.pages;
    for place in [
        NewPlace::before(pages.extended),
        NewPlace::after(pages.extended),
    ] {
        let made = stage.create(&stage.guest, place, "x").await;
        assert_eq!(refused_as(made), Some(ApiErrorCode::Forbidden));
    }
    let seen = stage.read(&stage.guest, pages.extended).await;
    let seen = seen.context("the guest reads it")?;
    assert_eq!(seen.node.placement, Placement::Detached);
    stage.close().await
}
