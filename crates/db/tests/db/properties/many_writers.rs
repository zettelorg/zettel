//! Several people who change the same cell at once. Everybody waits for the lock of the workspace, so one after the other.

use anyhow::Result;
use serde_json::json;
use tokio::task::JoinSet;
use zettel_api::{ApiErrorCode, BlockColor};
use zettel_test_support::fixtures::Databases;

use super::{Stage, edits};
use crate::support::{handle, refused_as};

/// Each adds something of their own, on servers of their own: nobody's is lost.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn whoever_adds_to_a_cell_loses_nothing_of_the_others() -> Result<()> {
    let stage = Stage::new().await?;
    let make = Databases::new(&stage.test_db, &stage.world.a);
    let mut writers = JoinSet::new();
    for n in 0..8 {
        let name = format!("Writer {n}");
        make.option(stage.made.kind, &name, BlockColor::Blue)
            .await?;
        let (db, member) = (handle(&stage.test_db), stage.member.clone());
        let beds = stage.made.beds;
        let change = edits(json!({ "add": { "Kind": name }, "remove": { "Kind": "Orchard" } }))?;
        writers.spawn(async move { db.change_page_values(&member, beds, &change).await });
    }
    while let Some(done) = writers.join_next().await {
        done??;
    }
    let values = stage.values(&stage.member, stage.made.beds).await?;
    assert_eq!(values["Kind"]["options"].as_array().map(Vec::len), Some(8));
    stage.end().await
}

/// Each says that it replaces what it has read. One of them does, and the others hear that it is another one by now.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_of_several_replaces_what_all_of_them_have_read() -> Result<()> {
    let stage = Stage::new().await?;
    let mut writers = JoinSet::new();
    for n in 0..8 {
        let (db, member) = (handle(&stage.test_db), stage.member.clone());
        let seeds = stage.made.seeds;
        let values = json!({ "Remarks": format!("Writer {n}") });
        let change =
            edits(json!({ "values": values, "expected": { "Remarks": "Ask Ana first" } }))?;
        writers.spawn(async move { db.change_page_values(&member, seeds, &change).await });
    }
    let (mut done, mut refused) = (0, 0);
    while let Some(answer) = writers.join_next().await {
        let answer = answer?;
        done += usize::from(answer.is_ok());
        refused += usize::from(refused_as(answer) == Some(ApiErrorCode::ValueChanged));
    }
    assert_eq!((done, refused), (1, 7));
    let rows = "SELECT count(*)::text FROM property_values v JOIN properties p ON p.id = v.property_id
                 JOIN pages q ON q.id = v.page_id WHERE p.name = 'Remarks' AND q.title = 'Order seeds'";
    assert_eq!(stage.stored(rows).await?, ["1"]);
    stage.end().await
}

/// Two people make a property with one name, and two give an option one name: there is one of each.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_name_is_given_once() -> Result<()> {
    let stage = Stage::new().await?;
    let mut makers = JoinSet::new();
    for name in ["Effort", "EFFORT", "Éffort", "effort"] {
        let (db, member) = (handle(&stage.test_db), stage.member.clone());
        let draft = json!({ "name": name, "kind": "number" });
        let draft: zettel_api::NewProperty = serde_json::from_value(draft)?;
        let draft = draft.try_into()?;
        makers.spawn(async move { db.create_property(&member, &draft).await });
    }
    let (mut made, mut refused) = (0, 0);
    while let Some(answer) = makers.join_next().await {
        let answer = answer?;
        made += usize::from(answer.is_ok());
        refused += usize::from(refused_as(answer) == Some(ApiErrorCode::Conflict));
    }
    assert_eq!((made, refused), (1, 3));
    stage.end().await
}
