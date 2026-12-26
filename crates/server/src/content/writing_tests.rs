use anyhow::{Context as _, Result};
use zettel_db::body::Started;
use zettel_db::{ClientInfo, SecretHash, SessionSecret};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, World, paragraph};

use super::*;
use crate::collab::{Collab, WriterDb};
use crate::{Config, Cpu, Memory};

const MIB: usize = 1 << 20;

/// One line, whatever was there.
struct OneLine;

impl Change for OneLine {
    type Note = ();

    async fn make(&self, _: &Arc<Content>) -> Result<(Wanted, ()), AppError> {
        let blocks = vec![paragraph("short")];
        let new_bytes = held(&blocks);
        Ok((Wanted { blocks, new_bytes }, ()))
    }
}

fn two_mib() -> Vec<Block> {
    vec![paragraph(&"many words ".repeat(MIB / 11 / 8)); 16]
}

/// Somebody could fill the disk with versions of a large page that each get a short line instead.
#[tokio::test]
async fn what_is_added_and_what_is_kept_counts_before_it_is_stored() -> Result<()> {
    let test_db = TestDb::new().await?;
    let world = World::create(&test_db).await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let Started { db, lock, writer } = zettel_db::body::start(&test_db.url()).await?;
    let collab = Collab::new(
        WriterDb::new(db.clone(), writer),
        Cpu::default(),
        Memory::from_mib(1024),
    );
    let state = AppState::new(db, Config::for_tests()).with_collab(collab);
    let secret = SessionSecret::parse(&world.a.member.session_token).context("no secret")?;
    let secret = SecretHash::of(&secret);
    let caller = state
        .db()
        .principal_by_session(&secret, ClientInfo::default());
    let caller = caller.await?.context("not signed in")?;
    let scope = state.db().enter(&caller.into(), world.a.id).await?;

    let page = Writing::begin(&state, &scope, pages.root).await?;
    let at = page.append(two_mib()).await?;
    // One MiB is left, and some KiB more with every second.
    page.room.spend(253 * MIB).unwrap();
    let added = page.append(two_mib()).await;
    assert!(
        matches!(added, Err(AppError::RateLimited { .. })),
        "{added:?}"
    );
    let replaced = page.replace(Expected::Any, &OneLine).await;
    assert!(
        matches!(replaced, Err(AppError::RateLimited { .. })),
        "{replaced:?}"
    );
    let (now, _) = stored::read(&state, &page.page).await?;
    assert_eq!(now.at, at);
    let kept = "SELECT count(*)::text FROM page_revision WHERE page_id = $1::uuid";
    let kept = test_db.texts(kept, &[&pages.root.0.to_string()]).await?;
    assert_eq!(kept, [Some("0".to_owned())]);
    page.append(vec![paragraph("a line")]).await?;

    drop(page);
    state.collab().stop().await;
    state.db().close().await;
    drop(lock);
    test_db.close().await
}
