//! Who is behind an MCP request, as far as `zettel-mcp` has to know.

use std::sync::Arc;

use axum::http::header;
use axum::http::request::Parts;
use zettel_db::{Credential, Reach, Refusal};
use zettel_mcp::{Caller, Place, Places};

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::ai_client;
use crate::http::CallsByAi;

impl Places for CallsByAi {
    fn take(&self) -> Option<Place> {
        Self::take(self).map(|share| Box::new(share) as Place)
    }
}

/// The program with the token in the request. 401 without a valid one, also for somebody who is signed in at
/// a browser: nothing here ever reads the cookie, so no other site can make a browser act here.
pub(super) async fn caller(parts: &Parts, state: &AppState) -> Result<Caller, AppError> {
    let program = ai_client(parts, state).await?;
    let credential = program.as_ref().map(|program| program.credential());
    let Some(Credential::Token {
        id,
        workspace_id,
        scope,
        reach,
        ..
    }) = credential
    else {
        return Err(Refusal::SIGN_IN_FIRST.into());
    };
    let authorization = parts.headers.get(header::AUTHORIZATION).cloned();
    let mut authorization = authorization.ok_or(Refusal::SIGN_IN_FIRST)?;
    // Keeps it out of everything that writes down a request.
    authorization.set_sensitive(true);
    Ok(Caller {
        workspace_id: *workspace_id,
        scope: *scope,
        reach: match reach {
            Reach::Workspace => None,
            Reach::Space(space) => Some(*space),
        },
        authorization,
        places: Arc::new(state.limits().calls_by_ai(*id)),
    })
}
