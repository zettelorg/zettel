//! A database that is larger than what is read at once, a model that reads little, and the day that it is for whoever asks.

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use zettel_api::{AiTurnState, ApiErrorCode, Day};

use super::databases::{Invoices, titles};
use super::{call, say};

/// So many rows more, each with its number as its amount.
const FILL: &str = "WITH made AS (
       INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title)
       SELECT p.workspace_id, uuidv7(), p.space_id, p.id, 'z' || lpad(i::text, 6, '0') || 'V', p.access_list_id, 'Row ' || i
         FROM pages p, generate_series(1, $2::int) i WHERE p.id = $1::uuid
       RETURNING workspace_id, id, substr(title, 5)::int AS n
     )
     INSERT INTO property_values (workspace_id, page_id, property_id, slot, type, number_value)
     SELECT m.workspace_id, m.id, t.id, '00000000-0000-0000-0000-000000000000'::uuid, 'number', m.n
       FROM made m JOIN properties t ON t.database_id = $1::uuid AND t.name = 'Amount'";

#[tokio::test]
async fn a_large_database_is_added_up_in_parts_and_says_where_that_ends() -> Result<()> {
    let invoices = Invoices::new().await?;
    let database = invoices.database.0.to_string();
    // The number of a book, as it is, in a cell and in a sum.
    let book = "UPDATE property_values v SET number_value = 9783161484112 FROM pages p
                 WHERE p.id = v.page_id AND p.title = 'Insurance' AND v.type = 'number'";
    ensure!(invoices.stage.db.run(book, &[]).await? == 1);
    let one = json!([{ "column": "Title", "is": "is", "values": ["Insurance"] }]);
    let asked = json!({ "database": 1, "filters": one, "sum_of": "Amount" });
    let (told, _) = invoices.told([asked]).await?;
    ensure!(told.matches("Amount: 9783161484112").count() == 2, "{told}");
    invoices.stage.db.run(FILL, &[&database, "5001"]).await?;
    let row = json!({ "column": "Title", "is": "contains", "values": ["Row"] });
    let few = json!({ "column": "Amount", "is": "at_most", "values": ["1500"] });
    let asked = |filters: Value, from: u32| json!({ "database": 1, "filters": filters, "sort_by": "Amount", "sum_of": "Amount", "rows": 1, "from_row": from });
    // More than one part, and all of it. The row is the one that it is called, also behind the first part.
    let (told, now) = invoices.told([asked(json!([row, few]), 1101)]).await?;
    ensure!(
        told.contains("Rows that fit: 1500\n") && !told.contains("alone"),
        "{told}"
    );
    ensure!(
        told.contains("Sum of Amount: 1125750 (of the 1500 rows"),
        "{told}"
    );
    assert_eq!(titles(&told), ["Row 1101"], "{told}");
    ensure!(told.contains("rows 1101 to 1101 of 1500"), "{told}");
    ensure!(now.turn.sources.len() < 10, "1500 rows are no sources");
    // The first five parts alone, and it says so.
    let (told, _) = invoices.told([asked(json!([row]), 5001)]).await?;
    ensure!(told.contains("Sum of Amount: 12502500"), "{told}");
    ensure!(
        told.contains("first 5000 rows alone, and there are 5001"),
        "{told}"
    );
    assert_eq!(titles(&told), ["Row 5001"], "{told}");
    let (told, _) = invoices.told([asked(json!([row]), 9000)]).await?;
    ensure!(
        titles(&told).is_empty() && told.contains("only 5001 rows"),
        "{told}"
    );
    invoices.stage.close().await
}

/// It searches, reads and asks, and an answer that is too long for it says so and has the sum.
#[tokio::test]
async fn a_model_that_reads_little_can_ask_a_database() -> Result<()> {
    let invoices = Invoices::new().await?;
    let stage = &invoices.stage;
    let little = "UPDATE ai_models SET context_tokens = 4000";
    ensure!(stage.db.run(little, &[]).await? > 0, "there is no model");
    let options = "INSERT INTO property_options (workspace_id, property_id, id, name, color, position)
        SELECT t.workspace_id, t.id, uuidv7(), 'A name of a category that goes on until nobody reads it any more, or nearly so ' || i, 'grey', 'z' || lpad(i::text, 4, '0') || 'V'
          FROM properties t, generate_series(1, 90) i WHERE t.database_id = $1::uuid AND t.name = 'Category'";
    stage
        .db
        .run(options, &[&invoices.database.0.to_string()])
        .await?;
    let asked = json!({ "database": 1, "sum_of": "Amount", "count_by": "Category", "rows": 0 });
    let (told, now) = invoices.told([asked]).await?;
    ensure!(told.contains("Sum of Amount: 10480"), "{told}");
    ensure!(told.contains("no room for the counts"), "{told}");
    ensure!(told.len() < 3_000, "{} bytes", told.len());
    assert_eq!(now.turn.state, AiTurnState::Done);
    // Nor has what a wrong call is told more room than there is.
    let (told, _) = invoices
        .told([json!({ "database": 1, "where": "Status = Paid" })])
        .await?;
    ensure!(
        told.contains("no filter") || told.contains("as an object"),
        "{told}"
    );
    ensure!(told.len() < 3_000, "{} bytes", told.len());
    invoices.stage.close().await
}

/// In the evening in one half of the world it is tomorrow in the other.
#[tokio::test]
async fn today_is_the_day_of_whoever_asks() -> Result<()> {
    let invoices = Invoices::new().await?;
    let stage = &invoices.stage;
    let here = OffsetDateTime::now_utc().date();
    let day = |days| Day::from(here + Duration::days(days)).to_string();
    let due = "UPDATE property_values v SET first_day = $1::date, last_day = NULL
                 FROM pages p, properties t
                WHERE p.id = v.page_id AND p.title = 'Hotel' AND t.id = v.property_id AND t.name = 'Due'";
    ensure!(stage.db.run(due, &[&day(1)]).await? == 1);
    for (today, fits) in [(json!(day(1)), 1), (Value::Null, 0), (json!(day(-1)), 0)] {
        let filter = json!([{ "column": "Due", "is": "is", "values": ["today"] }]);
        stage.provider.script([
            call("search_pages", json!({ "words": "Invoices" })),
            call("ask_database", json!({ "database": 1, "filters": filter })),
            say("So."),
        ]);
        let mut question = json!({ "question": "What is due today?" });
        if !today.is_null() {
            question["today"] = today.clone();
        }
        let begun = stage.ask(question).await?;
        ensure!(begun.status == 202, "{begun:?}");
        let begun: zettel_api::AiTurnNow = begun.json()?;
        stage.follow(begun.turn.id).await?;
        let sent = stage.sent().pop().context("nothing was sent")?;
        let (_, last) = sent.rsplit_once("Rows that fit: ").context("no rows")?;
        ensure!(last.starts_with(&fits.to_string()), "{today}: {last}");
        let told = today.as_str().map_or_else(|| day(0), str::to_owned);
        ensure!(
            sent.contains(&format!("Today is {told}")),
            "{today}: {sent}"
        );
    }
    // It is that day nowhere.
    let wrong = stage
        .ask(json!({ "question": "And?", "today": day(3) }))
        .await?;
    assert_eq!(wrong.refused_as()?, (400, ApiErrorCode::BadRequest));
    assert_eq!(wrong.error()?.field.as_deref(), Some("today"));
    invoices.stage.close().await
}
