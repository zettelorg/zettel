//! What goes over one socket: reading, writing, and the last word.

use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::body::Bytes;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt as _, StreamExt as _};
use tokio::sync::mpsc;
use tokio::time::{MissedTickBehavior, interval, timeout};
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::Frame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::{Data, OpCode};
use tokio_tungstenite::tungstenite::{Error, Message};
use zettel_collab::CloseReason;
use zettel_collab::frames::{ClientFrame, Join, ServerFrame};
use zettel_doc::engine::MessageLimits;
use zettel_doc::schema::DOC_SCHEMA_VERSION;

use super::upgrade::PageSocket;
use super::{End, Table};
use crate::collab::outbox::{Mail, Outgoing, Signs};
use crate::collab::room::ToRoom;

/// How long a browser has for its first frame.
const FIRST_FRAME: Duration = Duration::from_secs(10);
/// Between two pings.
const PING: Duration = Duration::from_secs(20);
/// A client that has not said anything for this long, not even answered a ping, is gone.
const SILENCE: Duration = Duration::from_secs(60);
/// A large message goes in parts of this size.
const PART: usize = 64 << 10;
/// How long a message may take to go out, and the bytes per second that a client has to read of a large one.
const STALLED: Duration = Duration::from_secs(30);
const SLOWEST: usize = 16 << 10;
/// How long a client has to read what was sent before, and to answer the last word. A server that stops has
/// less time.
const GOODBYE: Duration = Duration::from_secs(5);
const SHORT_GOODBYE: Duration = Duration::from_secs(1);

type Sink<'a> = SplitSink<&'a mut PageSocket, Message>;
type Stream<'a> = SplitStream<&'a mut PageSocket>;

/// The frame that says who joins with what.
pub(super) async fn first_frame(
    stream: &mut Stream<'_>,
    limits: &MessageLimits,
) -> Result<Join, End> {
    let first = timeout(FIRST_FRAME, next_frame(stream)).await;
    let frame = first.unwrap_or(Err(End::Closed(CloseReason::Busy)))?;
    match ClientFrame::decode(&frame, limits) {
        Ok(ClientFrame::Join(join)) if join.schema_version == DOC_SCHEMA_VERSION => Ok(join),
        Ok(ClientFrame::Join(_)) => Err(End::Closed(CloseReason::OtherSchema)),
        Ok(ClientFrame::Update(_) | ClientFrame::Rescue(_) | ClientFrame::Awareness(_)) => {
            Err(End::Closed(CloseReason::Invalid))
        }
        Err(error) => Err(End::Closed(error.close_reason())),
    }
}

/// The next frame of the page. Each is one binary message.
async fn next_frame(stream: &mut Stream<'_>) -> Result<Bytes, End> {
    loop {
        match stream.next().await {
            Some(Ok(Message::Binary(frame))) => return Ok(frame),
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            Some(Ok(Message::Text(_) | Message::Frame(_))) => {
                return Err(End::Closed(CloseReason::Invalid));
            }
            Some(Ok(Message::Close(_))) | None => return Err(End::Left),
            Some(Err(error)) => return Err(end_of(&error)),
        }
    }
}

fn end_of(error: &Error) -> End {
    if matches!(error, Error::Capacity(_)) {
        End::Closed(CloseReason::TooLarge)
    } else {
        // The connection is lost, or this never was a browser.
        End::Left
    }
}

/// Passes on what the client sends.
pub(super) struct Reader<'t, 's> {
    table: &'t Table<'t>,
    stream: Stream<'s>,
    signs: Signs,
}

impl<'t, 's> Reader<'t, 's> {
    pub(super) fn new(table: &'t Table<'t>, stream: Stream<'s>, signs: Signs) -> Self {
        Self {
            table,
            stream,
            signs,
        }
    }

    pub(super) async fn run(mut self) -> End {
        loop {
            if let Err(end) = self.pass_one().await {
                return end;
            }
        }
    }

    async fn pass_one(&mut self) -> Result<(), End> {
        // An account that is far ahead of the saves is slowed down here. It answers no pings meanwhile,
        // and that is not held against it.
        self.signs.may_read().await;
        let frame = self.next().await?;
        if !self.table.has_reserved.load(Ordering::Relaxed) {
            // Nobody sends anything before `ready`.
            return Err(End::Closed(CloseReason::Invalid));
        }
        let visit = self.table.visit;
        let account = visit.person.user_id;
        let budgets = &visit.rooms.budgets;
        let load = budgets.frame(visit.body.workspace_id(), account, frame.len());
        let load = load.ok_or(CloseReason::Busy)?;
        let peer = visit.peer;
        let letter = ToRoom::Frame { peer, frame, load };
        // This waits while the room has too much to do.
        Ok(self.table.seat.send(letter).await?)
    }

    /// Any message shows that the client is there, a pong as well.
    async fn next(&mut self) -> Result<Bytes, End> {
        loop {
            let Ok(message) = timeout(SILENCE, self.stream.next()).await else {
                return Err(End::Left);
            };
            match message {
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                Some(Ok(Message::Binary(frame))) => return Ok(frame),
                Some(Ok(Message::Text(_) | Message::Frame(_))) => {
                    return Err(End::Closed(CloseReason::Invalid));
                }
                Some(Ok(Message::Close(_))) | None => return Err(End::Left),
                Some(Err(error)) => return Err(end_of(&error)),
            }
        }
    }
}

