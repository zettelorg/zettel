//! The messages of y-websocket.

use thiserror::Error;

use super::awareness::AwarenessUpdate;
use super::limits::MessageLimits;
use super::wire::{Reader, WireError, write_buffer, write_uint};

/// One message on the socket, which is always a whole frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message<'a> {
    /// "This is how far I have come": a state vector. The answer is a step 2.
    SyncStep1(&'a [u8]),
    /// The update that brings the other side up to date.
    SyncStep2(&'a [u8]),
    /// An update that was just made.
    Update(&'a [u8]),
    Awareness(AwarenessUpdate),
    /// The request for everyone's awareness.
    AwarenessQuery,
    /// A message of another type, such as our own. `body` is everything after the type.
    Other {
        kind: u64,
        body: &'a [u8],
    },
}

/// Why a frame is not a message.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MessageError {
    #[error("the {what} has {bytes} bytes, {max} are allowed")]
    TooLarge {
        what: &'static str,
        bytes: usize,
        max: usize,
    },
    #[error("the message is not valid: {0}")]
    Malformed(#[from] WireError),
}

mod kind {
    pub(super) const SYNC: u64 = 0;
    pub(super) const AWARENESS: u64 = 1;
    pub(super) const AWARENESS_QUERY: u64 = 3;

    pub(super) const STEP_1: u64 = 0;
    pub(super) const STEP_2: u64 = 1;
    pub(super) const UPDATE: u64 = 2;
}

impl<'a> Message<'a> {
    /// Decodes a frame. What it carries is not looked into, except for awareness: updates and state
    /// vectors are for the engine to judge.
    ///
    /// # Errors
    ///
    /// When it is too large for its type, is not valid, or goes on after its end.
    pub fn decode(frame: &'a [u8], limits: &MessageLimits) -> Result<Self, MessageError> {
        let mut reader = Reader::new(frame);
        let kind = reader.uint()?;
        let message = match kind {
            kind::SYNC => sync(&mut reader, limits)?,
            kind::AWARENESS => {
                let bytes = within("awareness", reader.buffer()?, limits.awareness_bytes)?;
                Self::Awareness(AwarenessUpdate::decode(bytes)?)
            }
            kind::AWARENESS_QUERY => Self::AwarenessQuery,
            kind => {
                let body = within("message", reader.rest(), limits.other_bytes)?;
                return Ok(Self::Other { kind, body });
            }
        };
        reader.finish()?;
        Ok(message)
    }

    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::SyncStep1(state_vector) => sync_frame(kind::STEP_1, state_vector),
            Self::SyncStep2(update) => sync_frame(kind::STEP_2, update),
            Self::Update(update) => sync_frame(kind::UPDATE, update),
            Self::Awareness(update) => {
                let mut out = Vec::new();
                write_uint(&mut out, kind::AWARENESS);
                write_buffer(&mut out, &update.encode());
                out
            }
            Self::AwarenessQuery => {
                let mut out = Vec::new();
                write_uint(&mut out, kind::AWARENESS_QUERY);
                out
            }
            Self::Other { kind, body } => {
                let mut out = Vec::new();
                write_uint(&mut out, *kind);
                out.extend_from_slice(body);
                out
            }
        }
    }
}

fn sync<'a>(reader: &mut Reader<'a>, limits: &MessageLimits) -> Result<Message<'a>, MessageError> {
    let step = reader.uint()?;
    let payload = reader.buffer()?;
    match step {
        kind::STEP_1 => {
            let max = limits.state_vector_bytes;
            Ok(Message::SyncStep1(within("state vector", payload, max)?))
        }
        kind::STEP_2 => {
            let max = limits.update_bytes;
            Ok(Message::SyncStep2(within("update", payload, max)?))
        }
        kind::UPDATE => {
            let max = limits.update_bytes;
            Ok(Message::Update(within("update", payload, max)?))
        }
        tag => Err(WireError::UnknownTag {
            what: "sync message",
            tag,
        }
        .into()),
    }
}

fn within<'a>(what: &'static str, bytes: &'a [u8], max: usize) -> Result<&'a [u8], MessageError> {
    if bytes.len() <= max {
        Ok(bytes)
    } else {
        let bytes = bytes.len();
        Err(MessageError::TooLarge { what, bytes, max })
    }
}

fn sync_frame(step: u64, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 16);
    write_uint(&mut out, kind::SYNC);
    write_uint(&mut out, step);
    write_buffer(&mut out, payload);
    out
}
