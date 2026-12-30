//! What one account may have the server do at the same time, whatever it signs in with, and how often one
//! API token may ask. Both are decided before the request gets near the database, so that somebody who is
//! over a limit costs nothing and holds up nobody.

use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::anyhow;
use axum::extract::{FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use zettel_api::{ApiTokenId, UserId, WorkspaceId};
use zettel_db::{Channel, ClientInfo, Credential, DbError, Principal};

use super::rate_limit::Network;
use super::short::NoWorkspace;
use super::turns::{Missed, Room, Turn, Turns};
use super::{Client, is_api};
use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{NotAnswered, Presented, channel, presented};
use crate::meta::is_probe;

/// For one account, with all its browsers and programs. 6 is what a browser opens to one server without
/// HTTP/2, so there nobody ever waits. With HTTP/2 a proxy passes on up to 128 at a time, however many tabs
/// there are, and those that wait do so for a few milliseconds. The database has 20 connections.
const PER_ACCOUNT: Room = Room {
    running: 6,
    waiting: 128,
};

/// For all the programs of one account together, so that half of its places are left for the person. More
/// tools than an AI client runs at once find room to wait.
const PER_PROGRAMS: Room = Room {
    running: 3,
    waiting: 60,
};

/// For one address, while it is asked whose a secret is that this server has not seen since it started. Each
/// takes one short query. After a restart everybody asks at once, maybe through one proxy.
const PER_STRANGERS: Room = Room {
    running: 4,
    waiting: 1000,
};

/// For the sign-in provider, when it tells this server about people and groups. Each of its changes waits for the one
/// before it in the database, and must not keep the connections from everybody else meanwhile. That is the only limit on
/// how much it sends: one that has thousands of people sends them all in one go, skips over whoever is refused, and never
/// says a second time that somebody is gone.
const PER_PROVIDER: Room = Room {
    running: 2,
    waiting: 1000,
};

/// How long a request waits for its turn. Whatever takes that long would not become useful by waiting on.
pub(crate) const PATIENCE: Duration = Duration::from_secs(5);

/// The same for the sign-in provider, for which nobody sits and waits.
const PATIENCE_WITH_PROVIDER: Duration = Duration::from_secs(25);

/// How many secrets are remembered. One takes about 100 bytes.
const MAX_KNOWN: usize = 10_000;

/// What turns are counted for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Lane {
    Programs(UserId),
    Account(UserId),
    Strangers(Network),
    Provider,
}

/// The place of a request of the sign-in provider. It is held until there is an answer.
#[derive(Debug)]
pub(crate) struct ProviderTurn {
    _held: Turn<Lane>,
}

/// Whose a secret is. None of it can change while the secret is good.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Known {
    user: UserId,
    /// `None` for a session.
    token: Option<KnownToken>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KnownToken {
    id: ApiTokenId,
    workspace: WorkspaceId,
}

impl From<&Principal> for Known {
    fn from(principal: &Principal) -> Self {
        let token = match principal.credential() {
            Credential::Token {
                id, workspace_id, ..
            } => Some(KnownToken {
                id: *id,
                workspace: *workspace_id,
            }),
            Credential::Session { .. } | Credential::Assistant { .. } => None,
        };
        Self {
            user: principal.user_id(),
            token,
        }
    }
}

/// The SHA-256 of a secret.
type Hash = [u8; 32];

/// Whose the secrets are that were valid when they were last looked at. It says who has to wait, and never
/// lets anybody in: the handler looks every secret up again.
#[derive(Debug, Default)]
struct KnownSecrets {
    by_hash: Mutex<HashMap<Hash, (Known, Instant)>>,
}

impl KnownSecrets {
    fn find(&self, hash: &Hash, now: Instant) -> Option<Known> {
        let mut by_hash = self.lock();
        let (known, used) = by_hash.get_mut(hash)?;
        *used = now;
        Some(*known)
    }

    /// Only for a secret that the database knows: whoever makes some up must not push out real ones.
    fn remember(&self, hash: Hash, known: Known, now: Instant) {
        let mut by_hash = self.lock();
        if by_hash.len() >= MAX_KNOWN && !by_hash.contains_key(&hash) {
            let oldest = by_hash.iter().min_by_key(|(_, (_, used))| *used);
            if let Some(oldest) = oldest.map(|(hash, _)| *hash) {
                by_hash.remove(&oldest);
            }
        }
        by_hash.insert(hash, (known, now));
    }

    fn forget(&self, hash: &Hash) {
        self.lock().remove(hash);
    }

    /// Nothing that holds the lock can leave the map half changed, so a panic does not spoil it.
    fn lock(&self) -> MutexGuard<'_, HashMap<Hash, (Known, Instant)>> {
        self.by_hash.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Who is known, and who runs what.
#[derive(Debug, Default)]
pub(super) struct Callers {
    known: KnownSecrets,
    turns: Turns<Lane>,
}

impl Callers {
    /// While it is asked whether a request comes from the sign-in provider.
    pub(super) async fn stranger_at(&self, client: &Client) -> Result<ProviderTurn, AppError> {
        let _held = self.stranger(client).await?;
        Ok(ProviderTurn { _held })
    }

