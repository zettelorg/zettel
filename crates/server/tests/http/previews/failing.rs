//! What does not work, and what whoever asked learns of it.

use tokio::time::Instant;

use super::*;

/// The links go into the private network of the server, to a name that nobody has, and to a machine where nobody
/// answers. Whoever asked for one cannot tell which it was: neither by the answer nor by the time.
#[tokio::test]
async fn nobody_learns_how_the_network_of_the_server_answers() -> Result<()> {
    let stage = Stage::new(|_| Reply::Bytes(Vec::new())).await?;
    let inside: SocketAddr = "10.0.0.1:80".parse()?;
    let reply = |_: &str| page_with("/a.png");
    stage.internet.site(inside, reply);
    stage.internet.name("inside.example.org", &[&[inside.ip()]]);
    let quiet = ip("151.101.1.1");
    stage.internet.name("quiet.example.org", &[&[quiet]]);
    let (member, page) = (&stage.world.a.member, stage.pages.root);
    let began = Instant::now();
    let links = ["inside", "nobody", "quiet"].map(|name| format!("http://{name}.example.org/"));
    // Two for one person run at once.
    for (link, who) in links.iter().zip([member, member, &stage.world.a.owner]) {
        assert_eq!(
            stage.ask(who, page, link).await?.status,
            StatusCode::ACCEPTED
        );
    }
    for link in &links {
        let found = stage.done(page, link).await?;
        assert_eq!(
            (found.state, found.shown),
            (LinkPreviewState::Failed, None),
            "{link}"
        );
        assert!(
            began.elapsed() >= Duration::from_secs(6),
            "{link} was told too soon"
        );
    }
    assert_eq!(stage.internet.connected(), [SocketAddr::new(quiet, 80)]);
    // Whoever runs the server sees that somebody has tried.
    let used = stage.used().await?.lines;
    let not_allowed: u32 = used.iter().map(|line| line.not_allowed).sum();
    let failed: u32 = used.iter().map(|line| line.failed).sum();
    assert_eq!((not_allowed, failed), (1, 3), "{used:?}");
    stage.close().await
}

/// The address of a picture is one more that a stranger has chosen.
#[tokio::test]
async fn a_page_with_a_picture_that_is_none_has_none() -> Result<()> {
    let stage = Stage::new(|path| match path {
        "/svg" => page_with("/a.svg"),
        "/html" => page_with("/a.html"),
        "/inside" => page_with("http://10.0.0.1/a.png"),
        "/large" => page_with("/large.png"),
        "/a.svg" => Reply::ok(
            "image/png",
            "<svg xmlns='http://www.w3.org/2000/svg'><script>1</script></svg>",
        ),
        "/a.html" => Reply::ok("image/png", "<!DOCTYPE html><script>alert(1)</script>"),
        "/large.png" => Reply::ok("image/png", [PNG, &vec![0; 3 << 20]].concat()),
        other => panic!("{other}"),
    })
    .await?;
    let page = stage.pages.root;
    let people = [&stage.world.a.member, &stage.world.a.owner];
    let links = ["svg", "html", "inside", "large"].map(|it| format!("http://example.org/{it}"));
    for (link, who) in links.iter().zip(people.into_iter().cycle()) {
        assert_eq!(
            stage.ask(who, page, link).await?.status,
            StatusCode::ACCEPTED
        );
    }
    for link in &links {
        let found = stage.done(page, link).await?;
        let shown = found.shown.context("nothing to show")?;
        let title = shown.title.as_ref().map(PreviewTitle::as_str);
        assert_eq!(
            (title, shown.picture),
            (Some("A title & more"), None),
            "{link}"
        );
    }
    let pictures = "SELECT id::text FROM blobs WHERE state = 'picture'";
    assert!(stage.db.texts(pictures, &[]).await?.is_empty());
    let site = SocketAddr::new(ip(SITE), 80);
    assert!(stage.internet.connected().iter().all(|to| *to == site));
    stage.close().await
}
