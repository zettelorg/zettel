use anyhow::Result;
use zettel_test_support::fixtures::paragraph;

use super::*;
use crate::content::testing::Stage;
use crate::content::writing::Writing;

const MIB: usize = 1 << 20;

/// Or somebody could fill the disk without typing a word.
#[tokio::test]
async fn copies_count_as_what_their_author_types() -> Result<()> {
    let stage = Stage::new().await?;
    let (state, scope, page) = (&stage.state, &stage.scope, stage.pages.root);
    let writing = Writing::begin(state, scope, page).await?;
    let text = vec![paragraph(&"many words ".repeat(MIB / 11 / 8)); 16];
    writing.append(text).await?;
    drop(writing);
    let none = SubpageCopy::None;
    // Two MiB of text are stored three times: as a document, as blocks and for the search.
    let rest = 256 - 2 - 6 - 3;
    state.collab().spend(scope.user_id(), rest * MIB).unwrap();
    duplicate(state, scope, page, none).await?;
    let second = duplicate(state, scope, page, none).await;
    assert!(
        matches!(second, Err(AppError::RateLimited { .. })),
        "{second:?}"
    );
    let copies = "SELECT count(*)::text FROM page_doc
                   WHERE octet_length(snapshot) > 1000000 AND page_id <> $1::uuid";
    let copies = stage.test_db.texts(copies, &[&page.0.to_string()]).await?;
    assert_eq!(copies, [Some("1".to_owned())]);
    stage.close().await
}
