//! Where the assistant of the server may ask at all.
//!
//! In a workspace the gate of each route decides about it, as about everybody (`auth/scoped.rs`). A route
//! without such a gate knows of no workspace, and so of no switch, no agreement and no space that is closed
//! to the assistant: it is refused here, by what the document says about the route.

use axum::extract::{MatchedPath, Request};
use axum::middleware::Next;
use axum::response::Response;
use zettel_db::{Channel, Refusal};
use zettel_ops::Audience;

use crate::app_error::AppError;
use crate::auth::channel;
use crate::openapi::operation;

/// Refuses whatever the assistant asks outside of the routes for the members of a workspace, also what is no
/// route. Everybody else passes.
pub(crate) async fn in_workspaces_only(request: Request, next: Next) -> Result<Response, AppError> {
    match channel(request.extensions()) {
        Channel::Rest | Channel::Mcp => {}
        Channel::Assistant => {
            let route = request.extensions().get::<MatchedPath>();
            let route = route.map_or("", MatchedPath::as_str);
            let operation = operation(request.method(), route)?;
            if !operation.is_some_and(|operation| has_a_gate(operation.audience)) {
                return Err(Refusal::ASSISTANT_ONLY_READS.into());
            }
        }
    }
    Ok(next.run(request).await)
}

/// Whether a route for this audience asks who is in the workspace, with `Scoped` or `PageScoped`.
fn has_a_gate(audience: Audience) -> bool {
    match audience {
        Audience::Member
        | Audience::FullMember
        | Audience::WorkspaceAdmin
        | Audience::WorkspaceOwner => true,
        Audience::Public
        | Audience::Session
        | Audience::InstanceAdmin
        | Audience::WorkspaceMaker
        | Audience::Token => false,
    }
}
