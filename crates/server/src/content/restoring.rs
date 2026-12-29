//! Putting a page back as an older version has it.
//!
//! It is one more edit of the page, made as every other one by a program: see `writing.rs`. So the version of what is
//! there now is stored first, everybody who has the page open gets the change as if somebody had typed it, and if
//! anybody has typed a letter that is not in that version, it is all done again.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use zettel_api::{
    AuditAction, MarkdownLoss, PageId, PageVersion, RestoredVersion, Timestamp, VersionCause,
    VersionId, WorkspaceId,
};
use zettel_db::body::{TextChange, VersionText};
use zettel_doc::blocks::{Extent, KnownThreads, bring_back, held};

use super::memory::Claim;
use super::stored::Content;
use super::versions::{VersionPath, takes};
use super::writing::{Change, Expected, Replaced, Wanted, Writing};
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::PathParams;
use crate::{ApiError, AppState, Lane};

/// Puts the text of a page back as an older version has it.
///
/// What is there now is kept as a version first, which is in `kept`: restore that one to undo this. People who have the
/// page open see it at once, and what they type meanwhile stays. The title does not change. `page_damaged`: the
/// content of the page has to be recovered first. `payload_too_large`: the page would get too large. `page_busy`
/// (429): nothing was changed, and the same can be sent again.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/versions/{version_id}/restore",
    tag = "versions",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("version_id" = VersionId, Path),
    ),
    responses(
        (status = 200, description = "The version of the page that has the text, and what was lost", body = RestoredVersion),
        Refusals,
        (status = 409, response = ApiError),
        (status = 413, response = ApiError),
    )
)]
pub(crate) async fn restore_version(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(VersionPath {
        page_id,
        version_id,
    }): PathParams<VersionPath>,
) -> Result<Json<RestoredVersion>, AppError> {
    let db = state.db();
    // Before anything else, or whoever asks for a page in the trash would learn that it is there.
    let page = db.page_history(&scope, page_id).await?;
    let receipt = scope.logged_receipt(AuditAction::PageVersionRestored);
    let writing = Writing::begin_with(&state, &scope, page_id, receipt).await?;
    let restoring = Restoring {
        state: &state,
        threads: writing.threads().await?,
        from: db.version(&page, version_id).await?.version.at,
        text: db.version_text(&page, version_id).await?,
    };
    let Replaced { at, kept, note } = writing.replace(Expected::Any, &restoring).await?;
    Ok(Json(RestoredVersion {
        version: PageVersion::of(page_id, at),
        kept,
        lost: note.into_iter().collect(),
    }))
}

struct Restoring<'a> {
    state: &'a AppState,
    /// The comment threads that the page has. One that was deleted since the version does not come back with
    /// its words, and one that is still there stands on them again.
    threads: KnownThreads,
    from: Timestamp,
    text: VersionText,
}

impl Change for Restoring<'_> {
    /// What cannot be brought back.
    type Note = BTreeSet<MarkdownLoss>;

    const KEPT: VersionCause = VersionCause::BeforeRestore;

    fn told(&self, extent: Extent) -> TextChange {
        TextChange::Restore(self.from, extent)
    }

    fn takes(&self) -> usize {
        takes(&self.text)
    }

    async fn make(
        &self,
        current: &Arc<Content>,
        claim: &Claim,
    ) -> Result<(Wanted, Self::Note), AppError> {
        let older = self.text.clone().blocks().await?;
        let (current, claim) = (Arc::clone(current), claim.clone());
        let threads = self.threads.clone();
        let made = self.state.cpu().run(Lane::Interactive, move || {
            let _claim = claim;
            let (blocks, lost) = bring_back(&current.blocks, older, &threads);
            let new_bytes = held(&blocks);
            (Wanted { blocks, new_bytes }, lost)
        });
        Ok(made.await?)
    }
}
