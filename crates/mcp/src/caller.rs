//! Whoever sent a request, as far as this crate has to know.

use axum::http::HeaderValue;
use zettel_api::{SpaceId, TokenScope, WorkspaceId};

/// The program behind an API token. The server found out about it before it passed the request on.
///
/// It fills the path of a call, and shortens the list of tools to what can succeed. It allows nothing: the
/// route finds out everything again, from `authorization`.
#[derive(Debug, Clone)]
pub struct Caller {
    pub workspace_id: WorkspaceId,
    /// The one that counts here, which may be less than the token's own.
    pub scope: TokenScope,
    /// The only space the token is for.
    pub reach: Option<SpaceId>,
    /// The header as it was sent.
    pub authorization: HeaderValue,
}
