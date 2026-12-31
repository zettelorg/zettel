//! A link that comes, shows more or shows less at the moment at which another link of its page ends, and somebody
//! who asks for an address at the moment at which they lose the page.
//!
//! The end of an account ends its links without the lock of the workspace. So whoever makes or changes a link
//! reads the other links of the page while one of them may be going, and the end of that one cannot see a link
//! that is not stored yet. If either decided from such a reading whether there is something to tell, both could be
//! silent, and a page would be public and look private. Each of them tells, always (`marks.rs`). Here one of the
//! two is held in its middle, at a door, until the other is done.

use std::time::Duration;

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{
    AccessChangeConsent, AccessLevel, ApiErrorCode, GrantChange, Grantee, NewPlace, PageMove,
    ParentRef, PasswordSignIn, PublicConsent, PublicLinkId, SetGrant, UserChange, UserId,
};
use zettel_db::public::{KeptAddress, SealedAddress};
use zettel_db::{Db, DbError, InstanceAdmin};
use zettel_test_support::fixtures::Tree;

use super::consent::is_public;
use super::kept::full;
use super::told::{names, told, told_by_each};
use super::{
    ALONE, FOR_EVER, address_with, log, new_address, opened, publish, publish_as, to, visitor,
};
use crate::support::{refused_as, session};
use crate::tree::support::Stage;

const HELD: &str = "CREATE FUNCTION held() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
                      PERFORM wait_at_door();
                      RETURN coalesce(NEW, OLD);
                    END $$";

/// A link that is about to be stored.
const A_NEW_LINK: &str = "CREATE TRIGGER held BEFORE INSERT ON public_links
                            FOR EACH ROW EXECUTE FUNCTION held()";

/// What a link shows, about to be stored.
const WHAT_ONE_SHOWS: &str = "CREATE TRIGGER held BEFORE UPDATE OF shows ON public_links
                                FOR EACH ROW EXECUTE FUNCTION held()";

/// The end of an account, with its links gone and all of it read, about to be committed.
const AN_ACCOUNT_THAT_ENDS: &str = "CREATE TRIGGER held BEFORE INSERT ON instance_audit_log
                                      FOR EACH ROW EXECUTE FUNCTION held()";

/// Access to a page, about to be taken away.
const ACCESS_THAT_GOES: &str = "CREATE TRIGGER held BEFORE DELETE ON access_grants
                                  FOR EACH ROW EXECUTE FUNCTION held()";

/// From now on, whoever comes to `what` waits there until the door is opened.
async fn hold(stage: &Stage, what: &'static str) -> Result<()> {
    stage.test_db.install_door().await?;
    stage.test_db.run(HELD, &[]).await?;
    stage.test_db.run(what, &[]).await?;
    stage.test_db.shut_door().await
}

/// Starts what is to come to the door and wait there. It ends with the test, whatever becomes of it.
fn start<T: Send + 'static>(
    held: impl Future<Output = Result<T, DbError>> + Send + 'static,
) -> JoinSet<Result<T, DbError>> {
    let mut one = JoinSet::new();
    one.spawn(held);
    one
}

/// What came of it, refused or not.
async fn outcome<T: 'static>(mut held: JoinSet<Result<T, DbError>>) -> Result<Result<T, DbError>> {
    let ended = held.join_next().await.context("nothing was started")?;
    Ok(ended?)
}

async fn instance_admin(stage: &Stage) -> Result<InstanceAdmin> {
    let admin = session(&stage.db, &stage.world.instance_admin).await?;
    let admin = admin.context("not signed in")?.instance_admin();
    admin.context("no admin")
}

/// Disables an account. The links that it keeps end with it, without the lock of the workspace.
async fn disable(db: Db, admin: InstanceAdmin, user: UserId) -> Result<(), DbError> {
    let policy = PasswordSignIn::Everyone;
    db.change_user(&admin, user, UserChange::Disable, policy)
        .await?;
    Ok(())
}

