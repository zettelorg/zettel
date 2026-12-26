//! The pages that link to a page, from what is written on them. Who sees which is in `leaks` and in the tests of the
//! database.

use anyhow::Result;
use axum::http::Method;
use serde_json::Value;
use zettel_api::{PageId, PageList};

use super::support::{Stage, append, replace};

async fn linking(stage: &Stage, page: PageId) -> Result<Vec<PageId>> {
    let who = stage.member();
    let list = stage.ask(who, Method::GET, (page, "/backlinks"), Value::Null);
    let list: PageList = list.await?.json()?;
    Ok(list.pages.iter().map(|page| page.id).collect())
}

#[tokio::test]
async fn a_link_is_there_soon_after_it_is_written_and_goes_with_it() -> Result<()> {
    let stage = Stage::new().await?;
    let (from, to) = (stage.pages.root, stage.pages.diary);
    assert_eq!(linking(&stage, to).await?, []);
    let link = format!("See [there](zettel:page/{})", to.0);
    stage.write(from, append(&link)).await?.json::<Value>()?;
    for (markdown, expected) in [(None, vec![from]), (Some("Nothing"), vec![])] {
        if let Some(markdown) = markdown {
            let all = replace(markdown, Value::Null);
            stage.write(from, all).await?.json::<Value>()?;
        }
        let mut found = linking(&stage, to).await?;
        for _ in 0..400 {
            if found == expected {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            found = linking(&stage, to).await?;
        }
        assert_eq!(found, expected);
    }
    stage.close().await
}