    pub(super) async fn provider(&self) -> Result<ProviderTurn, AppError> {
        let turn = self
            .turns
            .turn(&[(Lane::Provider, PER_PROVIDER)], PATIENCE_WITH_PROVIDER);
        Ok(ProviderTurn { _held: turn.await? })
    }

    async fn turn_of(&self, caller: Known) -> Result<Turn<Lane>, AppError> {
        let account = (Lane::Account(caller.user), PER_ACCOUNT);
        let programs = (Lane::Programs(caller.user), PER_PROGRAMS);
        if caller.token.is_some() {
            Ok(self.turns.turn(&[programs, account], PATIENCE).await?)
        } else {
            Ok(self.turns.turn(&[account], PATIENCE).await?)
        }
    }

    /// Counts for every network around the address, as other limits do.
    async fn stranger(&self, client: &Client) -> Result<Turn<Lane>, AppError> {
        let lane = |(times, network): (u32, Network)| {
            let times = times as usize;
            let room = Room {
                running: PER_STRANGERS.running * times,
                waiting: PER_STRANGERS.waiting * times,
            };
            (Lane::Strangers(network), room)
        };
        let lanes: Vec<_> = Network::around(client.ip).map(lane).collect();
        let turn = self.turns.turn(&lanes, PATIENCE).await;
        turn.map_err(|missed| match missed {
            // Each of those before asks the database one short question. If that takes so long, nobody asks too
            // often, and the database is slow.
            Missed::TooLate => {
                DbError::Unavailable(anyhow!("it did not say who others are")).into()
            }
            Missed::NoRoom => missed.into(),
        })
    }
}

/// The place that a request has among those of its account.
///
/// It has it until there is an answer. That is soon, but for a handler that takes in a file: for that one it is
/// when the last byte has come, and a few people with a slow connection could use up what they have. Such a
/// handler takes this in, and gives the place back once it has checked who calls and what they may do. How
/// many of them there are then has to have a limit of its own, for which it waits **after** that.
///
/// An answer that takes long has begun, and a WebSocket is open, so neither holds a place.
#[derive(Debug, Clone, Default)]
pub(crate) struct Place(Arc<Mutex<Option<Turn<Lane>>>>);

impl Place {
    /// `None` for a request that keeps no turn, as one with a secret that nobody has.
    fn new(turn: Option<Turn<Lane>>) -> Self {
        Self(Arc::new(Mutex::new(turn)))
    }

    /// Lets the next request of the account in. What this one does from now on counts for nobody.
    pub(crate) fn give_back(&self) {
        let turn = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        drop(turn);
    }
}

impl<S: Sync> FromRequestParts<S> for Place {
    type Rejection = Infallible;

