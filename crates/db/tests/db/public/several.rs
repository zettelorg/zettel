//! Several links of one page: what each of them shows, how each ends, how many there may be, and who gets an
//! address again.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessLevel, ApiErrorCode, GrantChange, Grantee, PageId, PartOf, PublicLinkAddress,
    PublicLinkId, PublicLinkSecret, PublicLinkSettings, PublicLinksSwitch, SetGrant, TokenScope,
};
use zettel_db::public::{
    AskedAddress, ClosedAddress, KeptAddress, LinksOfPage, SealedAddress, StoredAddress,
};
use zettel_db::{Db, DbError, Refusal, Scope};
use zettel_test_support::fixtures::AssistantWorld;

use super::consent::{is_public, is_shown};
use super::kept::full;
use super::told::{lists, names, told};
use super::{
    ALONE, FOR_EVER, address, address_with, end, end_all, log, new_address, opened, publish,
    publish_as, to, visitor,
};
use crate::support::{refusal, refused_as, scope, session_hash, token_scope};
use crate::tree::support::Stage;

async fn links_of(db: &Db, who: &Scope, page: PageId) -> Result<Vec<PublicLinkId>> {
    let page = db.page_access(who, page, AccessLevel::Full).await?;
    let links = db.page_public_links(&page).await?.items;
    Ok(links.into_iter().map(|link| link.id).collect())
}

#[tokio::test]
async fn each_link_of_a_page_shows_what_it_says_and_ends_alone() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, owner) = (&stage.db, &stage.pages, &stage.owner);
    let (alone, of_page) = publish_as(db, owner, pages.root, &ALONE).await?;
    let mut signals = db.signals();
    let (with_below, of_all) = publish(db, owner, pages.root).await?;
    let below = lists([
        (pages.team.list, &[pages.root, pages.child]),
        (pages.extended_list, &[pages.extended]),
    ]);
    assert_eq!(told(&mut signals), below, "a link that shows more");
    // The newest first.
    assert_eq!(
        links_of(db, owner, pages.root).await?,
        [with_below.id, alone.id]
    );

    // Whoever has the address of the first reads the page, and nothing that only the second shows.
    assert!(is_shown(db, &of_page, pages.root).await?);
    assert!(!is_shown(db, &of_page, pages.child).await?);
    let first = visitor(db, &of_page).await?.context("it does not work")?;
    let under = db
        .visited_below(&first, pages.root, PartOf::default())
        .await?;
    assert_eq!(under.items.len(), 0);
    assert!(is_shown(db, &of_all, pages.child).await?);
    assert!(is_public(db, owner, pages.child).await?);

    // A third one shows nothing new. Its readers are told all the same, and of its end as well: nobody asks what
    // the other links show, because one of them may be ending at that moment (`beside.rs`).
    let (third, of_third) = publish(db, owner, pages.root).await?;
    assert_eq!(told(&mut signals), below, "a third one");
    end(db, owner, pages.root, &third).await?;
    assert_eq!(told(&mut signals), below, "its end");
    assert!(visitor(db, &of_third).await?.is_none());
    assert!(is_shown(db, &of_all, pages.child).await?);

    // The one with the pages below ends: the other goes on, and the mark stays on its page alone.
    end(db, owner, pages.root, &with_below).await?;
    assert!(visitor(db, &of_all).await?.is_none());
    assert!(is_shown(db, &of_page, pages.root).await?);
    assert!(is_public(db, owner, pages.root).await?);
    assert!(!is_public(db, owner, pages.child).await?);
    assert_eq!(told(&mut signals), below, "the pages below are not shown");
    assert_eq!(links_of(db, owner, pages.root).await?, [alone.id]);

    // The last one takes the mark off.
    end(db, owner, pages.root, &alone).await?;
    assert!(visitor(db, &of_page).await?.is_none());
    assert!(!is_public(db, owner, pages.root).await?);
    let only_the_page = lists([(pages.team.list, &[pages.root])]);
    assert_eq!(told(&mut signals), only_the_page);
    stage.close().await
}

