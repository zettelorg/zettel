//! The WebSocket of one page: who gets one, and its task from the upgrade to the last word.

mod admission;
mod guest;
mod incoming;
mod pace;
mod wire;

use std::convert::Infallible;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::extract::ws::WebSocketUpgrade;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::{FromRequestParts, State};
use axum::http::request::Parts;
use axum::response::Response;
use futures_util::StreamExt as _;
use tokio::sync::{Notify, mpsc};
use tokio_util::sync::CancellationToken;
use zettel_api::{AccessLevel, PageId, PresentPerson, WorkspaceId};
use zettel_collab::{CloseReason, PeerId};
use zettel_db::body::BodyRef;

use super::Rooms;
use super::budgets::Place;
use super::memory::Payer;
use super::outbox::outbox;
use super::registry::Seat;
use super::room::ToRoom;
use super::watch::{Commits, Visitor, Watch};
use crate::app_error::AppError;
use crate::auth::{AnyMember, Caller, PageScoped};
use crate::error::Refusals;
use crate::http::{Handshake, PathParams, Socket as PageSocket, upgrade_required};
use crate::pages::PagePath;
use crate::{ApiError, AppState};
use admission::Admission;
use guest::Guest;
pub(super) use pace::PagePace;
use wire::{Reader, Writer};

/// Every commit since before it was looked at who calls. If anything ends their access after that, the
/// socket hears it.
#[derive(Debug)]
pub(crate) struct Since(Commits);

impl FromRequestParts<AppState> for Since {
    type Rejection = Infallible;

    async fn from_request_parts(_: &mut Parts, state: &AppState) -> Result<Self, Infallible> {
        Ok(Self(state.db().signals()))
    }
}

/// Opens a WebSocket on which the text of a page is read and edited together with others.
///
/// Every frame is binary. The browser joins with the version of its document schema, its client id
/// and what it has already, and then sends the updates of its editor. The server sends every update once
/// it is stored, and what a `PageServerMessage` says. A page in the trash can be read and not
/// edited. The server closes with 4401 when the session or token ended, 4403 when the page cannot be
/// read any more, 4404 when it is gone, 4400 and 4413 for a frame that it does not take, 4409 for a
/// client id that is somebody else's, 4410 when the page cannot be read, 4412 when it has a new document,
/// 4426 for another version of the schema, 4429 when the account has so much open that there is no memory
/// for more, 4507 when the page takes more memory than this server has for one, and 1001, 1012 or 1013
/// when it is worth connecting again.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/socket",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    responses(
        (status = 101, description = "The socket"),
        Refusals,
        (status = 426, response = ApiError),
    )
)]
pub(crate) async fn open_page_socket(
    State(state): State<AppState>,
    Since(commits): Since,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Caller(caller): Caller,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    handshake: Handshake,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, AppError> {
    let db = state.db();
    let access = db.page_access(&scope, page_id, AccessLevel::View).await?;
    // axum has looked at the headers. What it makes of them would keep the largest message that was ever
    // sent in memory, for each socket.
    if upgrade.is_err() {
        return Ok(upgrade_required());
    }
    let stopping = state.shutdown().clone();
    let Some(rooms) = state.collab().rooms.clone() else {
        return Ok(handshake.answer(state.sockets(), wire::limits(), |socket| {
            wire::close(socket, CloseReason::Restarting, stopping.cancelled_owned())
        }));
    };
    let payer = Payer {
        workspace: scope.workspace_id(),
        account: Some(scope.user_id()),
    };
    let place = match rooms.admit(payer, page_id).await {
        Admission::Place(place) => place,
        Admission::Full(why, place) => {
            let full = async move |socket| {
                wire::close(socket, why, stopping.cancelled_owned()).await;
                drop(place);
            };
            return Ok(handshake.answer(state.sockets(), wire::limits(), full));
        }
        Admission::Crowded => {
            return Err(AppError::RateLimited {
                // Nobody knows when a tab is closed.
                wait: Duration::from_secs(30),
            });
        }
    };
    let person = db.caller(&scope).await?;
    let person = PresentPerson::new(person.user_id, person.display_name);
    // The page is loaded while the browser gets its answer.
    let seat = rooms.seat(access.body(), payer.account);
    let visitor = Visitor {
        caller,
        workspace: scope.workspace_id(),
        page: page_id,
    };
    Ok(
        handshake.answer(state.sockets(), wire::limits(), async move |socket| {
            let peer = PeerId(rooms.registry.next_id());
            let watch = rooms.watchers.add(peer.0, visitor, commits);
            let visit = Visit {
                rooms,
                _place: place,
                peer,
                person,
                body: access.body(),
                watch,
            };
            visit.serve(socket, seat, stopping).await;
        }),
    )
}

/// Why a socket ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    Closed(CloseReason),
    /// The client went away, or has not been heard of for too long. Nobody is there to be told.
    Left,
}

