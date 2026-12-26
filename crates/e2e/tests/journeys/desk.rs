//! An AI assistant at work, however it gets to the server.

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use zettel_e2e::{Assistant, Speaks, Told, shell};
use zettel_test_support::shell::Shell;

/// How an assistant gets to the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    Directly(Speaks),
    ThroughZtl(Speaks),
}

pub(crate) const ALL: [Way; 4] = [
    Way::Directly(Speaks::Newest),
    Way::Directly(Speaks::Older),
    Way::ThroughZtl(Speaks::Newest),
    Way::ThroughZtl(Speaks::Older),
];
/// How it gets there matters, and what it speaks does not.
pub(crate) const BOTH: [Way; 2] = [
    Way::Directly(Speaks::Newest),
    Way::ThroughZtl(Speaks::Older),
];

/// An assistant, and the home folder of its `ztl` if it has one.
pub(crate) struct Desk {
    pub(crate) assistant: Assistant,
    _home: Option<Shell>,
}

impl Desk {
    pub(crate) async fn new(way: Way, server: &str, secret: &str) -> Result<Self> {
        let (assistant, home) = match way {
            Way::Directly(speaks) => (Assistant::connect(server, secret, speaks).await?, None),
            Way::ThroughZtl(speaks) => {
                let home = shell()?;
                let login = format!("login --server {server} --token-file -");
                let login = home.run_with(&login, secret).await?;
                ensure!(login.code == 0, "{login:?}");
                (Assistant::through_ztl(&home, speaks).await?, Some(home))
            }
        };
        Ok(Self {
            assistant,
            _home: home,
        })
    }

    pub(crate) async fn call(&self, tool: &'static str, arguments: Value) -> Result<Told> {
        self.assistant.call(tool, arguments).await
    }

    /// It had something to say about this, and now nobody answers it any more.
    pub(crate) async fn is_out(&self, why: &str) -> Result<()> {
        let told = self.call("list_page_tree", json!({})).await?;
        let Told::Nothing(said) = &told else {
            anyhow::bail!("it still gets {told:?}");
        };
        ensure!(said.contains(why), "not {why:?}: {said}");
        Ok(())
    }
}

/// The same call with the line that it needs.
pub(crate) async fn with_a_yes(desk: &Desk, tool: &'static str, mut order: Value) -> Result<Value> {
    let asked = desk.call(tool, order.clone()).await?;
    let (argument, line) = asked.line().with_context(|| format!("{asked:?}"))?;
    order[argument] = line.into();
    Ok(order)
}
