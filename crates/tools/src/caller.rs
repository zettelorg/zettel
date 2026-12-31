//! Whoever sent a request, as far as this crate has to know.

use axum::http::HeaderValue;
use zettel_api::{SpaceId, TokenPower, TokenScope, WorkspaceId};

/// The program behind an API token. The server found out about it before it passed the request on.
///
/// It fills the path of a call, and shortens the list of tools to what can succeed. It allows nothing: the
/// route finds out everything again, from `authorization`.
#[derive(Debug, Clone)]
pub struct Caller {
    pub workspace_id: WorkspaceId,
    pub power: TokenPower,
    /// The only space the token is for.
    pub reach: Option<SpaceId>,
    /// The header as it was sent.
    pub authorization: HeaderValue,
}

impl Caller {
    /// The scope that its token comes to here.
    #[must_use]
    pub fn scope(&self) -> TokenScope {
        self.power.scope()
    }
}