/// The member keeps the only link of a page. The owner makes a second one at the moment at which the account of
/// the member is disabled. The page is public afterwards, by the link of the owner, and the last that its readers
/// heard before that was the end of the other.
#[tokio::test]
async fn a_link_made_while_the_only_other_one_ends_with_its_account_is_told() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, owner, member) = (&stage.db, &stage.owner, &stage.member);
    let page = stage.pages.restricted;
    db.set_page_grant(member, page, full(owner)).await?;
    let (_, of_member) = publish_as(db, member, page, &ALONE).await?;
    assert!(is_public(db, owner, page).await?);
    hold(&stage, A_NEW_LINK).await?;
    let mut signals = db.signals();

    // The owner has read what the page shows, which is the link of the member, and is about to store another.
    let address = new_address(owner);
    let making = {
        let (db, owner) = (db.clone(), owner.clone());
        start(async move { db.create_public_link(&owner, page, &ALONE, &address).await })
    };
    stage.test_db.until_at_door(1).await?;
    // The account of the member ends meanwhile, and its link with it. Whoever reads the page again because of
    // that sees that no link shows it.
    disable(db.clone(), instance_admin(&stage).await?, member.user_id()).await?;
    assert!(visitor(db, &of_member).await?.is_none());
    assert!(names(&told(&mut signals), page), "the end");
    assert!(!is_public(db, owner, page).await?);

    stage.test_db.open_door().await?;
    outcome(making).await??;
    assert!(is_public(db, owner, page).await?);
    let then = told(&mut signals);
    assert!(names(&then, page), "public, and it looks private: {then:?}");
    stage.close().await
}

/// The member keeps the link that shows the pages below. The owner widens another from the page alone to the pages
/// below, while the account of the member ends. The pages below are public afterwards.
#[tokio::test]
async fn a_link_that_shows_more_while_the_other_ends_with_its_account_is_told() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    let (owner, member) = (&stage.owner, &stage.member);
    let page = pages.root;
    db.set_page_grant(owner, page, full(member)).await?;
    let (_, of_member) = publish(db, member, page).await?;
    let (narrow, _) = publish_as(db, owner, page, &ALONE).await?;
    assert!(is_public(db, owner, pages.child).await?);
    hold(&stage, WHAT_ONE_SHOWS).await?;
    let mut signals = db.signals();

    let widening = {
        let (db, owner) = (db.clone(), owner.clone());
        let it = (page, narrow.id);
        start(async move { db.change_public_link(&owner, it, &to(&FOR_EVER)).await })
    };
    stage.test_db.until_at_door(1).await?;
    disable(db.clone(), instance_admin(&stage).await?, member.user_id()).await?;
    assert!(visitor(db, &of_member).await?.is_none());
    assert!(names(&told(&mut signals), pages.child), "the end");
    assert!(!is_public(db, owner, pages.child).await?);

    stage.test_db.open_door().await?;
    outcome(widening).await??;
    assert!(is_public(db, owner, pages.child).await?);
    let then = told(&mut signals);
    assert!(
        names(&then, pages.child),
        "public, and it looks private: {then:?}"
    );
    stage.close().await
}

/// The other way round. Both links show the pages below. The account of the member ends, and is held when its
/// link is gone and nothing of that is committed. The owner narrows the other link to the page alone meanwhile,
/// and still reads the link of the member. Afterwards no link shows the pages below, and neither of the two saw
/// that happen.
#[tokio::test]
async fn a_link_that_shows_less_while_the_other_ends_with_its_account_is_told() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    let (owner, member) = (&stage.owner, &stage.member);
    let page = pages.root;
    db.set_page_grant(owner, page, full(member)).await?;
    publish(db, member, page).await?;
    let (wide, _) = publish(db, owner, page).await?;
    hold(&stage, AN_ACCOUNT_THAT_ENDS).await?;
    let mut signals = db.signals();

    let admin = instance_admin(&stage).await?;
    let ending = start(disable(db.clone(), admin, member.user_id()));
    stage.test_db.until_at_door(1).await?;
    db.change_public_link(owner, (page, wide.id), &to(&ALONE))
        .await?;
    // The link of the member is there for everybody else until its end is committed.
    assert!(is_public(db, owner, pages.child).await?);
    let narrowed = told(&mut signals);

    stage.test_db.open_door().await?;
    outcome(ending).await??;
    assert!(is_public(db, owner, page).await?);
    assert!(!is_public(db, owner, pages.child).await?);
    // Whoever reads the pages below again after the last of the two sees that no link shows them.
    let then = told(&mut signals);
    assert!(
        names(&then, pages.child),
        "private, and it looks public: {then:?}"
    );
    assert!(names(&narrowed, pages.child), "{narrowed:?}");
    stage.close().await
}