/// Changing what one of two links shows tells the readers of what it showed, whatever the other one shows.
#[tokio::test]
async fn a_change_of_what_one_link_shows_is_told_whatever_the_other_shows() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, owner) = (&stage.db, &stage.pages, &stage.owner);
    let (first, _) = publish(db, owner, pages.root).await?;
    let (second, _) = publish(db, owner, pages.root).await?;
    let mut signals = db.signals();
    let it = (pages.root, second.id);
    db.change_public_link(owner, it, &to(&ALONE)).await?;
    let below = told(&mut signals);
    assert!(names(&below, pages.child), "the other shows them still");
    assert!(is_public(db, owner, pages.child).await?);
    db.change_public_link(owner, (pages.root, first.id), &to(&ALONE))
        .await?;
    assert_eq!(told(&mut signals), below);
    assert!(!is_public(db, owner, pages.child).await?);

    // A link is changed and ended by the page that it is of, and by no other.
    publish(db, owner, pages.extended).await?;
    let other = (pages.extended, first.id);
    let changed = db.change_public_link(owner, other, &to(&FOR_EVER)).await;
    assert_eq!(refused_as(changed), Some(ApiErrorCode::NotFound));
    let another = address(owner, first.id).0;
    let renewed = db.renew_public_link(owner, pages.extended, &another).await;
    assert_eq!(refused_as(renewed), Some(ApiErrorCode::NotFound));
    let shown = db
        .show_public_link_address(owner, pages.extended, first.id, &opened)
        .await;
    assert_eq!(refused_as(shown), Some(ApiErrorCode::NotFound));
    end(db, owner, pages.extended, &first).await?;
    assert_eq!(
        links_of(db, owner, pages.root).await?,
        [second.id, first.id]
    );
    assert_eq!(links_of(db, owner, pages.extended).await?.len(), 1);
    stage.close().await
}

/// Every link has somebody who answers for it, and ends when that one cannot do everything with the page any
/// more. The link of somebody else on the same page is none of that.
#[tokio::test]
async fn a_link_ends_with_its_own_keeper_and_the_others_of_the_page_stay() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    let (owner, member) = (&stage.owner, &stage.member);
    let page = pages.restricted;
    db.set_page_grant(member, page, full(owner)).await?;
    let (_, of_member) = publish(db, member, page).await?;
    let (_, of_owner) = publish_as(db, owner, page, &ALONE).await?;
    let (taken, of_taken) = publish(db, member, page).await?;
    // The owner changes one of the member's, and answers for it from then on.
    db.change_public_link(owner, (page, taken.id), &to(&taken.settings))
        .await?;
    let before = log(&stage.test_db).await?.len();

    let mut signals = db.signals();
    let away = SetGrant {
        grantee: Grantee::User {
            user_id: member.user_id(),
        },
        change: GrantChange::Remove,
    };
    db.set_page_grant(owner, page, away).await?;
    assert!(visitor(db, &of_member).await?.is_none());
    assert!(visitor(db, &of_owner).await?.is_some());
    assert!(visitor(db, &of_taken).await?.is_some());
    assert!(is_public(db, owner, page).await?);
    let lines = log(&stage.test_db).await?.split_off(before);
    assert_eq!(lines, ["owner-a public_link_ended keeper_lost_access"]);
    // What the page shows is the same as before. Its readers are told of the end all the same: nobody asks what
    // the links that stay show (`beside.rs`).
    assert!(names(&told(&mut signals), page));
    assert_eq!(links_of(db, owner, page).await?.len(), 2);
    stage.close().await
}

const ROWS: &str = "SELECT id::text FROM public_links WHERE page_id = $1::uuid";

