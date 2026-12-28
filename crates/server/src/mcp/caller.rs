//! Who is behind an MCP request, as far as `zettel-tools` has to know.

use axum::http::request::Parts;
use axum::http::{HeaderValue, header};
use zettel_db::{Credential, Reach, Refusal};
use zettel_tools::Caller;

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::ai_client;

/// The program with the token in the request. 401 without a valid one, also for somebody who is signed in at
/// a browser: nothing here ever reads the cookie, so no other site can make a browser act here.
pub(super) async fn caller(parts: &Parts, state: &AppState) -> Result<Caller, AppError> {
    let program = ai_client(parts, state).await?;
    let credential = program.as_ref().map(|program| program.credential());
    let Some(Credential::Token {
        workspace_id,
        scope,
        reach,
        ..
    }) = credential
    else {
        return Err(Refusal::SIGN_IN_FIRST.into());
    };
    let authorization = parts.headers.get(header::AUTHORIZATION).cloned();
    let authorization = authorization.ok_or(Refusal::SIGN_IN_FIRST)?;
    Ok(Caller {
        workspace_id: *workspace_id,
        scope: *scope,
        reach: match reach {
            Reach::Workspace => None,
            Reach::Space(space) => Some(*space),
        },
        authorization: secret(authorization),
    })
}

/// Keeps a header out of everything that writes down a request.
fn secret(mut value: HeaderValue) -> HeaderValue {
    value.set_sensitive(true);
    value
}

#[cfg(test)]
mod tests {
    use zettel_api::{TokenScope, WorkspaceId};

    use super::*;

    #[test]
    fn a_caller_can_be_written_down_without_the_token() {
        let caller = Caller {
            workspace_id: WorkspaceId::generate(),
            scope: TokenScope::Read,
            reach: None,
            authorization: secret(HeaderValue::from_static("Bearer ztl_pat_x")),
        };
        assert!(!format!("{caller:?}").contains("ztl_pat_"));
    }
}
