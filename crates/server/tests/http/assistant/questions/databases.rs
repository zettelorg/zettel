//! What the assistant is told of properties and databases: enough for an answer, and nothing that its person cannot open.

use anyhow::{Context as _, Result, ensure};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{AiPage, AiTurnNow, AiTurnState, PageId};
use zettel_test_support::fixtures::Tree;

use super::{Stage, call, say};

/// Title, status, amount, day, category, who, vendor.
const ROWS: [(&str, &str, u32, &str, &str, &str, &str); 8] = [
    (
        "Power in May",
        "Paid",
        80,
        "2026-05-10",
        "House",
        "me",
        "City Power",
    ),
    (
        "Power in June",
        "Open",
        85,
        "2026-06-10",
        "House",
        "me",
        "City Power",
    ),
    (
        "New roof",
        "Overdue",
        9000,
        "2026-05-31",
        "House",
        "admin",
        "Roof & Sons",
    ),
    (
        "Water",
        "Open",
        45,
        "2026-06-01",
        "House",
        "admin",
        "Waterworks",
    ),
    (
        "Train",
        "Paid",
        120,
        "2026-05-02",
        "Travel",
        "me",
        "Railway",
    ),
    (
        "Hotel",
        "Open",
        340,
        "2026-07-20",
        "Travel",
        "",
        "Grand Hotel",
    ),
    ("Dentist", "", 210, "", "", "admin", "Dr. Molar"),
    (
        "Insurance",
        "Paid",
        600,
        "2026-01-15",
        "House",
        "",
        "Mutual",
    ),
];

/// Invoices, as a member keeps them.
pub(super) struct Invoices {
    pub(super) stage: Stage,
    pub(super) database: PageId,
    rows: Vec<PageId>,
}

impl Invoices {
    pub(super) async fn new() -> Result<Self> {
        let stage = Stage::new().await?;
        let admin = stage.world.a.admin.id.0.to_string();
        let named = "UPDATE users SET display_name = 'PERSON-ADMIN' WHERE id = $1::uuid";
        stage.db.run(named, &[&admin]).await?;
        let new = json!({
            "title": "Invoices", "parent_page_id": stage.pages.child,
            "columns": [
                { "name": "Status", "kind": "select", "options": ["Open", "Overdue", "Paid"] },
                { "name": "Amount", "kind": "number" },
                { "name": "Due", "kind": "date" },
                { "name": "Category", "kind": "select", "options": ["House", "Travel"] },
                { "name": "Who", "kind": "person" },
                { "name": "Vendor", "kind": "text" },
                { "name": "See", "kind": "relation" },
            ],
        });
        let mut made = Self {
            database: made(&stage, "/databases", new).await?,
            stage,
            rows: Vec::new(),
        };
        for (title, status, amount, due, category, who, vendor) in ROWS {
            let who = if who == "admin" { admin.as_str() } else { who };
            let row = json!({ "title": title, "values": {
                "Status": status, "Amount": amount, "Due": due, "Category": category, "Who": who, "Vendor": vendor,
            } });
            let at = format!("/databases/{}/rows", made.database.0);
            made.rows.push(self::made(&made.stage, &at, row).await?);
        }
        made.stage.until_found_by_title("Invoices").await?;
        Ok(made)
    }

    async fn change(&self, page: PageId, values: Value) -> Result<()> {
        let at = format!("/pages/{}/properties", page.0);
        let body = json!({ "values": values });
        let changed = self.stage.as_member(Method::PATCH, &at, body).await?;
        ensure!(changed.status.is_success(), "{changed:?}");
        Ok(())
    }

    /// A model finds the database, calls these, and says something. What came of the last one, and the question.
    pub(super) async fn told(
        &self,
        calls: impl IntoIterator<Item = Value>,
    ) -> Result<(String, AiTurnNow)> {
        let mut steps = vec![call("search_pages", json!({ "words": "Invoices" }))];
        for input in calls {
            let name = if input["page"].is_null() {
                "ask_database"
            } else {
                "read_page"
            };
            steps.push(call(name, input));
        }
        steps.push(say("So it is [[s1]]."));
        self.stage.provider.script(steps);
        let now = self.stage.answered("Which invoices?").await?;
        ensure!(now.turn.state == AiTurnState::Done, "{now:?}");
        let sent = self
            .stage
            .provider
            .got()
            .pop()
            .context("nothing was sent")?;
        let messages = sent.body["messages"].as_array().context("no messages")?;
        let last = messages.last().context("no message")?;
        let content = &last["content"];
        let text = content.as_str().or_else(|| content[0]["content"].as_str());
        let text = text.or_else(|| content[0]["content"][0]["text"].as_str());
        Ok((text.with_context(|| last.to_string())?.to_owned(), now))
    }
}

