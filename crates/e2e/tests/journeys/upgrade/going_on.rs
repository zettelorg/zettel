//! What a server does since 0.3.1 with what an older one left: it tells people of mentions, and knows properties of what is
//! imported.

use anyhow::{Context as _, Result, ensure};
use serde_json::json;
use zettel_api::{
    Import, ImportList, ImportStatus, NotificationAbout, NotificationList, StartImport,
    UnlinkedChoice, WrittenMarkdown,
};
use zettel_e2e::{Settings, shipped, until};
use zettel_test_support::{TestDb, until_some};

use super::Shipped;
use super::there::There;

/// The mention of the guest in the plan, which every server since 0.1 has left there. Up to 0.3.1 nobody was told of any, and
/// that stays so. That of 0.3.2 still waits for the guest to be let in, which nobody does here.
const fn of_the_guest(small: Shipped) -> &'static str {
    match small {
        Shipped::Tree | Shipped::V0_1 | Shipped::V0_3 | Shipped::V0_3_1 => "quiet t",
        Shipped::V0_3_2 | Shipped::V0_3_3 => "waiting t",
    }
}

/// How it is stored: [`of_the_guest`].
const OLD_MENTION: &str = "SELECT concat_ws(' ', m.state, m.stands) FROM page_mentions m
       JOIN users u ON u.id = m.user_id AND u.email = 'guest-a@example.org'
      WHERE m.page_id = $1::uuid";

const MEMBER: &str = "SELECT id::text FROM users WHERE email = 'member-a@example.org'";

/// Whoever is to be told of anything, now or later.
const NOT_QUIET: &str = "SELECT mention_id FROM page_mentions WHERE state <> 'quiet'";

const TIME_GOES_BY: &str = "UPDATE page_mentions SET due_at = now() WHERE due_at > now()";

impl There<'_> {
    /// **Nobody is told of what a page had before the upgrade.** The mention is known, and as the older server left it.
    pub(super) async fn old_mentions(&self, small: Shipped) -> Result<()> {
        let plan = self.page("Plan")?.0.to_string();
        until("the mention in the plan is known", async || {
            Ok(!self.db.texts(OLD_MENTION, &[&plan]).await?.is_empty())
        })
        .await?;
        let known = self.db.texts(OLD_MENTION, &[&plan]).await?;
        ensure!(known == [Some(of_the_guest(small).to_owned())], "{known:?}");
        // A server of 0.3.2 has told the guest of the one on their own page.
        let expected = if small < Shipped::V0_3_2 { 0 } else { 2 };
        let told = self.db.texts(NOT_QUIET, &[]).await?;
        ensure!(told.len() == expected, "somebody is told of {told:?}");
        Ok(())
    }

    /// The owner writes the plan anew with the old mention in another place, and mentions the member in it. The member is
    /// told, and the guest is not.
    async fn new_mention(&self, small: Shipped) -> Result<()> {
        let loud = self.db.texts(NOT_QUIET, &[]).await?.len();
        let plan = self.page("Plan")?;
        let read = self.owner.call("read_page", &[&plan]);
        let read: serde_json::Value = read.get().await?;
        let before = read["markdown"].as_str().context("no text")?;
        let him = self.db.texts(MEMBER, &[]).await?.into_iter();
        let him = him.flatten().next().context("no member")?;
        let ask = format!("Ask [@him](zettel:user/{him}) too");
        // Turned around, so that the old mention stands elsewhere.
        let mut lines: Vec<&str> = before.split("\n\n").collect();
        lines.reverse();
        lines.push(&ask);
        let all = json!({ "mode": "replace", "markdown": lines.join("\n\n") });
        let write = self.owner.call("write_page", &[&plan]).body(&all);
        write.get::<WrittenMarkdown>().await?;
        let told = until_some("the member is told", async || {
            self.db.run(TIME_GOES_BY, &[]).await?;
            let list = self.member.call("list_notifications", &[]);
            let list = list.get::<NotificationList>().await?.items.into_iter();
            let mut mentions =
                list.filter(|it| matches!(it.about, NotificationAbout::PageMention { .. }));
            Ok(mentions.next())
        })
        .await?;
        ensure!(told.page.page_id == plan, "{told:?}");
        let now = self.db.texts(NOT_QUIET, &[]).await?;
        ensure!(now.len() == loud + 1, "{now:?}");
        let old = self.db.texts(OLD_MENTION, &[&plan.0.to_string()]).await?;
        ensure!(old == [Some(of_the_guest(small).to_owned())], "{old:?}");
        Ok(())
    }

    /// The export that the member brought to the older server, which had read it: it goes on from there. Its notes are
    /// pages already, by the owner's import, and are left as they are.
    async fn waiting_import(&self) -> Result<()> {
        let list = self.member.call("list_imports", &[]);
        let list = list.get::<ImportList>().await?.items.into_iter();
        let mut ready = list.filter(|it| matches!(it.status, ImportStatus::Ready { .. }));
        let import = ready.next().context("nothing waits")?;
        let plan = self.page("Plan")?;
        let tree = self.member.tree().await?;
        let plan = tree.iter().find(|it| it.id == plan).context("no plan")?;
        // At the top of its space: whatever is below the plan can be read by a public link.
        let parent = zettel_api::ParentRef::Space {
            space_id: plan.in_space_id.context("in no space")?,
        };
        let start = StartImport {
            parent,
            tags: Vec::new(),
            unlinked_attachments: UnlinkedChoice::Leave,
            earlier_folder: None,
        };
        let start = self.member.call("start_import", &[&import.id]).body(&start);
        start.get::<Import>().await?;
        let outcome = until_some("it is over", async || {
            let now = self.member.call("get_import", &[&import.id]);
            Ok(match now.get::<Import>().await?.status {
                ImportStatus::Done { outcome, .. } => Some(outcome),
                ImportStatus::Running { .. } => None,
                other @ (ImportStatus::Uploading
                | ImportStatus::Analysing
                | ImportStatus::Ready { .. }
                | ImportStatus::Failed { .. }
                | ImportStatus::Cancelled { .. }) => anyhow::bail!("{other:?}"),
            })
        })
        .await?;
        ensure!(outcome.failed == 0, "{outcome:?}");
        Ok(())
    }
}

/// People go on where they were: whoever is mentioned from now on is told, an import that waited is made, and nothing old
/// is told on the way.
#[tokio::test]
async fn people_go_on_after_an_upgrade_and_hear_of_nothing_old() -> Result<()> {
    for small in [
        Shipped::V0_1,
        Shipped::V0_3,
        Shipped::V0_3_1,
        Shipped::V0_3_2,
        Shipped::V0_3_3,
    ] {
        let db = TestDb::left_at(Some(small.last())).await?;
        db.load(small.data()).await?;
        let settings = Settings::new(&db.url())?.set("ZETTEL_SECRET_KEY", shipped::SECRET_KEY);
        let server = settings.start().await?;
        let there = There::new(&server, &db).await?;
        let gone_on: Result<()> = async {
            there.old_mentions(small).await?;
            there.waiting_import().await?;
            there.new_mention(small).await?;
            if small >= Shipped::V0_3_2 {
                there.bring_back().await?;
            }
            Ok(())
        }
        .await;
        gone_on.with_context(|| format!("from {small:?}"))?;
        server.stop().await?;
        db.close().await?;
    }
    Ok(())
}