#[tokio::test]
async fn a_page_has_at_most_twenty_links() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, owner) = (&stage.db, &stage.pages, &stage.owner);
    let page = pages.root;
    let id = page.0.to_string();
    let count = async || anyhow::Ok(stage.test_db.texts(ROWS, &[&id]).await?.len());
    let mut made = Vec::new();
    for _ in 0..PublicLinkSettings::MAX_PER_PAGE {
        made.push(publish(db, owner, page).await?);
    }
    assert_eq!(PublicLinkSettings::MAX_PER_PAGE, 20);
    let one_more = async || {
        db.create_public_link(owner, page, &FOR_EVER, &new_address(owner))
            .await
    };
    let said = refusal(one_more().await)?;
    assert_eq!(said.code, ApiErrorCode::Conflict);
    assert_eq!(
        said.message,
        "a page has at most 20 public links: end one that is not needed any more"
    );
    assert_eq!(count().await?, 20);
    // Another page has its own.
    publish(db, owner, pages.child).await?;
    // Another address is no other link.
    let (first, _) = &made[0];
    let renewed = address(owner, first.id).0;
    db.renew_public_link(owner, page, &renewed).await?;
    db.change_public_link(owner, (page, first.id), &to(&ALONE))
        .await?;

    // One whose time is over does not count, and is gone when somebody asks.
    let over = "UPDATE public_links SET ends_at = now() - interval '1 second' WHERE id = $1::uuid";
    let last = made[19].0.id.0.to_string();
    stage.test_db.run(over, &[&last]).await?;
    one_more().await?;
    assert_eq!(count().await?, 20);
    assert!(visitor(db, &made[19].1).await?.is_none());

    // Two people ask for the last place at one moment, and one of them gets it.
    end(db, owner, page, first).await?;
    let (one, other) = tokio::join!(one_more(), one_more());
    let refused = [refused_as(one), refused_as(other)];
    let conflicts = refused.iter().filter(|code| code.is_some()).count();
    assert_eq!(conflicts, 1, "{refused:?}");
    assert!(refused.contains(&Some(ApiErrorCode::Conflict)));
    assert_eq!(count().await?, 20);
    end_all(db, owner, page).await?;
    assert_eq!(count().await?, 0);
    stage.close().await
}

/// A link makes a page public and its address lets anybody in, so both are for a person at a browser. A program
/// with every right of that person is refused, and the assistant of the server is.
#[tokio::test]
async fn no_program_makes_changes_or_ends_a_link_or_gets_its_address() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, member) = (&stage.db, &stage.pages, &stage.member);
    let (a, page) = (&stage.world.a, pages.restricted);
    let (link, opens) = publish(db, member, page).await?;
    let mut programs = Vec::new();
    for reach in [TokenScope::Full, TokenScope::Admin] {
        let program = token_scope(&stage.test_db, db, a, &a.member, reach).await?;
        programs.push((program, Refusal::TAKES_A_PERSON));
    }
    let used = AssistantWorld::create(&stage.test_db, a).await?;
    used.agree(&stage.test_db, a, &a.member).await?;
    let assistant = db.assistant_by_session(&session_hash(&a.member)?).await?;
    let assistant = db.enter(&assistant.context("not signed in")?, a.id).await?;
    programs.push((assistant, Refusal::ASSISTANT_ONLY_READS));
    for (program, said) in &programs {
        let it = (page, link.id);
        let made = db
            .create_public_link(program, page, &FOR_EVER, &new_address(program))
            .await;
        assert_eq!(refusal(made)?, *said);
        let changed = db.change_public_link(program, it, &to(&ALONE)).await;
        assert_eq!(refusal(changed)?, *said);
        let taken = db.keep_public_link(program, it).await;
        assert_eq!(refusal(taken)?, *said);
        let another = address(program, link.id).0;
        let renewed = db.renew_public_link(program, page, &another).await;
        assert_eq!(refusal(renewed)?, *said);
        let shown = db
            .show_public_link_address(program, page, link.id, &opened)
            .await;
        assert_eq!(refusal(shown)?, *said);
        assert_eq!(refusal(end(db, program, page, &link).await)?, *said);
        assert_eq!(refusal(end_all(db, program, page).await)?, *said);
    }
    assert_eq!(links_of(db, member, page).await?, [link.id]);
    assert!(visitor(db, &opens).await?.is_some());
    assert_eq!(log(&stage.test_db).await?.len(), 1);
    stage.close().await
}