/// A link whose time is over goes under the lock of the workspace, with whoever comes next, so nobody reads it
/// while it goes. Whoever changes or makes a link beside it tells all the same, in the commit of their own.
#[tokio::test]
async fn a_link_beside_one_whose_time_is_over_is_told_as_well() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    let (owner, member) = (&stage.owner, &stage.member);
    let page = pages.root;
    db.set_page_grant(owner, page, full(member)).await?;
    let (wide, _) = publish(db, member, page).await?;
    let (narrow, _) = publish_as(db, owner, page, &ALONE).await?;
    let over = "UPDATE public_links SET ends_at = now() - interval '1 second' WHERE id = $1::uuid";
    let mut signals = db.signals();

    // Nobody is told at the moment at which the time of a link is over.
    stage.test_db.run(over, &[&wide.id.0.to_string()]).await?;
    assert!(!is_public(db, owner, pages.child).await?);
    db.change_public_link(owner, (page, narrow.id), &to(&FOR_EVER))
        .await?;
    assert!(is_public(db, owner, pages.child).await?);
    let each = told_by_each(&mut signals);
    assert_eq!(
        each.len(),
        2,
        "the end of the one, then the other: {each:?}"
    );
    assert!(each.iter().all(|told| names(told, pages.child)));

    stage.test_db.run(over, &[&narrow.id.0.to_string()]).await?;
    assert!(!is_public(db, owner, page).await?);
    publish_as(db, member, page, &ALONE).await?;
    assert!(is_public(db, owner, page).await?);
    assert!(!is_public(db, owner, pages.child).await?);
    let each = told_by_each(&mut signals);
    assert_eq!(
        each.len(),
        2,
        "the end of the one, then the new one: {each:?}"
    );
    assert!(each.iter().all(|told| names(told, page)));
    stage.close().await
}

/// The member keeps the only link that shows what is below a page, and their account ends. While that is not stored yet,
/// the owner puts a page there, and everybody is told that it is public. The end of the link knows nothing of that page:
/// whoever looks at the workspace once more afterwards does, and tells them.
#[tokio::test]
async fn a_page_moved_below_a_link_that_ends_with_its_account_is_told() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    let (owner, member) = (&stage.owner, &stage.member);
    db.set_page_grant(owner, pages.root, full(member)).await?;
    publish(db, member, pages.root).await?;
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let beds = tree.page(pages.empty.top(), "Beds").await?;
    hold(&stage, AN_ACCOUNT_THAT_ENDS).await?;
    let mut signals = db.signals();

    let ending = start(disable(
        db.clone(),
        instance_admin(&stage).await?,
        member.user_id(),
    ));
    stage.test_db.until_at_door(1).await?;
    let below = PageMove {
        place: NewPlace::last_in(ParentRef::Page {
            page_id: pages.root,
        }),
        access_change: AccessChangeConsent::Accept,
    };
    let agrees = owner.clone().publishing(PublicConsent::Accept);
    let moved = db.move_page(&agrees, beds, &below).await?;
    assert!(moved.is_public);
    told(&mut signals);

    stage.test_db.open_door().await?;
    outcome(ending).await??;
    assert!(!is_public(db, owner, beds).await?);
    let of_the_end = told(&mut signals);
    assert!(!names(&of_the_end, beds), "it knew: {of_the_end:?}");
    db.end_links_that_are_due().await?;
    let then = told(&mut signals);
    assert!(names(&then, beds), "private, and it looks public: {then:?}");
    // Once is enough.
    db.end_links_that_are_due().await?;
    assert!(told(&mut signals).is_empty());
    stage.close().await
}

/// The account of somebody ends who is about to store a link. It waits for that and then ends it, so no page says that it is
/// public by a link that opens nothing.
#[tokio::test]
async fn the_end_of_an_account_waits_for_a_link_that_it_is_storing() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, owner, member) = (&stage.db, &stage.owner, &stage.member);
    let page = stage.pages.restricted;
    db.set_page_grant(member, page, full(owner)).await?;
    hold(&stage, A_NEW_LINK).await?;
    let address = new_address(member);
    let making = {
        let (db, member) = (db.clone(), member.clone());
        start(async move { db.create_public_link(&member, page, &ALONE, &address).await })
    };
    stage.test_db.until_at_door(1).await?;
    let admin = instance_admin(&stage).await?;
    let ending = start(disable(db.clone(), admin, member.user_id()));
    stage.test_db.until_waiting(1).await?;
    stage.test_db.open_door().await?;
    outcome(making).await??;
    outcome(ending).await??;
    assert!(!is_public(db, owner, page).await?);
    stage.close().await
}

