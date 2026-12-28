use std::net::{IpAddr, Ipv6Addr};

use anyhow::{Context as _, Result};
use zettel_api::{AccessLevel, PublicLinkSecret, UserId};
use zettel_db::{ClientInfo, SecretHash, SessionSecret};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{BodyWorld, PageWorld, PublicWorld, World};

use super::super::{Files, PATIENCE, TOTAL, VISITS};
use super::*;
use crate::http::{Network, Taking};

/// A download by the member that is looked at again before every piece, after its first one.
async fn begun(test_db: &TestDb) -> Result<(Download, World, PageWorld)> {
    let world = World::create(test_db).await?;
    let pages = PageWorld::create(test_db, &world.a).await?;
    let bodies = BodyWorld::create(test_db, &world.a, &pages).await?;
    // The smallest file that has more than one piece.
    let more = "WITH large AS (UPDATE blob_chunks SET data = decode(repeat('ab', 262144), 'hex') RETURNING *)
                INSERT INTO blob_chunks SELECT workspace_id, blob_id, 1, 'the end' FROM large";
    test_db.run(more, &[]).await?;
    test_db
        .run(
            "UPDATE blobs SET size_bytes = 262151, charged_bytes = storage_charge(262151)",
            &[],
        )
        .await?;
    let db = Db::from_pool(test_db.pool().clone());
    let secret = SessionSecret::parse(&world.a.member.session_token).context("no secret")?;
    let secret = SecretHash::of(&secret);
    let caller = db.principal_by_session(&secret, ClientInfo::default());
    let caller = caller.await?.context("not signed in")?;
    let scope = db.enter(&caller.into(), world.a.id).await?;
    let page = db
        .page_access(&scope, pages.extended, AccessLevel::View)
        .await?;
    let file = db.file_on_page(&page, bodies.file).await?;
    let (start, end) = (0, file.size);
    let turn = Files::default().download(scope.user_id()).await;
    let turn = turn.map_err(|error| anyhow::anyhow!(error))?;
    let mut download = Download::new(
        &db,
        Reader::Member(page),
        &file,
        ByteRange { start, end },
        turn,
    );
    download.look_again = Duration::ZERO;
    assert_eq!(download.next().await?.context("no bytes")?.len(), 262_144);
    Ok((download, world, pages))
}

#[tokio::test]
async fn a_download_ends_when_the_file_is_not_theirs_to_read_any_more() -> Result<()> {
    for (change, is_over) in [
        ("SELECT 1", false),
        // Signed out, removed, not allowed on the page any more, and a file that is gone.
        ("DELETE FROM sessions", true),
        ("DELETE FROM memberships WHERE role = 'member'", true),
        ("DELETE FROM access_grants", true),
        ("DELETE FROM files", true),
    ] {
        let test_db = TestDb::new().await?;
        let (mut download, ..) = begun(&test_db).await?;
        test_db.run(change, &[]).await?;
        let next = download.next().await;
        let ended = matches!(next, Err(DbError::Refused(_)));
        assert_eq!(ended, is_over, "{change}: {next:?}");
        drop(download);
        test_db.close().await?;
    }
    Ok(())
}

