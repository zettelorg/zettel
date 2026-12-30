use std::time::Duration;

use anyhow::Result;
use zettel_api::{NewPlace, PageDraft, PageId, ParentRef};

use super::*;
use crate::content::testing::Stage;
use crate::http::TIME_LIMIT;

const MIB: usize = 1 << 20;

/// The text is counted before the page is made, and the place can be one that is not there. If that counted, whoever a
/// program writes for could not write themselves after a while.
#[tokio::test]
async fn a_page_that_is_not_made_costs_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    let (state, scope) = (&stage.state, &stage.scope);
    let title = PageTitle::try_from("Soup".to_owned())?;
    let new = |place| AndFiles {
        change: PageAndText {
            page: PageDraft {
                place,
                title: title.clone(),
                icon: None,
                tags: Vec::new(),
            },
            markdown: Some("many words ".repeat(MIB / 11 - 1)),
        },
        files: Vec::new(),
    };
    // One MiB of text is stored three times: as a document, as blocks and for the search. This leaves room for one.
    state.collab().spend(scope.user_id(), 252 * MIB).unwrap();
    let by = || AnswerBy::from_now(TIME_LIMIT);
    for _ in 0..3 {
        let nowhere = NewPlace::before(PageId::generate());
        let refused = create(state, scope, new(nowhere), by()).await;
        let is_refused = matches!(refused, Err(AppError::Database(DbError::Refused(_))));
        assert!(is_refused, "{refused:?}");
    }
    let below = NewPlace::last_in(ParentRef::Page {
        page_id: stage.pages.root,
    });
    // However many things it waits for, there is one end to that, before anything is stored.
    let late = create(state, scope, new(below), AnswerBy::from_now(Duration::ZERO)).await;
    assert!(matches!(late, Err(AppError::PageBusy)), "{late:?}");
    create(state, scope, new(below), by()).await?;
    let second = create(state, scope, new(below), by()).await;
    let is_too_much = matches!(second, Err(AppError::RateLimited { .. }));
    assert!(is_too_much, "one that is made does count: {second:?}");
    stage.close().await
}
