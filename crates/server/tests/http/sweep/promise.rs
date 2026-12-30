//! What the document says about who may call an operation, in the types of the server.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result};
use serde_json::Value;
use zettel_api::{AccessLevel, TokenScope};
use zettel_ops::{Audience, Effect, Level, Operation, TokenNeed};

use crate::described;

/// What the document says about an operation, as far as it is about who may call it.
pub(super) struct Promise {
    /// `None` for the route that only the server of a sign-in provider calls.
    pub(super) operation: Option<&'static Operation>,
    pub(super) token: Option<TokenScope>,
    pub(super) level: Option<AccessLevel>,
}

impl Promise {
    fn of(operation: Option<&'static Operation>) -> Self {
        Self {
            operation,
            token: operation.and_then(|it| scope(it.token)),
            level: operation.and_then(|it| it.level).map(access),
        }
    }

    pub(super) fn audience(&self) -> Option<Audience> {
        self.operation.map(|operation| operation.audience)
    }

    pub(super) fn effect(&self) -> Option<Effect> {
        self.operation.map(|operation| operation.effect)
    }

    pub(super) fn in_space(&self) -> bool {
        self.operation.is_some_and(|operation| operation.in_space)
    }

    /// Whether its handler is written, as the route says where it is declared (`x-not-built`). The sweep holds
    /// that to what the route does: one that is marked answers as a stub, and no other does.
    pub(super) fn is_built(&self) -> bool {
        self.operation.is_none_or(|operation| operation.is_built)
    }
}

/// `None` where no token gets in, or none is asked for.
fn scope(need: TokenNeed) -> Option<TokenScope> {
    match need {
        TokenNeed::NotAsked | TokenNeed::Refused => None,
        TokenNeed::Read => Some(TokenScope::Read),
        TokenNeed::Write => Some(TokenScope::Write),
        TokenNeed::Full => Some(TokenScope::Full),
        TokenNeed::Admin => Some(TokenScope::Admin),
    }
}

fn access(level: Level) -> AccessLevel {
    match level {
        Level::View => AccessLevel::View,
        Level::Comment => AccessLevel::Comment,
        Level::Edit => AccessLevel::Edit,
        Level::Full => AccessLevel::Full,
    }
}

/// Of every operation in the document, by method and path.
pub(super) fn promises() -> Result<BTreeMap<String, Promise>> {
    let document: Value = serde_json::from_str(&zettel_server::openapi_json()?)?;
    let catalog = described::catalog()?;
    let mut promises = BTreeMap::new();
    for (path, item) in document["paths"].as_object().context("no paths")? {
        for method in item.as_object().context("not an object")?.keys() {
            let name = method.to_uppercase();
            let method = zettel_ops::Method::from_name(&name).context("an unknown method")?;
            let promise = Promise::of(catalog.at(&method, path));
            promises.insert(format!("{name} {path}"), promise);
        }
    }
    Ok(promises)
}
