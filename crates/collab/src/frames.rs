//! The frames on the socket of a page. Each is one binary WebSocket message.
//!
//! `tests/frames.json` fixes their bytes, for this codec and for the browser's.

use std::ops::Range;

use bytes::Bytes;
use thiserror::Error;
use zettel_api::{BodyPoint, PageServerMessage};
use zettel_doc::engine::lib0::{Reader, write_buffer, write_uint};
use zettel_doc::engine::{
    AwarenessUpdate, ClientId, MAX_SAFE_INTEGER, Message, MessageError, MessageLimits, MessagePart,
    WireError,
};

use crate::catch_up::History;
use crate::close::CloseReason;
use crate::update::{Difference, OriginalUpdate, StateVector, StoredUpdate};

mod kind {
    pub(super) const LOG: u64 = 0x64;
    pub(super) const MESSAGE: u64 = 0x65;
    pub(super) const JOIN: u64 = 0x66;
    pub(super) const DOCUMENT: u64 = 0x67;
    pub(super) const RESCUE: u64 = 0x68;
}

/// Whether a frame says where somebody is on the page, by its first byte. Whether it can be read is another
/// question.
#[must_use]
pub fn is_cursor(frame: &[u8]) -> bool {
    /// As y-protocols numbers its messages.
    const AWARENESS: u8 = 1;
    frame.first() == Some(&AWARENESS)
}

/// Whether a frame has the document for a client, by its first byte.
#[must_use]
pub fn is_document(frame: &[u8]) -> bool {
    frame
        .first()
        .is_some_and(|first| u64::from(*first) == kind::DOCUMENT)
}

/// The first frame of a browser, sent once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Join {
    pub schema_version: u32,
    /// The id it writes under.
    pub client: ClientId,
    /// The last one it got, if it has been here before.
    pub point: Option<BodyPoint>,
    pub state_vector: StateVector,
}

/// "My next update puts back these characters of mine." They died with a block that somebody else
/// deleted, and have new clocks where they are now, so nothing in the update itself says what it
/// replaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rescue(Vec<Range<u64>>);

impl Rescue {
    /// How many ranges one frame may have.
    pub const MAX_RANGES: usize = 1_024;
    /// How many characters it may name: no update brings more.
    pub const MAX_CHARACTERS: u64 = 8 << 20;

    /// The clocks of the sender's own client, as they were when the text was typed.
    ///
    /// # Errors
    ///
    /// When there are none, too many, or some that no document can have.
    pub fn new(clocks: Vec<Range<u64>>) -> Result<Self, FrameError> {
        if clocks.is_empty() || clocks.len() > Self::MAX_RANGES {
            return Err(FrameError::Rescue("the number of ranges"));
        }
        let is_wrong = |range: &Range<u64>| range.is_empty() || range.end > MAX_SAFE_INTEGER;
        if clocks.iter().any(is_wrong) {
            return Err(FrameError::Rescue("a range"));
        }
        let characters = clocks.iter().map(|range| range.end - range.start);
        if characters.fold(0, u64::saturating_add) > Self::MAX_CHARACTERS {
            return Err(FrameError::Rescue("the number of characters"));
        }
        Ok(Self(clocks))
    }

    /// The memory that it takes.
    pub(crate) fn bytes(&self) -> usize {
        self.0.capacity() * size_of::<Range<u64>>()
    }

    /// By where they begin. Each is still a range of its own, whether it touches others or not. A clock is
    /// named once: what a range names that one before it has named, it does not name.
    pub(crate) fn sorted(&self) -> Vec<Range<u64>> {
        let mut clocks = self.0.clone();
        clocks.sort_unstable_by_key(|range| range.start);
        let mut named_before = 0;
        clocks.retain_mut(|range| {
            range.start = range.start.max(named_before);
            named_before = named_before.max(range.end);
            !range.is_empty()
        });
        clocks
    }
}

/// What a browser sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientFrame {
    /// Comes directly before the update that it is about.
    Rescue(Rescue),
    Join(Join),
    Update(OriginalUpdate),
    Awareness(AwarenessUpdate),
}

/// Entries of the log, which are stored, and what that means for the updates of this socket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogFrame {
    /// Up to where the client is now.
    pub through: BodyPoint,
    /// This many updates of this socket are stored, counted from its first.
    pub received: u32,
    pub entries: Vec<StoredUpdate>,
}

/// The document, for a client whose place in the log is not known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentFrame {
    pub history: History,
    pub through: BodyPoint,
    /// Of the server's document.
    pub state_vector: StateVector,
    pub update: Difference,
}