async fn made(stage: &Stage, at: &str, new: Value) -> Result<PageId> {
    let made = stage.as_member(Method::POST, at, new).await?;
    ensure!(made.status == 201, "{made:?}");
    Ok(serde_json::from_value(made.json::<Value>()?["id"].clone())?)
}

fn sources(now: &AiTurnNow) -> Vec<PageId> {
    let pages = now.turn.sources.iter().map(|source| match &source.page {
        AiPage::Readable { id, .. } => Some(*id),
        _ => None,
    });
    pages.flatten().collect()
}

/// The titles of the rows in an answer, in their order.
pub(super) fn titles(told: &str) -> Vec<&str> {
    let lines: Vec<&str> = told.lines().collect();
    let named = lines
        .iter()
        .skip(1)
        .filter_map(|line| line.split_once("]] "));
    let named = named.filter(|(mark, _)| mark.starts_with("[[s"));
    named.map(|(_, title)| title).collect()
}

/// Ten things that somebody asks about their invoices: for each the one call that a model has to make, and what it has to be
/// told for the right answer.
#[tokio::test]
async fn ten_questions_about_a_database_have_what_their_answer_needs() -> Result<()> {
    let invoices = Invoices::new().await?;
    let filter = |column: &str, is: &str, values: Value| json!({ "column": column, "is": is, "values": values });
    let unpaid = filter("Status", "is_not", json!(["Paid"]));
    for (question, asked, says, rows) in [
        (
            "Which invoices are unpaid?",
            json!({ "filters": [unpaid] }),
            vec!["Rows that fit: 5"],
            vec!["Power in June", "New roof", "Water", "Hotel", "Dentist"],
        ),
        (
            "How many are open, and how many paid?",
            json!({ "count_by": "Status", "rows": 0 }),
            vec![
                "Rows: 8",
                "- Open: 3 rows",
                "- Overdue: 1 rows",
                "- Paid: 3 rows",
                "- without a value: 1 rows",
            ],
            vec![],
        ),
        (
            "How much do I still have to pay in all?",
            json!({ "filters": [unpaid], "sum_of": "Amount", "rows": 0 }),
            vec!["Sum of Amount: 9680 (of the 5 rows"],
            vec![],
        ),
        (
            "Which one is due next?",
            json!({ "filters": [unpaid, filter("Due", "after", json!(["2026-05-31"]))], "sort_by": "Due", "rows": 1 }),
            vec!["Due: 2026-06-01", "rows 1 to 1 of 3"],
            vec!["Water"],
        ),
        (
            "What was due in May?",
            json!({ "filters": [filter("Due", "between", json!(["2026-05-01", "2026-05-31"]))], "sort_by": "Due" }),
            vec!["Rows that fit: 3"],
            vec!["Train", "Power in May", "New roof"],
        ),
        (
            "What was the most expensive one?",
            json!({ "sort_by": "Amount", "descending": true, "rows": 1 }),
            vec!["Amount: 9000"],
            vec!["New roof"],
        ),
        (
            "How much did we spend on what?",
            json!({ "count_by": "Category", "sum_of": "Amount", "rows": 0 }),
            vec![
                "- House: 5 rows, sum 9810",
                "- Travel: 2 rows, sum 460",
                "- without a value: 1 rows, sum 210",
            ],
            vec![],
        ),
        (
            "Which open ones are mine?",
            json!({ "filters": [unpaid, filter("Who", "is", json!(["you"]))] }),
            vec!["Who: you"],
            vec!["Power in June"],
        ),
        (
            "Which have no date yet?",
            json!({ "filters": [filter("Due", "empty", Value::Null)] }),
            vec!["Who: @Someone"],
            vec!["Dentist"],
        ),
        (
            "Is there anything from the power company or over 500?",
            json!({ "match": "any", "sort_by": "Amount",
                    "filters": [filter("Vendor", "contains", json!(["power"])), filter("Amount", "more", json!(["500"]))] }),
            vec!["Vendor: City Power"],
            vec!["Power in May", "Power in June", "Insurance", "New roof"],
        ),
    ] {
        let mut asked = asked;
        asked["database"] = json!(1);
        let (told, now) = invoices.told([asked]).await?;
        for words in says {
            assert!(told.contains(words), "{question} {words}: {told}");
        }
        assert_eq!(titles(&told), rows, "{question}: {told}");
        // Each row that was shown is a source. So is one that a count or a sum is of, and no other one.
        let shows_all = told.contains(&format!("Rows that fit: {}\n", rows.len()));
        let from = sources(&now);
        for (row, id) in ROWS.iter().zip(&invoices.rows) {
            // The conversation goes on, so the earlier ones are here as well, but from earlier.
            let is_here = now.turn.sources.iter().any(|source| {
                !source.from_earlier
                    && matches!(&source.page, AiPage::Readable { id: page, .. } if page == id)
            });
            assert!(
                !rows.contains(&row.0) || from.contains(id),
                "{question}: {}",
                row.0
            );
            assert!(
                !shows_all || !is_here || rows.contains(&row.0),
                "{question}: {}",
                row.0
            );
        }
    }
    let sent = invoices.stage.sent().concat();
    let admin = invoices.stage.world.a.admin.id.0.to_string();
    ensure!(
        !sent.contains("PERSON-ADMIN") && !sent.contains(&admin),
        "somebody is named"
    );
    invoices.stage.close().await
}

