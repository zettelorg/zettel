//! Blocks as JSON, and other work on a whole page, without keeping others waiting. A page may have megabytes of
//! them.
//!
//! The driver is built without JSON, so it goes as text: write `$1::jsonb` and read `blocks::text`.

use tokio::sync::Semaphore;
use uuid::Uuid;
use zettel_api::Block;
use zettel_doc::blocks::{count_letters, links};

use super::PageContent;
use crate::DbError;
use crate::comments::Standing;
use crate::inbox::Mentions;
use crate::previews::life::link_key;

/// Up to this size it takes less than a millisecond, and is done at once.
const SMALL: usize = 64 << 10;

/// How many threads this may keep busy. Whoever waits here holds no connection.
static THREADS: Semaphore = Semaphore::const_new(4);

/// What is stored of the content of a page.
#[derive(Debug)]
pub(super) struct ContentColumns {
    pub(super) blocks: String,
    /// The pages that it names.
    pub(super) links: Vec<Uuid>,
    /// The links to other sites that it has, each as `link_previews` knows it.
    pub(super) web_links: Vec<Vec<u8>>,
    /// How many letters there are.
    pub(super) letters: usize,
    /// The comment threads whose marks it has.
    pub(super) standing: Standing,
    /// The people whom it mentions, each with the id of the mention.
    pub(super) mentions: Mentions,
}

impl ContentColumns {
    /// Make them before the transaction begins.
    pub(super) async fn of(content: &PageContent) -> Result<Self, DbError> {
        let content = content.clone();
        // The text without its marks says about how much there is.
        let size = content.text().to_stored().len() + content.blocks().len() * 100;
        beside_others(size, move || Self::now(&content)).await
    }

    /// For somebody who has made a transaction already. Such pages are mostly small.
    pub(super) fn now(content: &PageContent) -> Result<Self, DbError> {
        let blocks = serde_json::to_string(content.blocks());
        let links = links(content.blocks());
        Ok(Self {
            blocks: blocks.map_err(|error| DbError::Internal(error.into()))?,
            links: links.pages.iter().map(|page| page.0).collect(),
            web_links: links.web.iter().map(link_key).collect(),
            letters: count_letters(content.blocks()),
            standing: Standing::of(content.blocks()),
            mentions: Mentions::of(content.blocks()),
        })
    }
}

pub(crate) async fn read_blocks(json: String) -> Result<Vec<Block>, DbError> {
    beside_others(json.len(), move || {
        let blocks = serde_json::from_str(&json);
        blocks.map_err(|error| DbError::Internal(error.into()))
    })
    .await
}

pub(crate) async fn beside_others<T: Send + 'static>(
    size: usize,
    work: impl FnOnce() -> Result<T, DbError> + Send + 'static,
) -> Result<T, DbError> {
    if size <= SMALL {
        return work();
    }
    let permit = THREADS.acquire().await;
    let permit = permit.map_err(|closed| DbError::Internal(closed.into()))?;
    let done = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        work()
    });
    done.await
        .map_err(|panic| DbError::Internal(panic.into()))?
}

#[cfg(test)]
mod tests {
    use zettel_test_support::fixtures::paragraph;

    use super::*;

    /// While four large pages are read, a fifth waits, and a small one does not.
    #[tokio::test]
    async fn a_large_page_is_read_on_another_thread() {
        let large: Vec<Block> = (0..2_000).map(|_| paragraph("Some words")).collect();
        let small = PageContent::new(large[..2].to_vec());
        let large = PageContent::new(large);
        let all = THREADS.acquire_many(4).await.unwrap();
        let columns = ContentColumns::of(&small).await.unwrap();
        assert_eq!(read_blocks(columns.blocks).await.unwrap(), small.blocks());
        let waits = ContentColumns::of(&large);
        let early = tokio::time::timeout(std::time::Duration::from_millis(50), waits).await;
        assert!(early.is_err(), "it was done on this thread");
        drop(all);
        let columns = ContentColumns::of(&large).await.unwrap();
        assert!(columns.blocks.len() > SMALL);
        assert_eq!(read_blocks(columns.blocks).await.unwrap(), large.blocks());
    }
}
