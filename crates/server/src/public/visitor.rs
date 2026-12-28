//! Who a visitor is: somebody who has shown the secret of a public link.

use axum::extract::{FromRequestParts, Path};
use axum::http::request::Parts;
use serde::Deserialize;
use zettel_api::PublicLinkSecret;
use zettel_db::public::Visitor;
use zettel_db::{Refusal, SecretHash};

use crate::AppState;
use crate::app_error::AppError;
use crate::http::{Client, Haste, Visit};

/// A visitor with a link that is good now, and their turn, which is over when this is dropped. The secret is the
/// `{secret}` in the path. It looks at nothing else: neither at a cookie nor at a token.
///
/// List it before anything else that can fail. Whatever is wrong with a link, and whatever stands behind it in the
/// address, the answer is `link_invalid` with the same words.
#[derive(Debug)]
pub(crate) struct Visiting {
    pub(crate) visitor: Visitor,
    pub(crate) visit: Visit,
    /// Of the connection that they ask on.
    pub(crate) haste: Haste,
}

/// As text: what is no secret is no other error than a wrong one.
#[derive(Debug, Deserialize)]
struct LinkPath {
    secret: String,
}

impl FromRequestParts<AppState> for Visiting {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let Ok(client) = Client::from_request_parts(parts, state).await;
        let visit = state.limits().visit(client.ip).await?;
        let secret = secret(parts, state).await.ok_or(Refusal::LINK_INVALID)?;
        let visitor = state.db().visitor(&SecretHash::of(&secret)).await?;
        // A request without one comes from a test that has no connection.
        let haste = parts.extensions.get::<Haste>().cloned();
        Ok(Self {
            visitor,
            visit,
            haste: haste.unwrap_or_default(),
        })
    }
}

async fn secret(parts: &mut Parts, state: &AppState) -> Option<PublicLinkSecret> {
    let path = Path::<LinkPath>::from_request_parts(parts, state).await;
    let Path(LinkPath { secret }) = path.ok()?;
    PublicLinkSecret::try_from(secret).ok()
}
