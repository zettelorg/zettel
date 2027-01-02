//! What a server of 0.3.2 left and an older one had no table for, or wrote nothing into.

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use zettel_api::{
    AiConversationList, AiConversationTurns, AiTurnState, MarkdownBody, NotificationAbout,
    NotificationList, OptionId, PageId, PropertyDetails, PropertyId, RowList,
};
use zettel_e2e::{shipped, until};

use super::there::There;

/// A rename of a tag that the older server had begun. Search reads its pages again.
const SEARCHED_AGAIN: &str = "SELECT id::text FROM search_again";

/// Pages that were there, and of which nothing is stored that the model made.
/// Since 0.3.3 that is the model of an admin, which reads no space that is closed to the assistant.
const WITHOUT_MEANING: &str = "SELECT p.title FROM pages p JOIN spaces s ON s.id = p.space_id
       LEFT JOIN page_meaning m ON m.page_id = p.id
      WHERE p.trashed_at IS NULL AND m.page_id IS NULL
        AND (s.assistant = 'open' OR NOT EXISTS (SELECT 1 FROM ai_connections WHERE name = $1))";

const KEYS: &str = "SELECT concat_ws(' ', is_present, nothing_left_at IS NOT NULL) FROM secret_keys ORDER BY is_present";

/// The database as the owner finds it.
struct Garden {
    id: PageId,
    status: PropertyId,
    /// The name of each row, with its status and whether anybody is named.
    rows: Vec<(String, Value, bool)>,
    beds: PageId,
}

