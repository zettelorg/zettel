//! How much of a list there is at once is for whoever asks to say, within what the list gives.

use anyhow::Result;
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, PageId, SearchResponse, TreePage};

use super::Stage;

/// A part ends where somebody wants it to, and `next` leads to all the rest, whatever size the next part has.
#[tokio::test]
async fn a_list_is_the_same_in_parts_of_any_size() -> Result<()> {
    let stage = Stage::new().await?;
    let owner = &stage.world.a.owner;
    for title in ["Fish", "Soup"] {
        let new = json!({ "parent_page_id": stage.pages.root, "title": title });
        let made = stage.post(owner, "/pages", new).await?;
        assert_eq!(made.status, 201, "{made:?}");
    }
    let whole: TreePage = stage.get(owner, "/tree").await?.json()?;
    let ids = |part: &TreePage| {
        part.items
            .iter()
            .map(|page| page.id)
            .collect::<Vec<PageId>>()
    };
    assert!(whole.items.len() > 3, "too few pages to tell");
    for sizes in [[1, 1], [2, 1], [3, 500]] {
        let (mut found, mut after) = (Vec::new(), String::new());
        for size in sizes.into_iter().cycle() {
            let part = format!("/tree?limit={size}{after}");
            let part: TreePage = stage.get(owner, &part).await?.json()?;
            assert!(part.items.len() <= size, "{size}: {part:?}");
            found.extend(ids(&part));
            let Some(next) = part.next else { break };
            after = format!("&after={}", next.0);
        }
        assert_eq!(found, ids(&whole), "{sizes:?}");
    }
    stage.db.close().await
}

/// Each list has a number of its own, and says it.
#[tokio::test]
async fn whoever_asks_for_too_much_at_once_hears_how_much_there_can_be() -> Result<()> {
    let stage = Stage::new().await?;
    let owner = &stage.world.a.owner;
    let refused = |answer: crate::support::Answer, most: u16| -> Result<()> {
        assert_eq!(answer.refused_as()?, (400, ApiErrorCode::BadRequest));
        let error = answer.error()?;
        assert_eq!(error.field.as_deref(), Some("limit"), "{error:?}");
        let says = error.message.contains(&format!("must be 1 to {most}"));
        assert!(says, "{error:?}");
        Ok(())
    };
    for (list, most) in [
        ("/tree", 5000),
        ("/page-tree", 500),
        ("/trash", 500),
        ("/audit", 100),
        ("/imports", 100),
        ("/recent", 200),
    ] {
        for good in [1, most] {
            let answer = stage.get(owner, &format!("{list}?limit={good}")).await?;
            assert_eq!(answer.status, 200, "{list}: {good}");
        }
        for bad in [0, most + 1] {
            let answer = stage.get(owner, &format!("{list}?limit={bad}")).await?;
            refused(answer, most)?;
        }
    }
    let search = async |limit: Value| {
        let search = json!({ "text": "", "limit": limit });
        stage.send(owner, Method::POST, "/search", search).await
    };
    for bad in [0, 21, 5001] {
        refused(search(json!(bad)).await?, 20)?;
    }
    let one: SearchResponse = search(json!(1)).await?.json()?;
    assert!(one.items.len() <= 1, "{one:?}");
    stage.db.close().await
}
