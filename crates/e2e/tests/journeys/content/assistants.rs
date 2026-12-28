//! The AI assistants of several people read a long page at the same moment.

use anyhow::{Context as _, Result, ensure};
use futures_util::future::try_join_all;
use serde_json::json;
use zettel_api::{Block, TokenScope, WorkspaceRole, WriteBody, WrittenBody};
use zettel_e2e::{Stage, until};

use super::{MOST, MOST_MORE, as_in_the_image, peak, settled};
use crate::typing::measure::memory;

/// The server does three things at once for the programs of each of them.
const PEOPLE: usize = 10;
const AT_ONCE: usize = 3;
const TIMES: usize = 4;

/// Many short lines: that is what takes the most as values, for each byte of JSON.
fn lines(count: usize) -> Result<Vec<Block>> {
    let line = r#"{"indent":0,"content":{"type":"paragraph","text":[{"type":"text","text":"some words of a line","marks":[]}]}}"#;
    let lines = vec![line; count].join(",");
    Ok(serde_json::from_str(&format!("[{lines}]"))?)
}

/// Whether an assistant has got the page. Otherwise it was told to come back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Got {
    Page,
    ComeBack,
}

/// Has a program with this token call a tool, and takes the answer as it comes: an assistant would make so much of
/// it that this test would be the one that takes the memory.
async fn call(stage: &Stage, token: &str, call: &serde_json::Value) -> Result<(Got, usize)> {
    let request = reqwest::Client::new()
        .post(format!("{}/api/mcp", stage.server.url()))
        .bearer_auth(token)
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", "2025-11-25")
        .json(call);
    let answer = request.send().await?.error_for_status()?.bytes().await?;
    if answer.ends_with(br#""isError":false}}"#) {
        return Ok((Got::Page, answer.len()));
    }
    let refusal: serde_json::Value = serde_json::from_slice(&answer)?;
    let code = &refusal["result"]["structuredContent"]["code"];
    // The last one is what a slow machine says while all connections to the database are in use.
    let come_back = ["page_busy", "rate_limited", "unavailable"];
    ensure!(come_back.iter().any(|it| *code == *it), "{refusal}");
    Ok((Got::ComeBack, 0))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn many_assistants_that_read_a_long_page_do_not_take_the_memory() -> Result<()> {
    let stage = as_in_the_image().await?;
    let a = &stage.world.a;
    let page = stage.pages.child;
    let writer = stage.member(&a.member)?;
    let write = writer.call("write_page_blocks", &[&page]);
    let blocks = lines(19_000)?;
    write
        .body(&WriteBody::Append { blocks })
        .get::<WrittenBody>()
        .await?;
    settled(&stage, &[page]).await?;

    let mut tokens = Vec::new();
    for number in 0..PEOPLE {
        let name = format!("Reader {number}");
        let person = a.person(&stage.db, &name, WorkspaceRole::Member).await?;
        let reader = stage.member(&person)?;
        let token = reader.make_token("Reads", TokenScope::Read).await?;
        tokens.push(token.secret);
    }
    let before = memory(&stage)?;
    let read = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                       "params": { "name": "get_page_blocks", "arguments": { "page_id": page } } });
    let reads = tokens.iter().flat_map(|token| vec![token; AT_ONCE]);
    let reads = reads.map(async |token| {
        let mut sizes = Vec::new();
        for _ in 0..TIMES {
            until("the assistant has the page", async || {
                let (got, size) = call(&stage, token.expose(), &read).await?;
                sizes.push(size);
                Ok(got == Got::Page)
            })
            .await?;
        }
        anyhow::Ok(sizes)
    });
    let sizes = try_join_all(reads).await?.concat();
    let whole = *sizes.iter().max().context("nobody has read")?;
    ensure!(whole > 4 << 20, "{whole} bytes are no long page");
    ensure!(sizes.iter().all(|size| [0, whole].contains(size)));

    let peak = peak(&stage)?;
    println!(
        "{} answers of {} KiB, {before} MiB became {peak}",
        sizes.len(),
        whole >> 10
    );
    ensure!(
        peak < MOST && peak < before + MOST_MORE,
        "{before} MiB became {peak}"
    );
    stage.end().await
}