/// Nobody does anything when the time of a link comes. Whoever looks then tells the readers of its pages, and says when
/// there is something to do again.
#[tokio::test]
async fn a_link_whose_time_is_over_is_told_without_anybody_asking() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, owner) = (&stage.db, &stage.pages, &stage.owner);
    let hour = Duration::from_secs(60 * 60);
    assert!(db.end_links_that_are_due().await? > hour / 2);
    let (link, _) = publish(db, owner, pages.root).await?;
    let ends = "UPDATE public_links SET ends_at = now() + $2::interval WHERE id = $1::uuid";
    let id = link.id.0.to_string();
    stage.test_db.run(ends, &[&id, "1 minute"]).await?;
    let next = db.end_links_that_are_due().await?;
    assert!(
        next <= Duration::from_secs(61) && next > Duration::from_secs(30),
        "{next:?}"
    );

    stage.test_db.run(ends, &[&id, "-1 second"]).await?;
    let mut signals = db.signals();
    // A list leaves it out, and takes nothing away.
    let root = db.page_access(owner, pages.root, AccessLevel::Full).await?;
    assert_eq!(db.page_public_links(&root).await?.items, []);
    assert!(told(&mut signals).is_empty());
    db.end_links_that_are_due().await?;
    let then = told(&mut signals);
    assert!(
        names(&then, pages.root) && names(&then, pages.child),
        "{then:?}"
    );
    let last = log(&stage.test_db).await?.pop();
    assert_eq!(last.as_deref(), Some("- public_link_ended expired"));
    stage.close().await
}

/// Whoever asks for an address while their full access is being taken away gets none: who may have it is asked
/// under the lock of the workspace, behind whoever takes the access away, and not before it.
#[tokio::test]
async fn who_gets_an_address_is_asked_under_the_lock_of_the_workspace() -> Result<()> {
    let stage = Stage::new().await?;
    let db = &stage.db;
    let (owner, member) = (&stage.owner, &stage.member);
    let page = stage.pages.restricted;
    db.set_page_grant(member, page, full(owner)).await?;
    let sealed = SealedAddress::new(vec![7; SealedAddress::BYTES]).context("a length")?;
    let kept = KeptAddress::Sealed(sealed);
    let (address, _) = address_with(member, PublicLinkId::generate(), kept);
    let link = db
        .create_public_link(member, page, &ALONE, &address)
        .await?;
    let shown = async || {
        let lines = log(&stage.test_db).await?.into_iter();
        anyhow::Ok(lines.filter(|line| line.contains("address_shown")).count())
    };
    db.show_public_link_address(owner, page, link.id, &opened)
        .await?;
    assert_eq!(shown().await?, 1);

    hold(&stage, ACCESS_THAT_GOES).await?;
    // The member takes the access of the owner away, and has the lock of the workspace while that is stored.
    let taking = {
        let (db, member) = (db.clone(), member.clone());
        let user_id = owner.user_id();
        let away = SetGrant {
            grantee: Grantee::User { user_id },
            change: GrantChange::Remove,
        };
        start(async move { db.set_page_grant(&member, page, away).await })
    };
    stage.test_db.until_at_door(1).await?;
    // The owner asks meanwhile, at another server: the writers of one wait for each other before they come to
    // the database, where nobody outside sees them wait.
    let asking = {
        let other = Db::from_pool(stage.test_db.pool().clone());
        let owner = owner.clone();
        start(async move {
            other
                .show_public_link_address(&owner, page, link.id, &opened)
                .await
        })
    };
    stage.test_db.until_waiting(1).await?;
    stage.test_db.open_door().await?;
    outcome(taking).await??;
    let asked = outcome(asking).await?;
    assert_eq!(refused_as(asked), Some(ApiErrorCode::NotFound));
    assert_eq!(shown().await?, 1, "a line for an address that nobody got");
    stage.close().await
}