impl From<CloseReason> for End {
    fn from(why: CloseReason) -> Self {
        Self::Closed(why)
    }
}

/// Somebody who opens a page.
#[derive(Debug)]
struct Visit {
    rooms: Arc<Rooms>,
    _place: Place,
    peer: PeerId,
    person: PresentPerson,
    body: BodyRef,
    watch: Watch,
}

/// What the parts of one socket have in common.
#[derive(Debug)]
struct Table<'a> {
    visit: &'a Visit,
    seat: &'a Seat,
    /// What the room was told that this person may do. `None` before they enter.
    told: Mutex<Option<AccessLevel>>,
    /// The room has not all that this socket lacks.
    gap: Notify,
}

impl Table<'_> {
    fn told(&self) -> MutexGuard<'_, Option<AccessLevel>> {
        self.told.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn has_told(&self, level: AccessLevel) -> bool {
        *self.told() == Some(level)
    }

    /// The next [`Table::tell_level`] says it in any case.
    fn forget_level(&self) {
        *self.told() = None;
    }

    /// Tells the room what this person may do, if that is something new. What is sent to the room after this comes
    /// after it there too.
    async fn tell_level(&self) -> Result<(), CloseReason> {
        let level = self.visit.watch.level();
        if self.told().replace(level) == Some(level) {
            return Ok(());
        }
        let peer = self.visit.peer;
        self.seat.send(ToRoom::Level { peer, level }).await
    }
}

impl Visit {
    fn payer(&self) -> Payer {
        Payer {
            workspace: self.body.workspace_id(),
            account: Some(self.person.user_id),
        }
    }

    async fn serve(
        self,
        mut socket: PageSocket,
        seat: Result<Seat, CloseReason>,
        stopping: CancellationToken,
    ) {
        let end = match seat {
            Ok(seat) => self.talk(&mut socket, seat).await,
            Err(why) => End::Closed(why),
        };
        let end = match end {
            End::Closed(why) => {
                End::Closed(self.rooms.as_told_to(self.payer().account, self.body, why))
            }
            End::Left => End::Left,
        };
        tracing::debug!(?end, "the socket of a page ends");
        // It is on no list any more while it says goodbye, and somebody else can have its place.
        drop(self);
        match end {
            End::Closed(why) => wire::close(socket, why, stopping.cancelled_owned()).await,
            End::Left => {}
        }
    }

    /// From the first frame to the reason to end. The room hears that the peer has left when `seat` goes.
    async fn talk(&self, socket: &mut PageSocket, mut seat: Seat) -> End {
        let (sink, mut stream) = socket.split();
        let come_in = async {
            let join = wire::first_frame(&mut stream, &self.rooms).await?;
            seat.leave_as(self.peer).await?;
            Ok(join)
        };
        let join = tokio::select! {
            biased;
            why = self.watch.ended() => Err(End::Closed(why)),
            why = self.rooms.closing() => Err(End::Closed(why)),
            join = come_in => join,
        };
        let join = match join {
            Ok(join) => join,
            Err(end) => return end,
        };
        let table = Table {
            visit: self,
            seat: &seat,
            told: Mutex::new(None),
            gap: Notify::new(),
        };
        let ledger = self.rooms.pools.moving.clone();
        let (outbox, mail, signs) = outbox(ledger, self.payer());
        let (parts, own_parts) = mpsc::channel(1);
        // Side by side: a client that does not read keeps neither itself from being signed out, nor its
        // room from anything.
        tokio::select! {
            biased;
            why = self.watch.ended() => End::Closed(why),
            () = signs.cut() => End::Closed(CloseReason::Busy),
            end = Guest::new(&table, join, parts).run(outbox) => end,
            end = Writer::new(&table, sink, mail, own_parts, signs.cut_token()).run() => end,
            end = Reader::new(&table, stream, signs.clone()).run() => end,
        }
    }
}
