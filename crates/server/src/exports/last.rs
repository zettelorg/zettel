//! What became of the export that somebody began last.
//!
//! An answer that breaks off has no room left to say why, and a browser says only that the download failed. So the
//! server keeps it for whoever began it, and they ask. It is in memory: a server that starts anew has forgotten it,
//! and no export outlives its server.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::Json;
use axum::extract::State;
use time::OffsetDateTime;
use zettel_api::{ApiTokenId, ExportEnd, LastExport, Timestamp, UserId, WorkspaceId};
use zettel_db::Scope;

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;

/// Whose it is: that of an account at a browser, or that of one token of theirs, which learns of nothing that others
/// do.
type Whose = (UserId, Option<ApiTokenId>);

fn whose(scope: &Scope) -> Whose {
    (scope.user_id(), scope.token())
}

/// One for each that has begun an export. Clones share them.
#[derive(Debug, Clone, Default)]
pub(super) struct LastExports(Arc<Mutex<HashMap<Whose, (WorkspaceId, LastExport)>>>);

impl LastExports {
    fn all(&self) -> MutexGuard<'_, HashMap<Whose, (WorkspaceId, LastExport)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whoever began an export in another workspace is not told of it here.
    pub(super) fn of(&self, scope: &Scope) -> LastExport {
        match self.all().get(&whose(scope)) {
            Some((workspace, last)) if *workspace == scope.workspace_id() => last.clone(),
            Some(_) | None => LastExport::Never,
        }
    }

    /// An export of `scope` begins. It is the only one of its account.
    pub(super) fn begin(&self, scope: &Scope) -> Record {
        let (whose, workspace) = (whose(scope), scope.workspace_id());
        let began_at = now();
        let running = LastExport::Running { began_at };
        self.all().insert(whose, (workspace, running));
        Record {
            all: self.clone(),
            whose,
            workspace,
            began_at,
            is_over: false,
        }
    }
}

fn now() -> Timestamp {
    OffsetDateTime::now_utc().into()
}

/// What is said of one export, while it runs. One that is dropped before its end was not taken to its end.
#[derive(Debug)]
pub(super) struct Record {
    all: LastExports,
    whose: Whose,
    workspace: WorkspaceId,
    began_at: Timestamp,
    is_over: bool,
}

impl Record {
    /// All of it was given out.
    pub(super) fn whole(&mut self) {
        let (began_at, ended_at) = (self.began_at, now());
        self.is(LastExport::Whole { began_at, ended_at });
    }

    pub(super) fn broke_off(&mut self, why: ExportEnd) {
        let (began_at, ended_at) = (self.began_at, now());
        self.is(LastExport::BrokeOff {
            began_at,
            ended_at,
            why,
        });
    }

    fn is(&mut self, last: LastExport) {
        self.is_over = true;
        self.all.all().insert(self.whose, (self.workspace, last));
    }
}

impl Drop for Record {
    fn drop(&mut self) {
        if !self.is_over {
            self.broke_off(ExportEnd::NotTaken);
        }
    }
}

/// Says what became of the last export that the caller began in this workspace, and why it broke off if it did.
///
/// A download that breaks off cannot say why, so ask here. `state` is `never`, `running`, `whole` or `broke_off`, and `why`
/// says it of the last: `not_taken` if the connection was closed from the other side, or took less than 16 KiB a second.
/// A token is told of the exports that were begun with it, and nobody of those of others. The server forgets it when it
/// starts anew, and an export that ran then broke off.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/export/state",
    tag = "exports",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-in-space" = json!(true)),
    ),
    params(("workspace_id" = WorkspaceId, Path)),
    responses(
        (status = 200, description = "What became of it", body = LastExport),
        Refusals,
    )
)]
pub(crate) async fn get_export_state(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
) -> Result<Json<LastExport>, AppError> {
    Ok(Json(state.exports().last().of(&scope)))
}