/// Without a script the provider does what a model does: it searches, reads, sees that it is a database, and asks it.
#[tokio::test]
async fn a_database_and_a_row_say_what_they_are_when_they_are_read() -> Result<()> {
    let invoices = Invoices::new().await?;
    let stage = &invoices.stage;
    for protocol in ["compatible", "claude"] {
        stage.speaks(protocol).await?;
        let now = stage.answered("Invoices").await?;
        assert_eq!(now.turn.state, AiTurnState::Done);
        let said = super::words(&now)?;
        ensure!(
            said.contains("Power in May") && said.contains("Status: Paid"),
            "{said}"
        );
    }

    let (told, _) = invoices.told([json!({ "page": 1 })]).await?;
    for words in [
        "This page is a database. Rows: 8.",
        "- Status: one of: Open, Overdue, Paid",
        "- Amount: a number",
    ] {
        ensure!(told.contains(words), "{words}: {told}");
    }
    // Its rows are asked for, and are no pages below it to read one by one.
    ensure!(!told.contains("Pages below"), "{told}");

    // A row says its values, whose they are and which database it is in. One names pages of which one is closed.
    let (root, diary) = (stage.pages.root, stage.pages.diary);
    let row = invoices.rows[2];
    invoices
        .change(
            row,
            json!({ "See": [root.0.to_string(), diary.0.to_string()] }),
        )
        .await?;
    let find = json!({ "database": 1, "filters": [{ "column": "Title", "is": "is", "values": ["New roof"] }] });
    let (told, now) = invoices.told([find]).await?;
    ensure!(
        told.contains("See: ") && told.contains("pages that you are not told of"),
        "{told}"
    );
    ensure!(
        sources(&now).contains(&root) && !sources(&now).contains(&diary),
        "{now:?}"
    );
    ensure!(
        !stage.sent().concat().contains(&diary.0.to_string()),
        "it is closed"
    );
    let number = now
        .turn
        .sources
        .iter()
        .find(|source| matches!(&source.page, AiPage::Readable { id, .. } if *id == row));
    let number = number.context("the row is no source")?.number;
    let (told, _) = invoices.told([json!({ "page": number })]).await?;
    for words in [
        "It is a row of the database Invoices [[s1]]",
        "Status: Overdue",
        "Who: @Someone",
    ] {
        ensure!(told.contains(words), "{words}: {told}");
    }
    invoices.stage.close().await
}

#[tokio::test]
async fn a_wrong_question_is_told_what_would_be_right_and_a_long_answer_says_that_it_is_cut()
-> Result<()> {
    let invoices = Invoices::new().await?;
    for (wrong, says) in [
        (
            json!({ "database": 1, "filters": [{ "column": "State", "is": "is", "values": ["Paid"] }] }),
            "- Status: one of: Open, Overdue, Paid",
        ),
        (
            json!({ "database": 1, "count_by": "Who" }),
            "Rows are counted for each option",
        ),
        (json!({ "database": 77 }), "search for it first"),
    ] {
        let (told, _) = invoices.told([wrong]).await?;
        ensure!(told.contains(says), "{told}");
    }
    // The next call is right, and goes on where the first ended.
    let sorted =
        |rows, from| json!({ "database": 1, "sort_by": "Title", "rows": rows, "from_row": from });
    let (told, _) = invoices.told([sorted(3, 1)]).await?;
    assert_eq!(titles(&told), ["Dentist", "Hotel", "Insurance"]);
    ensure!(
        told.contains("rows 1 to 3 of 8") && told.contains("`from_row` 4"),
        "{told}"
    );
    let (told, _) = invoices.told([sorted(25, 7)]).await?;
    assert_eq!(titles(&told), ["Train", "Water"]);
    ensure!(!told.contains("from_row"), "{told}");
    let (told, _) = invoices.told([sorted(3, 9)]).await?;
    ensure!(
        titles(&told).is_empty() && told.contains("only 8 rows"),
        "{told}"
    );
    // Options are in the order of their column, and rows without one come last.
    let by_status = json!({ "database": 1, "sort_by": "Status" });
    let (told, _) = invoices.told([by_status]).await?;
    assert_eq!(titles(&told)[3], "New roof", "it is overdue: {told}");
    assert_eq!(titles(&told)[7], "Dentist", "it has none: {told}");
    ensure!(
        told.contains("Without a value: Status, Due, Category, See"),
        "{told}"
    );
    // A row is a page, and no database.
    let (told, now) = invoices.told([json!({ "database": 1, "rows": 1 })]).await?;
    ensure!(!told.contains("no database"), "{told}");
    let is_row = |of: &AiPage| matches!(of, AiPage::Readable { id, .. } if *id == invoices.rows[0]);
    let row = now.turn.sources.iter().find(|source| is_row(&source.page));
    let row = row.context("the row is no source")?.number;
    let (told, _) = invoices.told([json!({ "database": row })]).await?;
    ensure!(told.starts_with("This page is no database"), "{told}");
    invoices.stage.close().await
}

