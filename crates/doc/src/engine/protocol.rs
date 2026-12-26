//! The messages on the socket of a page: an update and awareness as y-websocket writes them, and
//! others for the caller.
//!
//! The sync steps of y-websocket are refused. They bring merged differences, which no longer tell
//! what each author deleted.

use thiserror::Error;

use super::awareness::AwarenessUpdate;
use super::lib0::{Reader, WireError, write_buffer, write_uint};
use super::limits::MessageLimits;

/// One message on the socket, which is always a whole frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message<'a> {
    /// An update, exactly as its author made it.
    Update(&'a [u8]),
    Awareness(AwarenessUpdate),
    /// A message of another type, such as our own. `body` is everything after the type.
    Other {
        kind: u64,
        body: &'a [u8],
    },
}

/// What of a message has a limit of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessagePart {
    /// The update in a [`Message::Update`].
    Update,
    /// The states in a [`Message::Awareness`].
    Awareness,
    /// The body of a [`Message::Other`].
    Other,
}

/// Why a frame is not a message.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MessageError {
    #[error("the message has too much in it ({what:?}): {bytes} bytes, {max} are allowed")]
    TooLarge {
        what: MessagePart,
        bytes: usize,
        max: usize,
    },
    #[error("the message is not valid: {0}")]
    Malformed(#[from] WireError),
}

mod kind {
    pub(super) const SYNC: u64 = 0;
    pub(super) const AWARENESS: u64 = 1;

    /// The only message of the kind `SYNC` that there is.
    pub(super) const UPDATE: u64 = 2;
}

impl<'a> Message<'a> {
    /// Decodes a frame. An update is not looked into: that is for the engine to judge.
    ///
    /// # Errors
    ///
    /// When it is too large for its type, is not valid, or goes on after its end.
    pub fn decode(frame: &'a [u8], limits: &MessageLimits) -> Result<Self, MessageError> {
        let mut reader = Reader::new(frame);
        let kind = reader.uint()?;
        let message = match kind {
            kind::SYNC => update(&mut reader, limits)?,
            kind::AWARENESS => {
                let bytes = within(
                    MessagePart::Awareness,
                    reader.buffer()?,
                    limits.awareness_bytes,
                )?;
                Self::Awareness(AwarenessUpdate::decode(bytes)?)
            }
            kind => {
                let body = within(MessagePart::Other, reader.rest(), limits.other_bytes)?;
                return Ok(Self::Other { kind, body });
            }
        };
        reader.finish()?;
        Ok(message)
    }

    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        match self {
            Self::Update(update) => {
                write_uint(&mut out, kind::SYNC);
                write_uint(&mut out, kind::UPDATE);
                write_buffer(&mut out, update);
            }
            Self::Awareness(update) => {
                write_uint(&mut out, kind::AWARENESS);
                write_buffer(&mut out, &update.encode());
            }
            Self::Other { kind, body } => {
                write_uint(&mut out, *kind);
                out.extend_from_slice(body);
            }
        }
        out
    }
}

fn update<'a>(
    reader: &mut Reader<'a>,
    limits: &MessageLimits,
) -> Result<Message<'a>, MessageError> {
    let tag = reader.uint()?;
    if tag != kind::UPDATE {
        let what = "sync message";
        return Err(WireError::UnknownTag { what, tag }.into());
    }
    let bytes = within(MessagePart::Update, reader.buffer()?, limits.update_bytes)?;
    Ok(Message::Update(bytes))
}

fn within(what: MessagePart, bytes: &[u8], max: usize) -> Result<&[u8], MessageError> {
    if bytes.len() <= max {
        Ok(bytes)
    } else {
        let bytes = bytes.len();
        Err(MessageError::TooLarge { what, bytes, max })
    }
}