/// What the server sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerFrame {
    Awareness(AwarenessUpdate),
    Log(LogFrame),
    Document(DocumentFrame),
    Message(PageServerMessage),
}

/// Why bytes are not a frame.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FrameError {
    #[error("the update is too large: {0}")]
    UpdateTooLarge(MessageError),
    #[error(transparent)]
    Message(MessageError),
    #[error("the frame is not valid: {0}")]
    Malformed(#[from] WireError),
    #[error("nobody sends a frame of type {0:#x} in this direction")]
    UnknownType(u64),
    #[error("a point has 24 bytes, not {0}")]
    Point(usize),
    #[error("{0} is too large")]
    Number(&'static str),
    #[error("{0} in what an update puts back is not possible")]
    Rescue(&'static str),
    #[error("{0} is not a history")]
    History(u64),
    #[error("the message is not the JSON it must be: {0}")]
    Json(String),
}

impl FrameError {
    #[must_use]
    pub fn close_reason(&self) -> CloseReason {
        match self {
            Self::UpdateTooLarge(_) => CloseReason::TooLarge,
            Self::Message(_)
            | Self::Malformed(_)
            | Self::UnknownType(_)
            | Self::Point(_)
            | Self::Number(_)
            | Self::Rescue(_)
            | Self::History(_)
            | Self::Json(_) => CloseReason::Invalid,
        }
    }
}

impl ClientFrame {
    /// # Errors
    ///
    /// When it is not exactly one frame that a browser may send, or larger than allowed.
    pub fn decode(frame: &Bytes, limits: &MessageLimits) -> Result<Self, FrameError> {
        match Message::decode(frame, limits)? {
            Message::Update(update) => {
                let update = OriginalUpdate::new(frame.slice_ref(update));
                Ok(Self::Update(update))
            }
            Message::Awareness(update) => Ok(Self::Awareness(update)),
            Message::Other {
                kind: kind::JOIN,
                body,
            } => decode_join(frame, body).map(Self::Join),
            Message::Other {
                kind: kind::RESCUE,
                body,
            } => decode_rescue(body).map(Self::Rescue),
            Message::Other { kind, .. } => Err(FrameError::UnknownType(kind)),
        }
    }

    #[must_use]
    pub fn encode(&self) -> Bytes {
        match self {
            Self::Join(join) => encode_join(join),
            Self::Rescue(rescue) => encode_rescue(rescue),
            Self::Update(update) => Message::Update(update.as_bytes()).encode().into(),
            Self::Awareness(update) => encode_awareness(update),
        }
    }
}

impl ServerFrame {
    /// The browser's half, for clients written in Rust.
    ///
    /// # Errors
    ///
    /// When it is not exactly one frame that a server sends.
    pub fn decode(frame: &Bytes) -> Result<Self, FrameError> {
        let mut reader = Reader::new(frame);
        match reader.uint()? {
            kind::LOG => decode_log(frame, reader).map(Self::Log),
            kind::DOCUMENT => decode_document(frame, reader).map(Self::Document),
            kind::MESSAGE => serde_json::from_slice(reader.rest())
                .map(Self::Message)
                .map_err(|error| FrameError::Json(error.to_string())),
            other => match Message::decode(frame, &MessageLimits::default())? {
                Message::Awareness(update) => Ok(Self::Awareness(update)),
                Message::Update(_) | Message::Other { .. } => Err(FrameError::UnknownType(other)),
            },
        }
    }

    #[must_use]
    pub fn encode(&self) -> Bytes {
        match self {
            Self::Awareness(update) => encode_awareness(update),
            Self::Log(log) => encode_log(log),
            Self::Document(document) => encode_document(document),
            Self::Message(message) => encode_message(*message),
        }
    }
}

impl From<MessageError> for FrameError {
    fn from(error: MessageError) -> Self {
        match error {
            MessageError::TooLarge {
                what: MessagePart::Update,
                ..
            } => Self::UpdateTooLarge(error),
            MessageError::TooLarge {
                what: MessagePart::Awareness | MessagePart::Other,
                ..
            }
            | MessageError::Malformed(_) => Self::Message(error),
        }
    }
}

fn decode_join(frame: &Bytes, body: &[u8]) -> Result<Join, FrameError> {
    let mut reader = Reader::new(body);
    let schema_version = u32_from(reader.uint()?, "the schema version")?;
    // The ids of Yjs have 32 bits, and so has the column they are stored in.
    let client = u32_from(reader.uint()?, "the client id")?;
    let client = ClientId::new(client.into()).ok_or(WireError::NumberTooLarge)?;
    let point = match reader.buffer()? {
        [] => None,
        bytes => Some(point_from(bytes)?),
    };
    let state_vector = StateVector::new(frame.slice_ref(reader.buffer()?));
    reader.finish()?;
    Ok(Join {
        schema_version,
        client,
        point,
        state_vector,
    })
}

fn encode_join(join: &Join) -> Bytes {
    let mut out = Vec::new();
    write_uint(&mut out, kind::JOIN);
    write_uint(&mut out, join.schema_version.into());
    write_uint(&mut out, join.client.get());
    let point = join.point.as_ref().map(BodyPoint::as_bytes);
    write_buffer(&mut out, point.map_or(&[], <[u8; 24]>::as_slice));
    write_buffer(&mut out, join.state_vector.as_bytes());
    out.into()
}

fn decode_rescue(body: &[u8]) -> Result<Rescue, FrameError> {
    let mut reader = Reader::new(body);
    let mut clocks = Vec::new();
    // One more than allowed is enough to know.
    while !reader.is_empty() && clocks.len() <= Rescue::MAX_RANGES {
        let start = reader.uint()?;
        clocks.push(start..start + reader.uint()?);
    }
    Rescue::new(clocks)
}

fn encode_rescue(rescue: &Rescue) -> Bytes {
    let mut out = Vec::new();
    write_uint(&mut out, kind::RESCUE);
    for range in &rescue.0 {
        write_uint(&mut out, range.start);
        write_uint(&mut out, range.end - range.start);
    }
    out.into()
}

fn decode_log(frame: &Bytes, mut reader: Reader<'_>) -> Result<LogFrame, FrameError> {
    let through = point_from(reader.buffer()?)?;
    let received = u32_from(reader.uint()?, "the number of updates")?;
    let mut entries = Vec::new();
    while !reader.is_empty() {
        let entry = frame.slice_ref(reader.buffer()?);
        entries.push(StoredUpdate::from_log(entry));
    }
    Ok(LogFrame {
        through,
        received,
        entries,
    })
}

fn encode_log(log: &LogFrame) -> Bytes {
    let entries = log.entries.iter().map(StoredUpdate::as_bytes);
    let bytes: usize = entries.clone().map(|entry| entry.len() + 10).sum();
    let mut out = Vec::with_capacity(bytes + 40);
    write_uint(&mut out, kind::LOG);
    write_buffer(&mut out, log.through.as_bytes());
    write_uint(&mut out, log.received.into());
    for entry in entries {
        write_buffer(&mut out, entry);
    }
    out.into()
}

fn decode_document(frame: &Bytes, mut reader: Reader<'_>) -> Result<DocumentFrame, FrameError> {
    let code = reader.uint()?;
    let history = History::from_code(code).ok_or(FrameError::History(code))?;
    let through = point_from(reader.buffer()?)?;
    let state_vector = StateVector::new(frame.slice_ref(reader.buffer()?));
    let update = Difference::new(frame.slice_ref(reader.buffer()?));
    reader.finish()?;
    Ok(DocumentFrame {
        history,
        through,
        state_vector,
        update,
    })
}

fn encode_document(document: &DocumentFrame) -> Bytes {
    let state_vector = document.state_vector.as_bytes();
    let update = document.update.as_bytes();
    let mut out = Vec::with_capacity(state_vector.len() + update.len() + 50);
    write_uint(&mut out, kind::DOCUMENT);
    write_uint(&mut out, document.history.code());
    write_buffer(&mut out, document.through.as_bytes());
    write_buffer(&mut out, state_vector);
    write_buffer(&mut out, update);
    out.into()
}

fn encode_message(message: PageServerMessage) -> Bytes {
    let mut out = Vec::new();
    write_uint(&mut out, kind::MESSAGE);
    // `Display` of a JSON value cannot fail, and this enum always is one.
    let json = serde_json::to_value(message).unwrap_or_default();
    out.extend_from_slice(json.to_string().as_bytes());
    out.into()
}

fn encode_awareness(update: &AwarenessUpdate) -> Bytes {
    Message::Awareness(update.clone()).encode().into()
}

fn point_from(bytes: &[u8]) -> Result<BodyPoint, FrameError> {
    let exact: Result<[u8; BodyPoint::BYTES], _> = bytes.try_into();
    exact.map_or(
        Err(FrameError::Point(bytes.len())),
        |bytes| Ok(bytes.into()),
    )
}

fn u32_from(number: u64, what: &'static str) -> Result<u32, FrameError> {
    u32::try_from(number).map_or(Err(FrameError::Number(what)), Ok)
}
