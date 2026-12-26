//! A network between people and the server that is slow, or breaks at the worst moment.

use std::time::{Duration, Instant};

use anyhow::Result;
use tokio::io::AsyncWriteExt as _;
use tokio::net::TcpStream;
use zettel_api::{TokenScope, WorkspaceEvent};
use zettel_e2e::{CallError, Fault, Settings, Stage, Wire, shell, until};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::Actor;
use zettel_test_support::socket::Heard;

/// A server that people reach by way of the wire.
async fn stage() -> Result<(Stage, Wire)> {
    let db = TestDb::new().await?;
    let settings = Settings::new(&db.url())?;
    let address = settings.address();
    let wire = Wire::to((address.ip(), address.port())).await?;
    let settings = settings.set("ZETTEL_PUBLIC_URL", url(&wire));
    Ok((Stage::with(db, &settings).await?, wire))
}

fn url(wire: &Wire) -> String {
    format!("http://{}", wire.address())
}

fn far_away(stage: &Stage, wire: &Wire, actor: &Actor) -> Result<zettel_e2e::Member> {
    stage.member_at(url(wire), actor)
}

/// How many pages have this title.
async fn count(stage: &Stage, title: &str) -> Result<usize> {
    let sql = "SELECT title FROM pages WHERE title = $1";
    Ok(stage.db.texts(sql, &[title]).await?.len())
}

#[tokio::test]
async fn a_slow_network_makes_everything_slow_and_nothing_wrong() -> Result<()> {
    let (stage, wire) = stage().await?;
    let owner = far_away(&stage, &wire, &stage.world.a.owner)?;
    let member = far_away(&stage, &wire, &stage.world.a.member)?;
    let delay = Duration::from_millis(80);
    wire.set(Fault::Slow(delay));
    let mut socket = member.listen().await?;
    let begin = Instant::now();
    let page = owner.write_page(stage.pages.team.top(), "Slow").await?;
    assert!(begin.elapsed() >= 2 * delay, "there and back");
    let page_ids = vec![page];
    socket
        .hears(WorkspaceEvent::PagesChanged { page_ids })
        .await?;
    assert!(member.titles().await?.contains(&"Slow".to_owned()));
    // The server waits for its answers to arrive before it stops.
    stage.end().await
}

#[tokio::test]
async fn after_half_an_answer_ztl_reads_again_but_does_not_write_again() -> Result<()> {
    let (stage, wire) = stage().await?;
    let a = &stage.world.a;
    let secret = a.api_token(&stage.db, &a.member, TokenScope::Write).await?;
    let home = shell()?
        .set("ZTL_SERVER", &url(&wire))
        .set("ZTL_WORKSPACE", &a.id.0.to_string())
        .set("ZTL_TOKEN", &secret);
    let write = format!(
        "pages create --title Once --no-icon --order.to last --parent.in space --parent.space-id {}",
        stage.pages.team.id.0
    );
    // In the head of the answer, and in its body.
    for (times, after) in [(1, 40), (2, 700)] {
        wire.set(Fault::CutAnswer(after));
        let written = home.run(&write).await?;
        let said = written.failed(8);
        assert!(said.contains("may have been done"), "{said}");
        assert!(said.contains("ztl pages list-tree"), "{said}");
        // It was done, and only once.
        assert_eq!(count(&stage, "Once").await?, times);
        wire.set(Fault::CutAnswer(after));
        let read = home.run("pages list-tree").await?;
        assert_eq!(read.code, 0, "{read:?}");
        assert_eq!(read.out.matches("Once").count(), times, "{read:?}");
    }
    stage.end().await
}

#[tokio::test]
async fn whoever_is_cut_off_finds_the_server_as_it_was() -> Result<()> {
    let (stage, mut wire) = stage().await?;
    let owner = far_away(&stage, &wire, &stage.world.a.owner)?;
    let top = stage.pages.team.top();
    wire.set(Fault::CutAnswer(10));
    let written = owner.write_page(top, "Written").await;
    assert!(matches!(written, Err(CallError::Lost(_))), "{written:?}");
    assert_eq!(count(&stage, "Written").await?, 1);

    let mut socket = owner.listen().await?;
    wire.cut().await;
    let written = owner.write_page(top, "Never sent").await;
    assert!(
        matches!(written, Err(CallError::Unreachable(_))),
        "{written:?}"
    );
    assert_eq!(socket.next().await?, Heard::Lost);
    wire.mend().await?;
    assert_eq!(count(&stage, "Never sent").await?, 0);
    owner.write_page(top, "Again").await?;
    owner.listen().await?;
    stage.end().await
}

/// The beginning of a request says how long it is, and the rest never comes.
#[tokio::test]
async fn half_a_request_changes_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let body = r#"{"name":"Half a name"}"#;
    let request = format!(
        "PATCH /api/workspaces/{} HTTP/1.1\r\nhost: x\r\ncookie: {}\r\nsec-fetch-site: same-origin\r\n\
         content-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
        a.id.0,
        a.owner.cookie(),
        body.len()
    );
    let name = "SELECT name FROM workspaces WHERE id = $1::uuid";
    let id = a.id.0.to_string();
    let address = stage.server.settings().address();
    let mut half = TcpStream::connect(address).await?;
    half.write_all(&request.as_bytes()[..request.len() - 1])
        .await?;
    drop(half);
    // The last byte makes the difference. It is sent after the other connection has ended.
    let mut whole = TcpStream::connect(address).await?;
    let whole_request = request.replace("Half a name", "All of it !");
    whole.write_all(whole_request.as_bytes()).await?;
    let names = async || stage.db.texts(name, &[&id]).await;
    let mut seen = Vec::new();
    until("the whole request is done", async || {
        let now = names().await?;
        seen.push(now.clone());
        Ok(now == [Some("All of it !".to_owned())])
    })
    .await?;
    let half = [Some("Half a name".to_owned())];
    assert!(!seen.iter().any(|name| *name == half), "{seen:?}");
    stage.end().await
}