impl There<'_> {
    async fn read_garden(&self) -> Result<Garden> {
        let id = self.page(shipped::GARDEN.0)?;
        let read: Value = self.owner.call("get_database", &[&id]).get().await?;
        let views = read["views"].as_array().context("no views")?;
        ensure!(
            views
                .iter()
                .any(|view| view["name"] == shipped::BOARD && view["layout"] == "board"),
            "{read}"
        );
        let rows: Value = self
            .owner
            .call("search_rows", &[&id])
            .body(&json!({}))
            .get()
            .await?;
        let items = rows["items"].as_array().context("no rows")?;
        let mut found = Vec::new();
        for row in items {
            let value = |name: &str| {
                let all = row["values"].as_array();
                let it = all.and_then(|all| all.iter().find(|it| it["name"] == name));
                it.map_or(Value::Null, |it| it["value"].clone())
            };
            let title = row["title"].as_str().context("no title")?.to_owned();
            found.push((title, value(shipped::STATUS.0), !value("Who").is_null()));
        }
        let beds = items
            .iter()
            .find(|row| row["title"] == shipped::GARDEN.1[1]);
        Ok(Garden {
            id,
            status: serde_json::from_value(read["columns"][0]["id"].clone())?,
            rows: found,
            beds: id_of(beds.context("a row is gone")?)?,
        })
    }

    /// Its board, and both rows with what they have now.
    pub(super) async fn garden(&self) -> Result<()> {
        let garden = self.read_garden().await?;
        let [seeds, beds] = &garden.rows[..] else {
            anyhow::bail!("{:?}", garden.rows);
        };
        let (_, [_, _, done]) = shipped::STATUS;
        ensure!(
            [&seeds.0, &beds.0] == shipped::GARDEN.1,
            "{seeds:?} {beds:?}"
        );
        ensure!(seeds.1.to_string().contains(done) && seeds.2, "{seeds:?}");
        ensure!(beds.1.is_null() && !beds.2, "{beds:?}");
        Ok(())
    }

    /// The option that was deleted can be brought back, and the list of what programs did says what the row had before.
    pub(super) async fn taken_out(&self) -> Result<()> {
        let garden = self.read_garden().await?;
        let (_, [to_do, doing, _]) = shipped::STATUS;
        let property: PropertyDetails = self
            .owner
            .call("get_property", &[&garden.status])
            .get()
            .await?;
        let [option] = &property.deleted_options[..] else {
            anyhow::bail!("{property:?}");
        };
        ensure!(option.name.as_str() == to_do, "{option:?}");
        let list: Value = self.owner.call("list_token_activity", &[]).get().await?;
        let lines = list["items"].as_array().context("no list")?;
        // By their ids, which nobody can give another name.
        let options = property.options.as_deref().unwrap_or_default();
        let doing = options.iter().find(|it| it.name.as_str() == doing);
        let doing = doing.context("an option is gone")?.id.0.to_string();
        let had = |line: &Value| {
            let rows = line["values_were"]["rows"].as_array();
            rows.is_some_and(|rows| {
                rows.iter()
                    .any(|row| row["values"].to_string().contains(&doing))
            })
        };
        ensure!(lines.iter().any(had), "{list}");
        Ok(())
    }

    /// The owner brings the option back, and themselves into the row that they took themselves off.
    pub(super) async fn bring_back(&self) -> Result<()> {
        let garden = self.read_garden().await?;
        let property: PropertyDetails = self
            .owner
            .call("get_property", &[&garden.status])
            .get()
            .await?;
        let option: OptionId = property.deleted_options.first().context("no option")?.id;
        let restore = self
            .owner
            .call("restore_option", &[&garden.status, &option]);
        restore.get::<Value>().await?;
        let me = json!({ "values": { "Who": "me" } });
        let change = self.owner.call("change_page_properties", &[&garden.beds]);
        change.body(&me).get::<Value>().await?;
        let now = self.read_garden().await?;
        let beds = now.rows.get(1).context("no second row")?;
        ensure!(
            beds.1.to_string().contains(shipped::STATUS.1[0]) && beds.2,
            "{beds:?}"
        );
        let found: RowList = self
            .owner
            .call("search_rows", &[&now.id])
            .body(&json!({ "group_by": shipped::STATUS.0 }))
            .get()
            .await?;
        ensure!(found.count == 2, "{found:?}");
        Ok(())
    }

    /// The member reads what the assistant said, and is led to the page.
    pub(super) async fn answer(&self) -> Result<()> {
        let list = self.member.call("list_assistant_conversations", &[]);
        let begun = list.get::<AiConversationList>().await?.items;
        let begun = begun.first().context("no conversation")?.id;
        let read = self.member.call("get_assistant_conversation", &[&begun]);
        let turns = read.get::<AiConversationTurns>().await?.items;
        let [turn] = &turns[..] else {
            anyhow::bail!("{turns:?}");
        };
        let said = serde_json::to_string(&turn.answer)?;
        ensure!(
            turn.state == AiTurnState::Done && said.contains(shipped::PLAN),
            "{said}"
        );
        ensure!(turn.question.as_str() == shipped::QUESTION, "{turn:?}");
        let sources = serde_json::to_string(&turn.sources)?;
        let plan = self.page("Plan")?.0.to_string();
        ensure!(sources.contains(&plan), "{sources}");
        ensure!(turn.looked_up.len() == 2, "{turn:?}");
        Ok(())
    }

    /// The guest was told of the mention on their page, by the older server.
    pub(super) async fn mentioned(&self) -> Result<()> {
        let list = self.guest.call("list_notifications", &[]);
        let told = list.get::<NotificationList>().await?.items;
        let [one] = &told[..] else {
            anyhow::bail!("{told:?}");
        };
        ensure!(
            matches!(one.about, NotificationAbout::PageMention { .. }),
            "{one:?}"
        );
        ensure!(one.page.page_id == self.page("Notes for Gus")?, "{one:?}");
        Ok(())
    }

    /// The note, below a table of what stood at its beginning.
    pub(super) async fn note(&self) -> Result<()> {
        let (title, text, (name, value)) = shipped::ANCHOR;
        let page = self.page(title)?;
        let read = self.member.call("read_page", &[&page]);
        let read = read.get::<MarkdownBody>().await?.markdown;
        // Markdown writes the point in the number as `\\.`.
        let row = format!("| {name} | {value} |");
        ensure!(read.replace('\\', "").starts_with(&row), "{read}");
        ensure!(read.trim_end().ends_with(text), "{read}");
        Ok(())
    }

    /// What the model made of each page is there, can be read, and is not made again only because search reads a page anew.
    pub(super) async fn meanings(&self) -> Result<()> {
        until("the pages of the tag are read again", async || {
            Ok(self.db.texts(SEARCHED_AGAIN, &[]).await?.is_empty())
        })
        .await?;
        let without = self.db.texts(WITHOUT_MEANING, &[shipped::AT_HOME]).await?;
        ensure!(without.is_empty(), "nothing is left of {without:?}");
        let verified = self.server.settings().run(&["verify"]).await?;
        let said = "stored for search by meaning: ";
        let line = verified.out.lines().find_map(|it| it.split_once(said));
        let (_, line) = line.context("nothing was said of it")?;
        ensure!(line.ends_with("All of it can be read."), "{line}");
        Ok(())
    }

    /// The key of today, and the one before it, of which nothing is left.
    pub(super) async fn secret_keys(&self) -> Result<()> {
        let keys = self.db.texts(KEYS, &[]).await?;
        let expected = ["f t", "t f"].map(|it| Some(it.to_owned()));
        ensure!(keys == expected, "{keys:?}");
        Ok(())
    }
}

fn id_of(page: &Value) -> Result<PageId> {
    Ok(serde_json::from_value(page["id"].clone())?)
}