/// A visitor has a file for as long as the link shows its page and the page shows the file.
#[tokio::test]
async fn a_download_by_a_public_link_ends_with_it() -> Result<()> {
    for (change, is_over) in [
        ("SELECT 1", false),
        // What whoever is signed in rests on is nothing to a visitor.
        ("DELETE FROM sessions", false),
        ("DELETE FROM public_links", true),
        ("UPDATE public_links SET ends_at = now()", true),
        // It has another address now.
        (
            "UPDATE public_links SET secret_sha256 = sha256(secret_sha256)",
            true,
        ),
        ("UPDATE workspaces SET public_links = FALSE", true),
        // The rest of what its keeper needs.
        ("DELETE FROM access_grants", true),
        ("UPDATE access_grants SET level = 30", true),
        ("UPDATE users SET disabled_at = now()", true),
        ("UPDATE page_projection SET blocks = '[]'", true),
    ] {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let public = PublicWorld::create(&test_db, &world.a, &pages).await?;
        let db = Db::from_pool(test_db.pool().clone());
        let secret = SecretHash::of(&PublicLinkSecret::try_from(public.secret)?);
        let visitor = db.visitor(&secret).await?;
        let file = db
            .visited_file(&visitor, public.open, public.picture)
            .await?;
        let taking = Taking::new(Duration::from_secs(60));
        let turn = Files::default()
            .visit(Network::nearest(None), &taking.haste())
            .await;
        let turn = turn.map_err(|error| anyhow::anyhow!(error))?;
        let (start, end) = (0, file.size);
        let reader = Reader::Visitor(visitor, public.open);
        let mut download = Download::new(&db, reader, &file, ByteRange { start, end }, turn);
        download.look_again = Duration::ZERO;
        test_db.run(change, &[]).await?;
        let next = download.next().await;
        let ended = matches!(next, Err(DbError::Refused(_)));
        assert_eq!(ended, is_over, "{change}: {next:?}");
        drop(download);
        // A piece that is not written yet has the place still, and has to be taken.
        assert_eq!(taking.look_in().is_none(), ended, "{change}");
        drop(next);
        assert!(taking.look_in().is_none(), "{change}");
        test_db.close().await?;
    }
    Ok(())
}

/// Somebody asks for files from every network of a /48, and takes none.
#[tokio::test(start_paused = true)]
async fn one_household_leaves_places_for_the_files_of_others() {
    let files = Files::default();
    let taking = Taking::new(Duration::from_secs(60));
    let haste = taking.haste();
    let visit = async |ip: Ipv6Addr| {
        let network = Network::nearest(Some(IpAddr::V6(ip)));
        let turn = tokio::time::timeout(Duration::from_secs(1), files.visit(network, &haste));
        turn.await.ok()?.ok()
    };
    let [_, of_48] = VISITS.around else {
        panic!("{:?}", VISITS.around);
    };
    let mut held = Vec::new();
    for number in 0..40 {
        let ip = Ipv6Addr::new(0x2001, 0xdb8, 1, number << 6, 0, 0, 0, 1);
        held.extend(visit(ip).await);
    }
    assert_eq!(held.len(), *of_48);
    for number in 2..7 {
        let ip = Ipv6Addr::new(0x2001, 0xdb8, number, 0, 0, 0, 0, 1);
        held.extend(visit(ip).await);
    }
    assert_eq!(held.len(), of_48 + 5);
    assert!(taking.look_in().is_some(), "they may take their time");
    held.clear();
    assert!(taking.look_in().is_none());
}

/// A browser takes as many files at once as there are places for it, each on a connection that has a part of the line.
#[tokio::test(start_paused = true)]
async fn the_files_of_one_visitor_have_to_be_fast_enough_together() {
    let files = Files::default();
    let minute = Duration::from_secs(60);
    let at = |last: u8| Network::nearest(Some(IpAddr::from([192, 0, 2, last])));
    let mut takings = [minute; 3].map(Taking::new);
    let mut turns = Vec::new();
    for (taking, last) in takings.iter_mut().zip([1, 1, 2]) {
        let turn = files.visit(at(last), &taking.haste()).await;
        turns.push(turn.unwrap());
        // The head of the answer.
        assert!(taking.is_fast_enough(Duration::ZERO, 100));
    }
    let [fast, slow, stranger] = &mut takings;
    assert!(fast.is_fast_enough(minute, 1 << 20));
    assert!(slow.is_fast_enough(minute, 0), "each for itself");
    assert!(!stranger.is_fast_enough(minute, 0), "all for everybody");
    // When the fast one is done, the other one has the line.
    turns.remove(0);
    assert!(fast.is_fast_enough(minute, 0));
    assert!(!slow.is_fast_enough(minute, 0));
}

