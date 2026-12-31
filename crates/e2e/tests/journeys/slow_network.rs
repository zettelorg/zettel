//! A network between people and the server that is slow, or breaks at the worst moment.

use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use zettel_api::{
    ApiErrorBody, ApiErrorCode, MarkdownBody, MarkdownWrite, WorkspaceEvent, WriteMarkdown,
    WrittenMarkdown,
};
use zettel_e2e::{CallError, Fault, Settings, Stage, Wire, until};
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
async fn whoever_is_cut_off_finds_the_server_as_it_was() -> Result<()> {
    let (stage, mut wire) = stage().await?;
    let owner = far_away(&stage, &wire, &stage.world.a.owner)?;
    let top = stage.pages.team.top();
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

/// Somebody sends most of a long text, and then their line is gone without anybody being told. Nobody waits for
/// them for long, and nothing of it is on the page.
#[tokio::test]
async fn whoever_stops_in_the_middle_of_a_long_text_is_told_that_it_changed_nothing() -> Result<()>
{
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let (page, most) = (stage.pages.child, "x".repeat(1_500_000));
    let head = format!(
        "PUT /api/workspaces/{}/pages/{}/markdown HTTP/1.1\r\nhost: x\r\ncookie: {}\r\nconnection: close\r\n\
         sec-fetch-site: same-origin\r\ncontent-type: application/json\r\ncontent-length: 2000000\r\n\r\n",
        a.id.0,
        page.0,
        a.member.cookie(),
    );
    let mut line = TcpStream::connect(stage.server.settings().address()).await?;
    line.write_all(head.as_bytes()).await?;
    line.write_all(most.as_bytes()).await?;
    let mut answer = Vec::new();
    line.read_to_end(&mut answer).await?;
    let answer = String::from_utf8(answer)?;
    let (head, body) = answer.split_once("\r\n\r\n").context("no answer")?;
    assert!(head.starts_with("HTTP/1.1 503 "), "{head}");
    let ApiErrorBody { code, message, .. } = serde_json::from_str(body)?;
    assert_eq!(code, ApiErrorCode::Unavailable);
    assert!(message.contains("changed nothing"), "{message}");

    let member = stage.member(&a.member)?;
    let read = member.call("read_page", &[&page]).get::<MarkdownBody>();
    assert_eq!(read.await?.markdown, "");
    let markdown = "all of it ".repeat(150_000);
    let write = member.call("write_page", &[&page]);
    let write = write.body(&WriteMarkdown::from(MarkdownWrite::append(markdown)));
    write.get::<WrittenMarkdown>().await?;
    stage.end().await
}
