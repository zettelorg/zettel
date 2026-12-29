//! Many at once, and a server that stops.

use super::*;
use zettel_test_support::until;

/// `slow.example.org` takes every connection and never says anything.
async fn with_a_slow_site() -> Result<Stage> {
    let stage = Stage::new(|_| page_with("")).await?;
    let slow = SocketAddr::new(ip("151.101.1.1"), 80);
    stage.internet.name("slow.example.org", &[&[slow.ip()]]);
    stage.internet.site(slow, |_| Reply::Silence);
    Ok(stage)
}

impl Stage {
    fn slow_ones(&self) -> usize {
        let connected = self.internet.connected();
        connected.iter().filter(|to| to.ip() != ip(SITE)).count()
    }
}

#[tokio::test]
async fn whoever_asks_for_many_holds_up_nobody_else() -> Result<()> {
    let stage = with_a_slow_site().await?;
    let page = stage.pages.root;
    let (member, owner) = (&stage.world.a.member, &stage.world.a.owner);
    for number in 0..20 {
        let link = format!("http://slow.example.org/{number}");
        assert_eq!(
            stage.ask(member, page, &link).await?.status,
            StatusCode::ACCEPTED
        );
    }
    let refused = stage.ask(member, page, LINK).await?;
    assert_eq!(refused.refused_as()?, (429, ApiErrorCode::RateLimited));
    assert!(refused.headers.contains_key(header::RETRY_AFTER));
    // Somebody else gets theirs while no more than two of the others are fetched.
    assert_eq!(
        stage.ask(owner, page, LINK).await?.status,
        StatusCode::ACCEPTED
    );
    assert_eq!(stage.done(page, LINK).await?.state, LinkPreviewState::Ready);
    assert_eq!(stage.slow_ones(), 2);
    stage.close().await
}

/// A server that is told to stop does not wait for a slow site, and the next one goes on.
#[tokio::test]
async fn what_a_server_leaves_the_next_one_fetches() -> Result<()> {
    let mut stage = with_a_slow_site().await?;
    let page = stage.pages.root;
    let link = "http://slow.example.org/";
    let asked = stage.ask(&stage.world.a.member, page, link).await?;
    assert_eq!(asked.status, StatusCode::ACCEPTED);
    until("the slow site is asked", async || Ok(stage.slow_ones() > 0)).await?;
    tokio::time::timeout(Duration::from_secs(3), stage.stop()).await?;
    let waiting = stage.seen(&stage.world.a.member, page).await?;
    assert_eq!(waiting[0].state, LinkPreviewState::Waiting);
    stage.internet.name("slow.example.org", &[&[ip(SITE)]]);
    stage.start();
    assert_eq!(stage.done(page, link).await?.state, LinkPreviewState::Ready);
    stage.close().await
}