/// `docs/limits.md` tells whoever runs a server what visitors get, and how fast they have to take it.
#[test]
fn what_visitors_get_is_as_it_is_written_down() {
    let written = include_str!("../../../../docs/limits.md");
    let written = written.split_whitespace().collect::<Vec<_>>().join(" ");
    let (all, each) = (VISITS.in_all.running, VISITS.for_each.running);
    let [of_56, of_48] = VISITS.around else {
        panic!("{:?}", VISITS.around);
    };
    let (wait, least) = (PATIENCE.as_secs(), zettel_db::files::LEAST_SPEED / 1024);
    assert_eq!(Taking::WINDOW.as_secs(), 60, "it says a minute");
    for sentence in [
        format!(
            "Visitors download {all} files at a time: {each} for one IPv4 address or /64, {of_56} for a /56 and {of_48} for a /48."
        ),
        format!("The next ones wait for up to {wait} seconds."),
        format!(
            "they have to take {least} KiB a second, which a line of {} kbit/s carries.",
            least * 8
        ),
    ] {
        assert!(written.contains(&sentence), "{sentence}");
    }
}

/// The queries are for downloads that go on for a while, not for every piece.
#[tokio::test]
async fn it_is_looked_at_only_now_and_then() -> Result<()> {
    let test_db = TestDb::new().await?;
    let (mut download, ..) = begun(&test_db).await?;
    download.look_again = LOOK_AGAIN;
    test_db.run("DELETE FROM sessions", &[]).await?;
    assert!(download.next().await?.is_some());
    assert!(download.next().await?.is_none());
    drop(download);
    test_db.close().await
}

#[tokio::test(start_paused = true)]
async fn thirty_people_open_a_page_with_sixty_pictures() -> Result<()> {
    let files = Files::default();
    let people: Vec<UserId> = (0..30).map(|_| UserId::generate()).collect();
    // The connections that a server has. Each picture takes the proxy a while.
    let connections = tokio::sync::Semaphore::new(TOTAL);
    let pictures = people.iter().cycle().take(30 * 60).map(async |person| {
        let _connection = connections.acquire().await?;
        let _turn = files
            .download(*person)
            .await
            .map_err(|error| anyhow::anyhow!(error))?;
        tokio::time::sleep(Duration::from_millis(500)).await;
        anyhow::Ok(())
    });
    let began = Instant::now();
    futures_util::future::try_join_all(pictures).await?;
    // Not quite 200 at a time: some places are kept for whoever comes next.
    let took = began.elapsed();
    assert!(took <= Duration::from_secs(6), "{took:?}");
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn one_account_has_a_limit_and_waits_a_while_before_it_is_refused() -> Result<()> {
    let files = Files::default();
    let (ana, ben) = (UserId::generate(), UserId::generate());
    let began = Instant::now();
    // A page with 60 pictures, all at once, and more than that.
    let turns = (0..200).map(|_| async { (files.download(ana).await, began.elapsed().as_secs()) });
    let turns = futures_util::future::join_all(turns).await;
    let count = |is_let_in, seconds| {
        let fates = turns.iter().map(|(turn, at)| (turn.is_ok(), *at));
        fates.filter(|fate| *fate == (is_let_in, seconds)).count()
    };
    assert_eq!(
        (count(true, 0), count(false, 0), count(false, 50)),
        (32, 72, 96)
    );
    files
        .download(ben)
        .await
        .map_err(|error| anyhow::anyhow!(error))?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn few_uploads_of_one_account_wait_and_the_rest_is_refused_at_once() -> Result<()> {
    let files = Files::default();
    let (ana, ben) = (UserId::generate(), UserId::generate());
    let began = Instant::now();
    let turns = (0..23).map(|_| async { (files.upload(ana).await, began.elapsed().as_secs()) });
    let turns = futures_util::future::join_all(turns).await;
    let count = |seconds| {
        let refused = turns.iter().filter(|(turn, _)| turn.is_err());
        refused.filter(|(_, at)| *at == seconds).count()
    };
    assert_eq!((count(0), count(50)), (13, 7));
    files
        .upload(ben)
        .await
        .map_err(|error| anyhow::anyhow!(error))?;
    Ok(())
}