    /// Of a request that holds no turn, as from inside the server, it is empty.
    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Infallible> {
        Ok(parts.extensions.get().cloned().unwrap_or_default())
    }
}

/// Lets a request in when it is its turn, and holds the turn until there is an answer, or the handler gives
/// it back (see [`Place`]). A WebSocket has its
/// answer once it is open, and is counted elsewhere (`events/limits.rs`).
///
/// For the application, and for whatever is around it and asks for credentials itself. A request that comes
/// from inside the server passes: whoever sends it holds a turn already, and would wait for itself.
pub(crate) async fn admit(
    State(state): State<AppState>,
    client: Client,
    mut request: Request,
    next: Next,
) -> Result<Response, AppError> {
    let channel = channel(request.extensions());
    let path = request.uri().path();
    let is_probe = is_probe(path);
    if is_from_inside(channel) || !is_api(path) {
        return Ok(next.run(request).await);
    }
    // Whoever has asked already does not wait as long again.
    let is_asked = request.extensions().get::<NotAnswered>().is_some();
    let shown = presented(request.headers(), state.session_cookie(), channel);
    let Some(hash) = shown.hash().filter(|_| !is_asked) else {
        return Ok(next.run(request).await);
    };
    let known = &state.limits().callers.known;
    if is_probe && known.find(&hash, Instant::now()).is_none() {
        // To ask who it is would take longer than the answer when the database is gone.
        return Ok(next.run(request).await);
    }
    let turn = match turn(&state, &client, &shown, hash).await? {
        Admitted::Holding(turn) => Some(turn),
        Admitted::Unknown => None,
        Admitted::NotAnswered => {
            request.extensions_mut().insert(NotAnswered);
            None
        }
    };
    let place = Place::new(turn);
    request.extensions_mut().insert(place.clone());
    let response = next.run(request).await;
    place.give_back();
    if response.status() == StatusCode::UNAUTHORIZED {
        state.limits().callers.known.forget(&hash);
    }
    Ok(response)
}

/// Whether the server made the request itself, for somebody whose own request is still being answered.
fn is_from_inside(channel: Channel) -> bool {
    match channel {
        Channel::Rest => false,
        Channel::Mcp | Channel::Assistant => true,
    }
}

/// How a request goes on.
enum Admitted {
    Holding(Turn<Lane>),
    /// Nobody has this secret. The handler finds that out for itself.
    Unknown,
    /// The database did not say whose the secret is. The handler may not need to know.
    NotAnswered,
}

/// A request without a known caller must not keep the place it was asked about on: it may take half a minute to send its body,
/// and everybody new at that address would wait for it.
async fn turn(
    state: &AppState,
    client: &Client,
    shown: &Presented,
    hash: Hash,
) -> Result<Admitted, AppError> {
    let caller = match whose(state, client, shown, hash).await? {
        Whose::Theirs(caller) => caller,
        // The handler asks as well, and then the answer says what is wrong, and the log why.
        Whose::Nobodys | Whose::Failed(_) => return Ok(Admitted::Unknown),
        Whose::NotAnswered => return Ok(Admitted::NotAnswered),
    };
    if let Some(token) = caller.token {
        state.limits().token(token.id)?;
    }
    let turn = state.limits().callers.turn_of(caller).await;
    turn.map(Admitted::Holding)
}

/// The workspace of the API token in these headers, for an address that does not say it. It lets nobody in either: an old
/// secret is found out by whoever answers in that workspace.
pub(super) async fn workspace_of(
    state: &AppState,
    client: &Client,
    headers: &HeaderMap,
) -> Result<WorkspaceId, NoWorkspace> {
    let shown = presented(headers, state.session_cookie(), Channel::Rest);
    let hash = match &shown {
        Presented::Token(_) => shown.hash().ok_or(NoWorkspace::Stranger)?,
        // Whether the session is good still is not asked: either way there has to be another address.
        Presented::Session(_) | Presented::Assistant(_) => return Err(NoWorkspace::NotNamed),
        Presented::Nothing => return Err(NoWorkspace::Stranger),
    };
    match whose(state, client, &shown, hash).await {
        Ok(Whose::Theirs(Known {
            token: Some(token), ..
        })) => Ok(token.workspace),
        Ok(Whose::Theirs(Known { token: None, .. }) | Whose::Nobodys) => Err(NoWorkspace::Stranger),
        Ok(Whose::NotAnswered) => Err(NoWorkspace::NotAnswered),
        // Nobody asks after this, and a good token must not be called a wrong one.
        Ok(Whose::Failed(error)) => {
            tracing::error!(?error, "the database could not say whose an API token is");
            Err(NoWorkspace::NotAnswered)
        }
        Err(AppError::RateLimited { wait }) => Err(NoWorkspace::TooManyAsk { wait }),
        Err(error) => {
            tracing::error!(?error, "nobody could say whose an API token is");
            Err(NoWorkspace::NotAnswered)
        }
    }
}

/// What there is to say about a secret.
enum Whose {
    Theirs(Known),
    Nobodys,
    /// The database did not say.
    NotAnswered,
    /// It could not say, for a reason that does not pass by itself.
    Failed(DbError),
}

/// Asks the database only about a secret that is new here, and only when it is the turn of its network.
async fn whose(
    state: &AppState,
    client: &Client,
    shown: &Presented,
    hash: Hash,
) -> Result<Whose, AppError> {
    let callers = &state.limits().callers;
    if let Some(caller) = callers.known.find(&hash, Instant::now()) {
        return Ok(Whose::Theirs(caller));
    }
    let asking = callers.stranger(client).await?;
    let met = meet(state, client, shown, hash).await;
    drop(asking);
    Ok(match met {
        Ok(Some(caller)) => Whose::Theirs(caller),
        Ok(None) => Whose::Nobodys,
        Err(DbError::Unavailable(_)) => Whose::NotAnswered,
        Err(
            failed @ (DbError::OutcomeUnknown(_)
            | DbError::Constraint { .. }
            | DbError::Refused(_)
            | DbError::RefusedNamed { .. }
            | DbError::Internal(_)),
        ) => Whose::Failed(failed),
    })
}

/// Finds out whose a new secret is, and remembers it. Others may have asked while this one waited.
async fn meet(
    state: &AppState,
    client: &Client,
    shown: &Presented,
    hash: Hash,
) -> Result<Option<Known>, DbError> {
    let known = &state.limits().callers.known;
    if let Some(caller) = known.find(&hash, Instant::now()) {
        return Ok(Some(caller));
    }
    let Some(found) = look_up(state, client, shown).await? else {
        return Ok(None);
    };
    let caller = Known::from(&found);
    known.remember(hash, caller, Instant::now());
    Ok(Some(caller))
}

async fn look_up(
    state: &AppState,
    client: &Client,
    shown: &Presented,
) -> Result<Option<Principal>, DbError> {
    match shown {
        Presented::Nothing => Ok(None),
        Presented::Session(secret) | Presented::Assistant(secret) => {
            let client = ClientInfo {
                ip: client.ip,
                user_agent: client.user_agent.as_deref(),
            };
            let session = state.db().principal_by_session(secret, client).await?;
            Ok(session.map(Principal::from))
        }
        Presented::Token(secret) => state.db().principal_by_token(secret, Channel::Rest).await,
    }
}

#[cfg(test)]
#[path = "callers_tests.rs"]
mod tests;
