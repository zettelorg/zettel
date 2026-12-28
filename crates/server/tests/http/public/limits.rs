//! How fast visitors may ask.

use std::time::Duration;

use anyhow::{Result, ensure};
use axum::body::{HttpBody as _, to_bytes};
use axum::http::{HeaderName, Method, StatusCode, header};
use zettel_api::ParentRef;
use zettel_server::Taking;
use zettel_test_support::fixtures::{Bodies, Tree, paragraph};

use super::{Stage, page};
use crate::support::App;
use crate::tenancy::uri;

const FORWARDED: HeaderName = HeaderName::from_static("x-forwarded-for");

/// One visitor who asks without a pause is the only one who has to wait: neither another visitor does, nor somebody
/// who is signed in, even at the same address.
#[tokio::test]
async fn whoever_asks_too_fast_holds_up_nobody_else() -> Result<()> {
    let stage = Stage::new().await?;
    let app = App::behind_a_proxy(&stage.db);
    let link = format!("/api/shared/{}", stage.public.secret);
    let visit = async |from: &str, uri: &str| {
        let call = app.call(Method::GET, uri).header(FORWARDED, from);
        call.send().await
    };
    let mut refused = None;
    for _ in 0..3000 {
        // What is wrong counts as well, before anything looks at it.
        let answer = visit("192.0.2.1", "/api/shared/x").await?;
        if answer.status == StatusCode::TOO_MANY_REQUESTS {
            refused = Some(answer);
            break;
        }
    }
    let Some(refused) = refused else {
        anyhow::bail!("nobody counts how often a visitor asks");
    };
    ensure!(refused.headers.contains_key(header::RETRY_AFTER));
    let other = visit("192.0.2.2", &link).await?;
    assert_eq!(other.status, StatusCode::OK);
    let tree = uri(&stage.world.a, "/tree");
    let member = app.call(Method::GET, &tree).cookie(&stage.world.a.member);
    let member = member.header(FORWARDED, "192.0.2.1").send().await?;
    assert_eq!(member.status, StatusCode::OK);
    stage.db.close().await
}

/// Somebody asks for a large page again and again, and reads nothing of the answers. The server keeps only a few of them,
/// whatever it has given back of the work, and has room for others.
#[tokio::test]
async fn answers_that_nobody_reads_do_not_pile_up() -> Result<()> {
    let stage = Stage::new().await?;
    let app = App::behind_a_proxy(&stage.db);
    let page_id = stage.public.open;
    let tree = Tree::new(&stage.db, &stage.world.a);
    let large = tree.page(ParentRef::Page { page_id }, "Large").await?;
    let line = "words ".repeat(300);
    let blocks: Vec<_> = (0..1500).map(|_| paragraph(&line)).collect();
    let bodies = Bodies::new(&stage.db, &stage.world.a).await?;
    bodies.write(large, &blocks).await?;
    let link = format!("/api/shared/{}{}", stage.public.secret, page(large));
    let visit = async |from: &str| {
        let call = app.call(Method::GET, &link).header(FORWARDED, from);
        call.unread().await
    };
    let mut held = Vec::new();
    let mut refused = None;
    for _ in 0..60 {
        let answer = visit("192.0.2.1").await?;
        if answer.status() != StatusCode::OK {
            refused = Some(answer);
            break;
        }
        held.push(answer);
    }
    let Some(refused) = refused else {
        anyhow::bail!("the server keeps {} answers for one address", held.len());
    };
    assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
    ensure!(refused.headers().contains_key(header::RETRY_AFTER));
    let bytes: u64 = held.iter().map(|it| it.body().size_hint().lower()).sum();
    ensure!(bytes <= 4 << 20, "{bytes} bytes for one address");
    let other = visit("192.0.2.2").await?;
    assert_eq!(other.status(), StatusCode::OK);

    // It is read, and there is room again.
    ensure!(!held.is_empty(), "{}", held.len());
    let read = held.pop().map(axum::response::Response::into_body);
    let read = to_bytes(read.unwrap_or_default(), usize::MAX).await?;
    ensure!(read.len() > 2 << 20, "{}", read.len());
    let again = visit("192.0.2.1").await?;
    assert_eq!(again.status(), StatusCode::OK);
    stage.db.close().await
}