fn sealed(byte: u8) -> KeptAddress {
    let sealed = SealedAddress::new(vec![byte; SealedAddress::BYTES]);
    sealed.map_or(KeptAddress::ShownOnce, KeptAddress::Sealed)
}

/// What [`opened`] makes of [`sealed`].
fn given(byte: u8) -> AskedAddress {
    AskedAddress::Given(PublicLinkSecret::from_bytes(&[byte; 32]))
}

/// What is kept of an address goes to whoever has full access to the page, each time with a line in the log.
#[tokio::test]
async fn what_is_kept_of_an_address_is_handed_to_full_access_and_written_down() -> Result<()> {
    let stage = Stage::new().await?;
    let (pages, a) = (&stage.pages, &stage.world.a);
    let page = pages.restricted;
    let db = &stage.db;
    let member = scope(db, &a.member, a.id).await?;
    let (first, _) = address_with(&member, PublicLinkId::generate(), sealed(7));
    let link = db
        .create_public_link(&member, page, &FOR_EVER, &first)
        .await?;
    assert_eq!(link.address, PublicLinkAddress::Kept);
    let (once, _) = publish(db, &member, page).await?;
    assert_eq!(once.address, PublicLinkAddress::ShownOnce);
    let lines = async || {
        let all = log(&stage.test_db).await?.into_iter();
        let shown = all.filter(|line| line.contains("public_link_address_shown"));
        anyhow::Ok(shown.collect::<Vec<_>>())
    };

    // An owner and an admin of the workspace who cannot open the page, and whoever may only edit it.
    for other in [&stage.owner, &stage.admin, &stage.guest] {
        let shown = db
            .show_public_link_address(other, page, link.id, &opened)
            .await;
        assert_eq!(refused_as(shown), Some(ApiErrorCode::NotFound));
    }
    let editing = SetGrant {
        grantee: Grantee::User {
            user_id: stage.admin.user_id(),
        },
        change: GrantChange::Set {
            level: AccessLevel::Edit,
        },
    };
    db.set_page_grant(&member, page, editing).await?;
    let shown = db
        .show_public_link_address(&stage.admin, page, link.id, &opened)
        .await;
    assert_eq!(refused_as(shown), Some(ApiErrorCode::Forbidden));
    assert_eq!(lines().await?.len(), 0);

    // A server that cannot open it, with another key or with none, gives nothing out, and no line says otherwise.
    let shown = db
        .show_public_link_address(&member, page, link.id, &|_| Err(ClosedAddress::AnotherKey))
        .await?;
    assert_eq!(shown, AskedAddress::Closed(ClosedAddress::AnotherKey));
    assert_eq!(lines().await?.len(), 0);
    let of_the_link = |stored: &StoredAddress| {
        let is_it = (stored.place.link, stored.page) == (link.id, page)
            && stored.hash.as_bytes() == first.hash().as_bytes();
        opened(stored).and_then(|secret| {
            if is_it {
                Ok(secret)
            } else {
                Err(ClosedAddress::DamagedSealed)
            }
        })
    };
    let shown = db
        .show_public_link_address(&member, page, link.id, &of_the_link)
        .await?;
    assert_eq!(shown, given(7));
    // The line says which of the links of the page it was.
    let line = format!("member-a public_link_address_shown {}", link.id.0);
    assert_eq!(lines().await?, [line]);
    // Of one that has none, nothing is handed out, and nothing is written down.
    let shown = db
        .show_public_link_address(&member, page, once.id, &opened)
        .await?;
    assert_eq!(shown, AskedAddress::Closed(ClosedAddress::NotKept));
    assert_eq!(lines().await?.len(), 1);

    // A new address is kept in the place of the old one.
    let (second, _) = address_with(&member, link.id, sealed(8));
    let renewed = db.renew_public_link(&member, page, &second).await?;
    assert_eq!(renewed.address, PublicLinkAddress::Kept);
    // That hands out a secret too, and its line names the link in the same way.
    let told = format!("member-a public_link_renewed {}", link.id.0);
    assert!(log(&stage.test_db).await?.contains(&told));
    let shown = db
        .show_public_link_address(&member, page, link.id, &opened)
        .await?;
    assert_eq!(shown, given(8));
    assert_eq!(lines().await?.len(), 2);
    // One without anything kept takes away what was kept.
    let renewed = address(&member, link.id).0;
    let renewed = db.renew_public_link(&member, page, &renewed).await?;
    assert_eq!(renewed.address, PublicLinkAddress::ShownOnce);

    // A server without a secret key keeps one as it is, in the place of what was sealed and the other way round.
    let secret = PublicLinkSecret::from_bytes(&[9; 32]);
    let (plain, _) = address_with(&member, link.id, KeptAddress::Plain(secret));
    for (another, kept) in [(&second, given(8)), (&plain, given(9))] {
        let renewed = db.renew_public_link(&member, page, another).await?;
        assert_eq!(renewed.address, PublicLinkAddress::Kept);
        let shown = db
            .show_public_link_address(&member, page, link.id, &opened)
            .await?;
        assert_eq!(shown, kept);
    }
    db.renew_public_link(&member, page, &second).await?;
    assert_eq!(lines().await?.len(), 4);

    // One that has ended has no address.
    db.revoke_public_links(&member, page, LinksOfPage::One(link.id))
        .await?;
    let shown = db
        .show_public_link_address(&member, page, link.id, &opened)
        .await;
    assert_eq!(refused_as(shown), Some(ApiErrorCode::NotFound));
    stage.close().await
}