/// Whether a frame has something of the page in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Content {
    Text,
    /// Where somebody is on the page. There is a newer one soon.
    Cursors,
    Nothing,
}

impl Content {
    /// Only asked when it matters, which is rare.
    fn of(frame: &Bytes) -> Self {
        match ServerFrame::decode(frame) {
            Ok(ServerFrame::Message(_)) => Self::Nothing,
            Ok(ServerFrame::Log(log)) if log.entries.is_empty() => Self::Nothing,
            Ok(ServerFrame::Awareness(_)) => Self::Cursors,
            Ok(ServerFrame::Log(_) | ServerFrame::Document(_)) | Err(_) => Self::Text,
        }
    }
}

/// Writes what the room, and the socket's own reading of the log, have for the client.
pub(super) struct Writer<'t, 's> {
    table: &'t Table<'t>,
    sink: Sink<'s>,
    mail: Mail,
    /// Parts of the log. They are here before the room has anything to say, so they go first.
    pages: mpsc::Receiver<Bytes>,
}

impl<'t, 's> Writer<'t, 's> {
    pub(super) fn new(
        table: &'t Table<'t>,
        sink: Sink<'s>,
        mail: Mail,
        pages: mpsc::Receiver<Bytes>,
    ) -> Self {
        Self {
            table,
            sink,
            mail,
            pages,
        }
    }

    pub(super) async fn run(mut self) -> End {
        match self.write_all().await {
            Ok(why) => End::Closed(why),
            Err(end) => end,
        }
    }

    async fn write_all(&mut self) -> Result<CloseReason, End> {
        let mut pings = interval(PING);
        pings.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                biased;
                _ = pings.tick() => self.send(Message::Ping(Bytes::new())).await?,
                Some(page) = self.pages.recv() => self.pass(page).await?,
                outgoing = self.mail.next() => match outgoing {
                    Some(Outgoing::Frame(frame)) => {
                        let bytes = frame.len();
                        self.pass(frame).await?;
                        self.mail.written(bytes);
                    }
                    Some(Outgoing::JoinGap) => self.table.gap.notify_one(),
                    Some(Outgoing::Close(why)) => return Ok(why),
                    None => return Ok(self.table.seat.end()),
                },
            }
        }
    }

    /// From the moment that something was announced which may have ended the client's access, nothing of the
    /// page goes out until that was looked up. What says how the socket is doing still does.
    async fn pass(&mut self, frame: Bytes) -> Result<(), End> {
        let watch = &self.table.visit.watch;
        if !watch.is_certain() {
            match Content::of(&frame) {
                Content::Nothing => {}
                Content::Cursors => return Ok(()),
                Content::Text => watch.certain().await,
            }
        }
        let limit = STALLED + Duration::from_secs((frame.len() / SLOWEST) as u64);
        match timeout(limit, self.write(frame)).await {
            Ok(written) => written?,
            Err(_elapsed) => return Err(End::Closed(CloseReason::Busy)),
        }
        self.table.written.notify_one();
        Ok(())
    }

    async fn write(&mut self, mut frame: Bytes) -> Result<(), End> {
        if frame.len() <= PART {
            return self.send(Message::Binary(frame)).await;
        }
        let mut kind = Data::Binary;
        while !frame.is_empty() {
            let part = frame.split_to(PART.min(frame.len()));
            let part = Frame::message(part, OpCode::Data(kind), frame.is_empty());
            self.send(Message::Frame(part)).await?;
            kind = Data::Continue;
        }
        Ok(())
    }

    /// An error is a connection that is lost.
    async fn send(&mut self, message: Message) -> Result<(), End> {
        let sent = self.sink.send(message).await;
        sent.map_err(|_lost| End::Left)
    }
}

/// Says why, and waits for the answer: closing the connection while something from the client is unread
/// would take the reason away before the client has read it.
pub(super) async fn close(mut socket: PageSocket, why: CloseReason) {
    let patience = if why == CloseReason::Stopping {
        SHORT_GOODBYE
    } else {
        GOODBYE
    };
    let goodbye = async {
        let frame = CloseFrame {
            code: why.code().into(),
            reason: reason(why).into(),
        };
        if socket.close(Some(frame)).await.is_ok() {
            while let Some(Ok(_)) = socket.next().await {}
        }
    };
    // It ends either way.
    let _ = timeout(patience, goodbye).await;
}

/// For whoever reads it in the tools of a browser. The code is what counts.
fn reason(why: CloseReason) -> &'static str {
    match why {
        CloseReason::Stopping => "the server stops",
        CloseReason::Restarting => "connect again",
        CloseReason::Busy => "too much at once",
        CloseReason::Invalid => "this was not expected",
        CloseReason::SignedOut => "signed out",
        CloseReason::Forbidden => "the page cannot be opened any more",
        CloseReason::Gone => "the page is gone",
        CloseReason::ClientIdTaken => "the client id is taken",
        CloseReason::Unreadable => "the page is damaged",
        CloseReason::StartedOver => "the page has a new document",
        CloseReason::TooLarge => "too large",
        CloseReason::OtherSchema => "another version of the document",
    }
}
