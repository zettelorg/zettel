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

/// So many ends are kept. One goes only after that many newer ones, long after whoever watches has heard of it.
const MOST: usize = 1_000;

/// Whose it is, and of which workspace: that of an account at a browser, or that of one token of theirs, which learns of
/// nothing that others do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Whose {
    user: UserId,
    token: Option<ApiTokenId>,
    workspace: WorkspaceId,
}

impl Whose {
    fn of(scope: &Scope) -> Self {
        Self {
            user: scope.user_id(),
            token: scope.token(),
            workspace: scope.workspace_id(),
        }
    }
}

/// One for each that has begun an export, in each workspace. Clones share them.
#[derive(Debug, Clone, Default)]
pub(super) struct LastExports(Arc<Mutex<HashMap<Whose, LastExport>>>);

impl LastExports {
    fn all(&self) -> MutexGuard<'_, HashMap<Whose, LastExport>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `Never` after `Running` says that the server was started anew, and nothing else: neither an export in another
    /// workspace nor many others take away one that is running.
    pub(super) fn of(&self, scope: &Scope) -> LastExport {
        self.by(&Whose::of(scope))
    }

    fn by(&self, whose: &Whose) -> LastExport {
        self.all().get(whose).cloned().unwrap_or(LastExport::Never)
    }

    /// An export of `scope` begins. It is the only one of its account.
    pub(super) fn begin(&self, scope: &Scope) -> Record {
        self.begin_for(Whose::of(scope))
    }

    fn begin_for(&self, whose: Whose) -> Record {
        let began_at = now();
        self.keep(whose, LastExport::Running { began_at });
        Record {
            all: self.clone(),
            whose,
            began_at,
            is_over: false,
        }
    }

    fn keep(&self, whose: Whose, last: LastExport) {
        let mut all = self.all();
        all.insert(whose, last);
        if all.len() <= MOST {
            return;
        }
        // Those that run are as few as there are turns.
        let over = all.iter().filter_map(|(whose, last)| match last {
            LastExport::Whole { ended_at, .. } | LastExport::BrokeOff { ended_at, .. } => {
                Some((*ended_at, *whose))
            }
            LastExport::Never | LastExport::Running { .. } => None,
        });
        let oldest = over.min_by_key(|(ended_at, _)| *ended_at);
        if let Some((_, whose)) = oldest {
            all.remove(&whose);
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
        self.all.keep(self.whose, last);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn somebody() -> Whose {
        Whose {
            user: UserId::generate(),
            token: None,
            workspace: WorkspaceId::generate(),
        }
    }

    #[test]
    fn an_export_in_another_workspace_takes_nothing_from_the_one_before() {
        let all = LastExports::default();
        let here = somebody();
        let there = Whose {
            workspace: WorkspaceId::generate(),
            ..here
        };
        let mut first = all.begin_for(here);
        first.whole();
        drop(first);
        let _second = all.begin_for(there);
        assert!(matches!(all.by(&here), LastExport::Whole { .. }));
        assert!(matches!(all.by(&there), LastExport::Running { .. }));
    }

    #[test]
    fn only_so_many_ends_are_kept_and_whatever_runs() {
        let all = LastExports::default();
        let running = somebody();
        let _runs = all.begin_for(running);
        for _ in 0..MOST + 10 {
            drop(all.begin_for(somebody()));
        }
        assert_eq!(all.all().len(), MOST);
        assert!(matches!(all.by(&running), LastExport::Running { .. }));
        let newest = somebody();
        drop(all.begin_for(newest));
        assert!(matches!(all.by(&newest), LastExport::BrokeOff { .. }));
    }
}