/// A household has 65,536 networks. It asks from many of them for all there is, and reads nothing of it.
#[tokio::test]
async fn one_household_does_not_shut_out_other_visitors_or_members() -> Result<()> {
    let stage = Stage::new().await?;
    let app = App::behind_a_proxy(&stage.db);
    let page_id = stage.public.open;
    let tree = Tree::new(&stage.db, &stage.world.a);
    let large = tree.page(ParentRef::Page { page_id }, "Large").await?;
    let line = "words ".repeat(300);
    let blocks: Vec<_> = (0..1500).map(|_| paragraph(&line)).collect();
    let bodies = Bodies::new(&stage.db, &stage.world.a).await?;
    bodies.write(large, &blocks).await?;
    let link = format!("/api/shared/{}", stage.public.secret);
    let (large_page, list) = (
        format!("{link}{}", page(large)),
        format!("{link}{}/below", page(page_id)),
    );
    let mut held = Vec::new();
    // The large ones first, and small ones where those have left something.
    for asked in [&large_page, &list] {
        for network in 0..40 {
            // As many /56 as it takes, each with a few /64.
            let from = format!("2001:db8:0:{:x}::1", ((network / 4) << 8) | (network % 4));
            loop {
                let call = app.call(Method::GET, asked).header(FORWARDED, &from);
                let answer = call.unread().await?;
                if answer.status() != StatusCode::OK {
                    break;
                }
                held.push(answer);
            }
        }
    }
    ensure!(held.len() > 40, "they had nothing: {}", held.len());
    let file = format!("{link}{}/files/{}", page(page_id), stage.public.picture.0);
    for asked in [&link, &large_page, &list, &file] {
        let call = app.call(Method::GET, asked).header(FORWARDED, "192.0.2.9");
        assert_eq!(call.send().await?.status, StatusCode::OK, "{asked}");
    }
    let tree = uri(&stage.world.a, "/tree");
    let member = app.call(Method::GET, &tree).cookie(&stage.world.a.member);
    let member = member.header(FORWARDED, "2001:db8::1").send().await?;
    assert_eq!(member.status, StatusCode::OK);
    drop(held);
    stage.db.close().await
}

/// The connection of a visitor has to move for as long as there is something on it for them, and that of a member may be
/// slow.
#[tokio::test]
async fn whoever_visits_has_to_take_what_they_ask_for() -> Result<()> {
    let stage = Stage::new().await?;
    let link = format!("/api/shared/{}", stage.public.secret);
    let first = format!("{link}{}", page(stage.public.open));
    let file = format!("{first}/files/{}", stage.public.picture.0);
    let below = format!("{first}/below");
    let of_member = uri(&stage.world.a, "/tree");
    for (asked, has_to_hurry) in [
        (&link, true),
        (&first, true),
        (&below, true),
        (&file, true),
        (&of_member, false),
    ] {
        let taking = Taking::new(Duration::from_secs(60));
        let call = stage.app.call(Method::GET, asked);
        let call = if has_to_hurry {
            call
        } else {
            call.cookie(&stage.world.a.member)
        };
        let answer = call.unread_on(taking.haste()).await?;
        assert_eq!(answer.status(), StatusCode::OK, "{asked}");
        assert_eq!(taking.look_in().is_some(), has_to_hurry, "{asked}");
        to_bytes(answer.into_body(), usize::MAX).await?;
        assert!(taking.look_in().is_none(), "{asked}");
    }
    stage.db.close().await
}

/// A crowd at one link, and a member who works meanwhile.
#[tokio::test]
async fn many_visitors_at_once_are_all_served() -> Result<()> {
    let stage = Stage::new().await?;
    let app = App::behind_a_proxy(&stage.db);
    let link = format!("/api/shared/{}", stage.public.secret);
    let visits = (0..100).map(|number| {
        let from = format!("192.0.2.{}", number % 20);
        app.call(Method::GET, &link).header(FORWARDED, from).send()
    });
    let tree = uri(&stage.world.a, "/tree");
    let work = (0..20).map(|_| {
        app.call(Method::GET, &tree)
            .cookie(&stage.world.a.member)
            .send()
    });
    let (visits, work) = tokio::join!(
        futures_util::future::try_join_all(visits),
        futures_util::future::try_join_all(work)
    );
    for answer in visits?.iter().chain(&work?) {
        assert_eq!(answer.status, StatusCode::OK, "{answer:?}");
    }
    stage.db.close().await
}