/// What is sealed is sealed for one link of one workspace, and is stored for no other.
#[tokio::test]
async fn an_address_that_was_made_for_another_workspace_is_not_stored() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, owner) = (&stage.db, &stage.pages, &stage.owner);
    let b = &stage.world.b;
    let elsewhere = scope(db, &b.owner, b.id).await?;
    let foreign = new_address(&elsewhere);
    let made = db
        .create_public_link(owner, pages.root, &FOR_EVER, &foreign)
        .await;
    assert!(matches!(made, Err(DbError::Internal(_))), "{made:?}");
    let (link, opens) = publish(db, owner, pages.root).await?;
    let foreign = address(&elsewhere, link.id).0;
    let renewed = db.renew_public_link(owner, pages.root, &foreign).await;
    assert!(matches!(renewed, Err(DbError::Internal(_))), "{renewed:?}");
    assert!(visitor(db, &opens).await?.is_some());
    assert_eq!(links_of(db, owner, pages.root).await?, [link.id]);
    stage.close().await
}

/// A page above is named once to whoever shares a page below it, however many links it has.
#[tokio::test]
async fn a_page_above_with_several_links_is_named_once() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, owner) = (&stage.db, &stage.pages, &stage.owner);
    let above = async || {
        let child = db
            .page_access(owner, pages.child, AccessLevel::Full)
            .await?;
        anyhow::Ok(db.page_public_links(&child).await?.above.len())
    };
    publish_as(db, owner, pages.root, &ALONE).await?;
    publish_as(db, owner, pages.root, &ALONE).await?;
    assert_eq!(above().await?, 0, "neither shows what is below");
    publish(db, owner, pages.root).await?;
    publish(db, owner, pages.root).await?;
    assert_eq!(above().await?, 1);
    let tree = db.tree_page(owner, PartOf::default()).await?.items;
    let marked = tree.iter().filter(|page| page.id == pages.child);
    assert_eq!(marked.filter(|page| page.is_public).count(), 1);
    stage.close().await
}

