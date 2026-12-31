//! Rows as a file, which no other test reads as a whole.

use anyhow::Result;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use zettel_test_support::fixtures::{DatabaseWorld, PageWorld};

use crate::tenancy::{send, uri, world};

#[tokio::test]
async fn a_view_is_a_file_for_a_spreadsheet() -> Result<()> {
    let (db, people, app) = world().await?;
    let a = &people.a;
    let pages = PageWorld::create(&db, a).await?;
    let made = DatabaseWorld::create(&db, a, &pages).await?;
    let formula = json!({ "values": { "Remarks": "=1+1", "Kind": ["Orchard", "House"] } });
    let at = uri(a, &format!("/pages/{}/properties", made.beds.0));
    send(&app, &a.member, Method::PATCH, &at, formula).await?;
    let file = async |query: String| {
        let at = uri(a, &format!("/databases/{}/csv{query}", made.tasks.0));
        send(&app, &a.owner, Method::GET, &at, Value::Null).await
    };
    let answer = file(format!("?view_id={}", made.table.0)).await?;
    assert_eq!(answer.status, StatusCode::OK);
    let name = answer.headers.get(header::CONTENT_DISPOSITION);
    let name = name.and_then(|name| name.to_str().ok()).unwrap_or_default();
    assert!(name.contains("Tasks.csv"), "{name}");
    let text = std::str::from_utf8(&answer.body)?;
    let lines: Vec<&str> = text.split("\r\n").collect();
    assert_eq!(
        lines,
        [
            "\u{feff}Title,Status,Kind,Estimate,Paid,Due,Remarks,Shop,Who,Goes with,Priority",
            // The owner cannot open one of the pages that it goes with, and is not told of it here either.
            &format!(
                "Order seeds,Doing,\"Orchard, House\",2.5,true,2026-05-01/2026-05-03,Ask Ana first,https://example.org/seeds,{},\"{}\",High",
                a.member.email.trim_end_matches("@example.org"),
                "Dig the beds, Notes for Gus"
            ),
            "Dig the beds,Waiting,\"Orchard, House\",,,2026-05-02,'=1+1,,,,",
            "",
        ]
    );
    let all = file(String::new()).await?;
    assert_eq!(all.status, StatusCode::OK);
    // What the filter of a view means by today, whoever asks says.
    let view = json!({ "name": "Now", "filters": [{ "property": "Due", "is": "exactly", "value": "today" }] });
    let at = uri(a, &format!("/databases/{}/views", made.tasks.0));
    let view = send(&app, &a.member, Method::POST, &at, view).await?;
    let view = view.json::<Value>()?["id"].clone();
    let view = view.as_str().unwrap_or_default();
    for (today, rows) in [("2026-05-02", 2), ("2026-05-03", 1), ("2026-05-04", 0)] {
        let found = file(format!("?view_id={view}&today={today}")).await?;
        let lines = std::str::from_utf8(&found.body)?.lines().count();
        assert_eq!(lines, 1 + rows, "{today}");
    }
    db.close().await
}
