//! The same for what AI clients are told: by the tools that read, and by the line that a person approves.

use anyhow::{Context as _, Result, ensure};
use serde_json::json;
use uuid::Uuid;

use super::known::{ids_in, marks};
use super::people::{Caller, Stage};
use super::reads::names_only_text;
use super::truth::Truth;
use crate::mcp::{Assistant, Told};
use crate::support::App;

/// Everything about one page that an answer can have words of it in.
const TOOLS: [&str; 5] = [
    "get_page",
    "read_page",
    "get_page_blocks",
    "get_page_recovery",
    "list_page_backlinks",
];

/// Whoever owns the token has agreed that AI clients write with it, so they are asked for the line as well.
async fn trust(stage: &Stage) -> Result<()> {
    let agree = "UPDATE api_tokens SET mcp_writes_everywhere = TRUE WHERE space_id IS NULL AND scope <> 'read'";
    stage.db.run(agree, &[]).await?;
    Ok(())
}

/// What one of them is told about one page, by all tools.
struct Asking<'a> {
    assistant: Assistant,
    truth: &'a Truth,
    caller: &'a Caller,
    workspace: Uuid,
}

impl Asking<'_> {
    async fn about(&self, page: Uuid) -> Result<usize> {
        let hides = self.truth.hides(self.workspace, self.caller, page);
        let mut shown = 0;
        for tool in TOOLS {
            let told = self.assistant.call(tool, json!({ "page_id": page }));
            shown += self.look(tool, &told.await?, hides)?;
        }
        let body = json!({ "mode": "append", "markdown": "x" });
        for arguments in [
            json!({ "page_id": page, "body": body, "destination": "?" }),
            json!({ "page_id": page, "body": body, "destination": "Read by nobody" }),
        ] {
            let told = self.assistant.call("write_page", arguments);
            shown += self.look("write_page", &told.await?, hides)?;
        }
        Ok(shown)
    }

    /// How many marks there are in an answer, all of which the caller may know.
    fn look(&self, tool: &str, told: &Told, hides: bool) -> Result<usize> {
        let (Told::Done(answer) | Told::Refused(answer)) = told;
        let text = answer.to_string();
        if hides {
            let code = told.code();
            // A token that only reads is told so first.
            ensure!(
                ["not_found", "forbidden"].contains(&code),
                "{tool} answers {code}: {text}"
            );
            let is_silent = marks(&text).is_empty() && ids_in(&text).is_empty();
            ensure!(is_silent, "{tool} says {text}");
        }
        let known = self.truth.known(self.caller);
        names_only_text(&known, &text).with_context(|| tool.to_owned())?;
        Ok(marks(&text).len())
    }
}

#[tokio::test]
async fn an_assistant_is_told_nothing_that_its_owner_cannot_open() -> Result<()> {
    let mut stage = Stage::new().await?;
    let pages = super::furnish(&stage.db, &stage.world.a).await?;
    super::furnish(&stage.db, &stage.world.b).await?;
    stage.add_programs(pages.team.id).await?;
    super::mark(&stage).await?;
    trust(&stage).await?;
    let truth = Truth::read(&stage.db).await?;
    let workspace = stage.world.a.id.0;
    let mut shown = 0;
    let programs = || {
        stage
            .callers
            .iter()
            .filter(|caller| caller.token().is_some())
    };
    ensure!(programs().count() > 5, "nobody asks");
    for caller in programs() {
        // An AI client may change 60 things with one token before it has to wait, and each page is tried twice.
        // So the server is another one after every 25 pages: what it counted is in its memory alone.
        for pages in truth.pages.chunks(25) {
            let asking = Asking {
                assistant: Assistant::new(&App::new(&stage.db), caller.secret()?),
                truth: &truth,
                caller,
                workspace,
            };
            for page in pages {
                let told = asking.about(page.id).await;
                shown +=
                    told.with_context(|| format!("{} asks about {}", caller.name, page.title))?;
            }
        }
    }
    // Every program could read the text of something, and more than its title.
    ensure!(shown > 200, "only {shown} marks were shown");
    let after = Truth::read(&stage.db).await?;
    ensure!(
        truth.is_unchanged_in(&after),
        "asking has changed something"
    );
    stage.db.close().await
}