/// The last two links of a page go at the same moment, one of them by somebody who holds no lock of the workspace,
/// as when an account is locked. Neither of the two sees that the other's link is gone. So whoever ends a link
/// while the last other one is on its way out says that the page is public no more: a word too many is a page
/// read again for nothing, and none at all leaves the mark on a page that no link shows.
#[tokio::test]
async fn the_end_of_a_link_is_told_while_the_last_other_one_is_on_its_way_out() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, owner) = (&stage.db, &stage.pages, &stage.owner);
    let (mine, _) = publish_as(db, owner, pages.root, &ALONE).await?;
    let (theirs, _) = publish_as(db, owner, pages.root, &ALONE).await?;
    let mut signals = db.signals();

    let mut other = stage.test_db.pool().begin().await?;
    let gone = sqlx::query("DELETE FROM public_links WHERE id = $1::uuid")
        .bind(theirs.id.0.to_string())
        .execute(&mut *other)
        .await?;
    assert_eq!(gone.rows_affected(), 1);
    end(db, owner, pages.root, &mine).await?;
    other.commit().await?;

    let only_the_page = lists([(pages.team.list, &[pages.root])]);
    assert_eq!(told(&mut signals), only_the_page);
    assert!(!is_public(db, owner, pages.root).await?);
    stage.close().await
}

/// A link whose day has passed is taken away for good when somebody asks for its address, and not only refused:
/// what a refused transaction did is undone with it, so the link goes in one of its own before.
#[tokio::test]
async fn a_link_that_is_over_goes_when_its_address_is_asked_for() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, owner) = (&stage.db, &stage.pages, &stage.owner);
    let (link, _) = publish_as(db, owner, pages.root, &ALONE).await?;
    let page = pages.root.0.to_string();
    let past =
        "UPDATE public_links SET ends_at = now() - interval '1 second' WHERE page_id = $1::uuid";
    assert_eq!(stage.test_db.run(past, &[&page]).await?, 1);
    let before = log(&stage.test_db).await?.len();

    let shown = db
        .show_public_link_address(owner, pages.root, link.id, &opened)
        .await;
    assert_eq!(refused_as(shown), Some(ApiErrorCode::NotFound));
    assert_eq!(stage.test_db.texts(ROWS, &[&page]).await?.len(), 0);
    let lines = log(&stage.test_db).await?.split_off(before);
    assert_eq!(lines, ["- public_link_ended expired"]);
    stage.close().await
}

/// While the server has public links turned off, no address works, and nobody gets one again either: it would be
/// good for the day on which they are turned on. No line says that somebody got one.
#[tokio::test]
async fn no_address_is_handed_out_while_the_server_has_links_turned_off() -> Result<()> {
    let stage = Stage::new().await?;
    let (pages, a) = (&stage.pages, &stage.world.a);
    let db = &stage.db;
    let owner = &stage.owner;
    let (address, _) = address_with(owner, PublicLinkId::generate(), sealed(7));
    let link = db
        .create_public_link(owner, pages.root, &ALONE, &address)
        .await?;
    let before = log(&stage.test_db).await?;

    let without = db.clone().with_public_links(PublicLinksSwitch::Off);
    let resting = scope(&without, &a.owner, a.id).await?;
    let shown = without
        .show_public_link_address(&resting, pages.root, link.id, &opened)
        .await;
    assert_eq!(refusal(shown)?, Refusal::PUBLIC_LINKS_OFF);
    assert_eq!(log(&stage.test_db).await?, before);
    // The link is there all the time, and its address is handed out when they are on again.
    let shown = db
        .show_public_link_address(owner, pages.root, link.id, &opened)
        .await?;
    assert_eq!(shown, given(7));
    stage.close().await
}
