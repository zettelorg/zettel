//! A browser asks for every answer packed. What a visitor gets has to arrive whole then, and say the same as
//! it does plainly.

use anyhow::Result;
use axum::http::{Method, StatusCode};
use zettel_api::{AccessLevel, Grantee, ParentRef, PublicReach};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Bodies, PublicLinks, Tree, World, paragraph};

use super::page;
use crate::support::{App, Packing};

/// Below this many bytes the server packs nothing (`MIN_BYTES` in its `compression`).
const PACKED_FROM: usize = 1024;

/// Every route that answers a visitor in pieces, asked plainly, with gzip and with brotli: the packed answers
/// were packed, and unpacked they are the plain one, byte for byte.
#[tokio::test]
async fn what_a_visitor_gets_packed_is_what_they_get_plainly() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let tree = Tree::new(&db, &world.a);
    let space = tree.team_space("General").await?;
    let owner = Grantee::User {
        user_id: world.a.owner.id,
    };
    tree.grant(space.list, owner, AccessLevel::Full).await?;
    let shared = tree.page(space.top(), "Shared").await?;
    // Enough pages below, and enough text, for each answer to be worth packing.
    for at in 0..24 {
        let title = format!("The page number {at} below the one that is shared");
        tree.page(ParentRef::Page { page_id: shared }, &title)
            .await?;
    }
    let line = "Whoever has the address reads this line, and the next one says the same. ";
    let bodies = Bodies::new(&db, &world.a).await?;
    bodies.write(shared, &[paragraph(&line.repeat(24))]).await?;
    let links = PublicLinks::new(&db, &world.a);
    let secret = links
        .publish(shared, &world.a.owner, PublicReach::PageAndBelow)
        .await?;

    let app = App::new(&db);
    let below = format!("{}/below", page(shared));
    for rest in ["", page(shared).as_str(), below.as_str()] {
        let uri = format!("/api/shared/{secret}{rest}");
        let ask = |packing| app.call(Method::GET, &uri).packed(packing).send();
        let plain = ask(Packing::Plain).await?;
        assert_eq!((plain.status, &plain.packed), (StatusCode::OK, &None));
        assert!(
            plain.body.len() >= PACKED_FROM,
            "{rest}: {} bytes are too few to be packed",
            plain.body.len()
        );
        for packing in [Packing::Gzip, Packing::Brotli] {
            let packed = ask(packing).await?;
            assert_eq!(packed.status, StatusCode::OK, "{rest} as {packing:?}");
            assert_eq!(packed.packed.as_deref(), packing.name(), "{rest}");
            assert_eq!(packed.body, plain.body, "{rest} as {packing:?}");
        }
    }
    db.close().await
}
