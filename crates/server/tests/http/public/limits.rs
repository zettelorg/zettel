//! How fast visitors may ask.

use anyhow::{Result, ensure};
use axum::http::{HeaderName, Method, StatusCode, header};

use super::Stage;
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
