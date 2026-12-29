//! What goes over one socket: reading, writing, and the last word.

use std::time::Duration;

use axum::body::Bytes;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt as _, StreamExt as _};
use tokio::sync::mpsc;
use tokio::time::{MissedTickBehavior, interval, timeout};
use tokio_tungstenite::tungstenite::protocol::frame::Frame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::{Data, OpCode};
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Error, Message};
use tokio_util::sync::CancellationToken;
use zettel_collab::CloseReason;
use zettel_collab::frames::{ClientFrame, Join, ServerFrame, is_cursor};
use zettel_doc::schema::DOC_SCHEMA_VERSION;

use super::guest::Part;
use super::pace::CURSORS;
use super::{End, PageSocket, Table};
use crate::collab::outbox::{Mail, Outgoing, Signs};
use crate::collab::room::ToRoom;
use crate::collab::{Rooms, now};
use crate::http::buckets::Buckets;
use crate::http::{last_word, say_why};

/// A large message goes in parts of this size.
const PART: usize = 64 << 10;
/// How long a client has to read what was sent before, and to answer the last word.
const GOODBYE: Duration = Duration::from_secs(5);
/// The largest message from a browser: an update of 8 MiB, and what is before it.
const LARGEST_MESSAGE: usize = (8 << 20) + (1 << 10);
/// Each socket has this for reading, and there can be thousands.
const READ_BUFFER: usize = 8 << 10;

type Sink<'a> = SplitSink<&'a mut PageSocket, Message>;
type Stream<'a> = SplitStream<&'a mut PageSocket>;

/// How much the socket of a page reads at once, and in all for one message.
pub(super) fn limits() -> WebSocketConfig {
    WebSocketConfig::default()
        .read_buffer_size(READ_BUFFER)
        .max_message_size(Some(LARGEST_MESSAGE))
        .max_frame_size(Some(LARGEST_MESSAGE))
}

/// The frame that says who joins with what.
pub(super) async fn first_frame(stream: &mut Stream<'_>, rooms: &Rooms) -> Result<Join, End> {
    // However many pings come before it.
    let first = next_frame(stream, rooms.pace.open.silence);
    let first = timeout(rooms.pace.first_frame, first).await;
    let frame = first.unwrap_or(Err(End::Closed(CloseReason::Busy)))?;
    match ClientFrame::decode(&frame, &rooms.settings.messages) {
        Ok(ClientFrame::Join(join)) if join.schema_version == DOC_SCHEMA_VERSION => Ok(join),
        Ok(ClientFrame::Join(_)) => Err(End::Closed(CloseReason::OtherSchema)),
        Ok(ClientFrame::Update(_) | ClientFrame::Rescue(_) | ClientFrame::Awareness(_)) => {
            Err(End::Closed(CloseReason::Invalid))
        }
        Err(error) => Err(End::Closed(error.close_reason())),
    }
}

/// The next frame of the page. Each is one binary message, and any message shows that the client is there, a pong
/// as well. After `silence` it is gone.
async fn next_frame(
    stream: &mut (impl futures_util::Stream<Item = Result<Message, Error>> + Unpin),
    silence: Duration,
) -> Result<Bytes, End> {
    loop {
        let Ok(message) = timeout(silence, stream.next()).await else {
            return Err(End::Left);
        };
        match message {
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
    cursors: Buckets<()>,
}

impl<'t, 's> Reader<'t, 's> {
    pub(super) fn new(table: &'t Table<'t>, stream: Stream<'s>, signs: Signs) -> Self {
        Self {
            table,
            stream,
            signs,
            cursors: Buckets::new(CURSORS),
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
        let visit = self.table.visit;
        // An account that is far ahead of the saves is slowed down here. It answers no pings meanwhile,
        // and that is not held against it.
        self.signs.may_read().await;
        let frame = next_frame(&mut self.stream, visit.rooms.pace.open.silence).await?;
        if self.table.told().is_none() {
            // Nobody sends anything before `ready`.
            return Err(End::Closed(CloseReason::Invalid));
        }
        if is_cursor(&frame) {
            while let Err(wait) = self.cursors.take(&(), now()) {
                tokio::time::sleep(wait).await;
            }
        }
        let taken = visit.rooms.take_in(visit.payer(), frame).await?;
        // Whatever comes in after a right was taken away is not taken, not even while nobody has looked yet what
        // became of this person. So it waits here, and tells the room what they may do now.
        visit.watch.certain().await;
        let letter = ToRoom::Frame {
            peer: visit.peer,
            level: visit.watch.level(),
            taken,
        };
        // This waits while the room has too much to do.
        Ok(self.table.seat.send(letter).await?)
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
    /// They are here before the room has anything to say, so they go first.
    parts: mpsc::Receiver<Part>,
    /// If others need the memory of what this client has not read, it is cut off.
    cut: &'t CancellationToken,
}

impl<'t, 's> Writer<'t, 's> {
    pub(super) fn new(
        table: &'t Table<'t>,
        sink: Sink<'s>,
        mail: Mail,
        parts: mpsc::Receiver<Part>,
        cut: &'t CancellationToken,
    ) -> Self {
        Self {
            table,
            sink,
            mail,
            parts,
            cut,
        }
    }

    pub(super) async fn run(mut self) -> End {
        match self.write_all().await {
            Ok(why) => End::Closed(why),
            Err(end) => end,
        }
    }

    async fn write_all(&mut self) -> Result<CloseReason, End> {
        let mut pings = interval(self.table.visit.rooms.pace.open.ping);
        pings.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                biased;
                _ = pings.tick() => self.send(Message::Ping(Bytes::new())).await?,
                Some((part, load)) = self.parts.recv() => {
                    self.pass(part).await?;
                    drop(load);
                }
                outgoing = self.mail.next() => match outgoing {
                    Some(Outgoing::Frame(frame, waits)) => {
                        self.pass(frame).await?;
                        drop(waits);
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
        let (visit, bytes) = (self.table.visit, frame.len());
        let slow = &visit.rooms.pools.slow;
        let _reading = slow.reads(visit.peer.0, visit.payer(), bytes, self.cut);
        let limit = visit.rooms.pace.for_reading(bytes);
        let written = timeout(limit, self.write(frame)).await;
        written.unwrap_or(Err(End::Closed(CloseReason::Busy)))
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

/// Says why, and ends the connection in order. `stopping` is ready when the server stops.
pub(super) async fn close(
    socket: PageSocket,
    why: CloseReason,
    stopping: impl Future<Output = ()>,
) {
    let frame = CloseFrame {
        code: why.code().into(),
        reason: reason(why).into(),
    };
    last_word(say_why(socket, Some(frame)), GOODBYE, stopping).await;
}

/// For whoever reads it in the tools of a browser. The code is what counts.
fn reason(why: CloseReason) -> &'static str {
    match why {
        CloseReason::Stopping => "the server stops",
        CloseReason::Restarting => "connect again",
        CloseReason::Busy => "too much at once",
        CloseReason::TooMuchOpen => "too much is open",
        CloseReason::Invalid => "this was not expected",
        CloseReason::SignedOut => "signed out",
        CloseReason::Forbidden => "the page cannot be opened any more",
        CloseReason::Gone => "the page is gone",
        CloseReason::ClientIdTaken => "the client id is taken",
        CloseReason::Unreadable => "the page is damaged",
        CloseReason::StartedOver => "the page has a new document",
        CloseReason::TooLarge => "too large",
        CloseReason::TooLargeHere => "the page is too large for this server",
        CloseReason::OtherSchema => "another version of the document",
    }
}

#[cfg(test)]
#[path = "wire_tests.rs"]
mod tests;
