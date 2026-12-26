//! Programs that write to a page the way their documentation says: they read again when it has changed, and send
//! the same again when it is busy.

use anyhow::{Context as _, Result, bail, ensure};
use serde_json::{Value, json};
use zettel_api::{MarkdownBody, PageId, TokenScope};
use zettel_e2e::{Assistant, Speaks, Stage, Told, shell};
use zettel_test_support::fixtures::Actor;
use zettel_test_support::shell::{Ran, Shell};

use super::think;
use crate::command_line::json;

/// How often a program tries, with people who type all the time.
const TRIES: usize = 500;

/// What `ztl` ends with when something clashes, and when waiting did not help.
const CLASH: i32 = 6;
const TOO_FAST: i32 = 7;

/// `ztl` with a token of its own.
pub(super) struct AtAShell {
    shell: Shell,
    page: PageId,
}

impl AtAShell {
    pub(super) async fn new(stage: &Stage, of: &Actor, page: PageId) -> Result<Self> {
        let member = stage.member(of)?;
        let token = member.make_token("Script", TokenScope::Write).await?;
        let shell = shell()?;
        let line = format!("login --server {} --token-file -", stage.server.url());
        let ran = shell.run_with(&line, token.secret.expose()).await?;
        ensure!(ran.code == 0, "{ran:?}");
        Ok(Self { shell, page })
    }

    pub(super) async fn read(&self) -> Result<MarkdownBody> {
        json(&self.shell, &format!("pages read {}", self.page.0)).await
    }

    async fn write(&self, how: &[&str]) -> Result<Ran> {
        let page = self.page.0.to_string();
        let words: Vec<&str> = ["pages", "write", &page]
            .into_iter()
            .chain(how.iter().copied())
            .collect();
        self.shell.run_words(&words, "").await
    }

    /// Adds a line at the end. It need not know what is there.
    pub(super) async fn append(&self, line: &str) -> Result<()> {
        for round in 0..TRIES {
            let ran = self
                .write(&["--mode", "append", "--markdown", line])
                .await?;
            match ran.code {
                0 => return Ok(()),
                TOO_FAST => think(round).await?,
                _ => bail!("{ran:?}"),
            }
        }
        bail!("the page was busy all the time")
    }

    /// Replaces the whole page by what it says and one line more, as an editor does that saves a file.
    pub(super) async fn save_with(&self, line: &str) -> Result<()> {
        for round in 0..TRIES {
            let read = self.read().await?;
            let all = format!("{}\n{line}\n", read.markdown);
            let version = String::from(read.version);
            let how = [
                "--mode",
                "replace",
                "--markdown",
                &all,
                "--expected",
                &version,
            ];
            let ran = self.write(&how).await?;
            match ran.code {
                0 => return Ok(()),
                CLASH if ran.err.contains("body_changed") => think(round).await?,
                TOO_FAST => think(round).await?,
                _ => bail!("{ran:?}"),
            }
        }
        bail!("somebody was always faster")
    }
}

/// An assistant whose person says yes to whatever it asks.
pub(super) struct Helper {
    assistant: Assistant,
    page: PageId,
    /// How often the person was asked.
    pub(super) asked: usize,
}

impl Helper {
    pub(super) async fn new(stage: &Stage, of: &Actor, page: PageId) -> Result<Self> {
        let member = stage.member(of)?;
        let token = member.make_token("Claude", TokenScope::Write).await?;
        let secret = token.secret;
        let server = stage.server.url();
        Ok(Self {
            assistant: Assistant::connect(&server, secret.expose(), Speaks::Newest).await?,
            page,
            asked: 0,
        })
    }

    pub(super) async fn read(&self) -> Result<Value> {
        let page = json!({ "page_id": self.page });
        match self.assistant.call("read_page", page).await? {
            Told::Done(read) => Ok(read),
            other @ (Told::Refused(_) | Told::Nothing(_)) => bail!("{other:?}"),
        }
    }

    /// Puts another word in the place of one. The line that the person approves says how little that is.
    pub(super) async fn correct(&mut self, old: &str, new: &str) -> Result<()> {
        for round in 0..TRIES {
            let read = self.read().await?;
            let pieces = [json!({ "old": old, "new": new })];
            let body = json!({ "mode": "exchange", "pieces": pieces, "expected": read["version"] });
            let mut change = json!({ "page_id": self.page, "body": body });
            let mut told = self.assistant.call("write_page", change.clone()).await?;
            if let Some((argument, line)) = told.line() {
                ensure!(line.contains(": 1 changed"), "{line}");
                self.asked += 1;
                change[argument] = line.into();
                told = self.assistant.call("write_page", change).await?;
            }
            match told.code() {
                "done" => return Ok(()),
                "body_changed" | "page_busy" | "destination_changed" => think(round).await?,
                "rate_limited" => wait_for(&told).await?,
                _ => bail!("{told:?}"),
            }
        }
        bail!("somebody was always faster")
    }
}

/// One token may change only so much in a row.
async fn wait_for(told: &Told) -> Result<()> {
    let Told::Refused(why) = told else {
        return Ok(());
    };
    let seconds = why["retry_after"].as_u64().context("no time to wait")?;
    ensure!(seconds < 10, "{why}");
    tokio::time::sleep(std::time::Duration::from_secs(seconds)).await;
    Ok(())
}