/// A row that is shared with somebody else alone is in no row, no count and no sum.
#[tokio::test]
async fn a_row_that_its_person_cannot_open_is_in_no_count() -> Result<()> {
    let invoices = Invoices::new().await?;
    let (stage, rows) = (&invoices.stage, &invoices.rows);
    Tree::new(&stage.db, &stage.world.a)
        .restrict(rows[2])
        .await?;
    let all = json!({ "database": 1, "sum_of": "Amount", "count_by": "Status" });
    let (told, _) = invoices.told([all.clone()]).await?;
    for words in ["Rows: 7", "Sum of Amount: 1480", "- Overdue: 0 rows"] {
        ensure!(told.contains(words), "{words}: {told}");
    }
    ensure!(
        !told.contains("New roof") && !told.contains("9000"),
        "{told}"
    );
    invoices.stage.close().await
}

/// The model was shown no row, and what they come to together. That says of each what it says, so it goes with any of them.
#[tokio::test]
async fn a_sum_of_few_rows_is_forgotten_with_one_of_them() -> Result<()> {
    let invoices = Invoices::new().await?;
    let (stage, rows) = (&invoices.stage, &invoices.rows);
    let trash = "UPDATE pages SET trashed_at = now(), trash_root_id = id WHERE id = $1::uuid";
    let all = json!({ "database": 1, "sum_of": "Amount", "count_by": "Status", "rows": 0 });
    let before = stage.sent().len();
    stage.provider.script([
        call("search_pages", json!({ "words": "Invoices" })),
        call("ask_database", all.clone()),
        call("ask_database", all),
        say("Well."),
        say("Well."),
    ]);
    stage.provider.hold();
    let turn = stage.begin("And now?").await?;
    for _ in 0..2 {
        stage.until_held().await?;
        stage.provider.let_go();
    }
    let is_third = async || Ok(stage.sent().len() == before + 3);
    zettel_test_support::until("the rows are sent", is_third).await?;
    stage.until_held().await?;
    ensure!(stage.db.run(trash, &[&rows[5].0.to_string()]).await? == 1);
    stage.provider.let_go_of_all();
    let now = stage.follow(turn).await?;
    assert_eq!(now.turn.state, AiTurnState::Done);
    let sent = stage.sent().split_off(before);
    ensure!(sent.len() > 3, "it was asked no more");
    ensure!(sent[2].contains("Sum of Amount: 10480"), "{}", sent[2]);
    for later in &sent[3..] {
        ensure!(!later.contains("10480"), "{later}");
    }
    invoices.stage.close().await
}

/// An option can be called like what is said of rows that have none. They are two groups, with two sums.
#[tokio::test]
async fn an_option_is_no_other_group_because_of_its_name() -> Result<()> {
    let invoices = Invoices::new().await?;
    let called = "UPDATE property_options SET name = 'without a value' WHERE name = 'Overdue'";
    ensure!(invoices.stage.db.run(called, &[]).await? == 1);
    let asked = json!({ "database": 1, "count_by": "Status", "sum_of": "Amount", "rows": 0 });
    let (told, _) = invoices.told([asked]).await?;
    for line in [
        "- the option \"without a value\": 1 rows, sum 9000\n",
        "- without a value: 1 rows, sum 210\n",
    ] {
        ensure!(told.contains(line), "{line}: {told}");
    }
    invoices.stage.close().await
}
