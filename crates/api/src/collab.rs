//! What the server says on the socket of a page. Everything else there is binary: `zettel-collab`
//! has the frames.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{AccessLevel, DisplayName, UserId};

/// One **stored** state of the body of a page: its generation, the number of its last log entry,
/// and which start of the server wrote that entry. 48 hex digits in JSON, and the same 24 bytes in
/// the frames of the page's socket.
///
/// The start of the server is part of it because an entry number can come up twice after a backup
/// was restored. So two points are equal or they are not: there is no order, and comparing the
/// numbers alone says nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(try_from = "String", into = "String")]
#[schema(value_type = String, min_length = 48, max_length = 48, pattern = "^[0-9a-f]{48}$")]
#[ts(as = "<Self as crate::newtypes::Branded>::Brand")]
pub struct BodyPoint([u8; Self::BYTES]);

impl BodyPoint {
    /// How long it is in a frame.
    pub const BYTES: usize = 24;

    /// Both numbers are written with the high byte first.
    #[must_use]
    pub fn new(generation: u32, seq: u32, writer: Uuid) -> Self {
        let mut bytes = [0; Self::BYTES];
        bytes[..4].copy_from_slice(&generation.to_be_bytes());
        bytes[4..8].copy_from_slice(&seq.to_be_bytes());
        bytes[8..].copy_from_slice(writer.as_bytes());
        Self(bytes)
    }

    /// The generation, the number of the entry, and who wrote it.
    #[must_use]
    pub fn parts(self) -> (u32, u32, Uuid) {
        let [g0, g1, g2, g3, s0, s1, s2, s3, writer @ ..] = self.0;
        (
            u32::from_be_bytes([g0, g1, g2, g3]),
            u32::from_be_bytes([s0, s1, s2, s3]),
            Uuid::from_bytes(writer),
        )
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8; Self::BYTES] {
        &self.0
    }
}

impl From<[u8; Self::BYTES]> for BodyPoint {
    fn from(bytes: [u8; Self::BYTES]) -> Self {
        Self(bytes)
    }
}

/// The string is not 48 lower-case hex digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("this is not a version of a page")]
pub struct BodyPointError;

impl TryFrom<String> for BodyPoint {
    type Error = BodyPointError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let mut bytes = [0; Self::BYTES];
        let is_lower_case = !text.bytes().any(|byte| byte.is_ascii_uppercase());
        match hex::decode_to_slice(&text, &mut bytes) {
            Ok(()) if is_lower_case => Ok(Self(bytes)),
            Ok(()) | Err(_) => Err(BodyPointError),
        }
    }
}

impl From<BodyPoint> for String {
    fn from(point: BodyPoint) -> Self {
        hex::encode(point.0)
    }
}

crate::newtypes::branded!(BodyPoint);

/// What the server says about the page and about this socket's edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PageServerMessage {
    /// Caught up: the text may be edited from now on.
    Ready { level: AccessLevel },
    /// What this person may do has changed.
    Level { level: AccessLevel },
    /// This socket takes no update from number `first` on. The ones before it are not affected.
    Refused { first: u32, reason: EditRefusal },
    /// Whether edits can be stored at the moment.
    Storage { state: StorageState },
}

/// Why an update was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum EditRefusal {
    /// The person may read the page and not edit it, or the page takes nobody new.
    NotAllowed,
    UpdateTooLarge,
    /// The document has no room for it.
    DocumentFull,
    /// No editor of ours sends this.
    Invalid,
    /// The account did something too often and has to wait.
    Paused,
}

/// Whether the server can store edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum StorageState {
    Ok,
    /// Edits wait for the database. Nothing is lost while the page stays open.
    Degraded,
}

/// Somebody who has the page open: what the server puts into `user` of an awareness state. The rest
/// of the state is `cursor`, as the editor writes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PresentPerson {
    pub user_id: UserId,
    pub name: DisplayName,
    /// 1 to 8, the same for a person everywhere.
    pub color: u8,
}

impl PresentPerson {
    #[must_use]
    pub fn new(user_id: UserId, name: DisplayName) -> Self {
        let [.., last] = user_id.0.into_bytes();
        let color = last % 8 + 1;
        Self {
            user_id,
            name,
            color,
        }
    }
}

#[cfg(test)]
mod tests {
    use ts_rs::Config;

    use super::*;

    const HEX: &str = "000000010000002a0190b2f07c3a7e4b9a510242ac120002";

    fn point() -> BodyPoint {
        let writer = Uuid::parse_str("0190b2f0-7c3a-7e4b-9a51-0242ac120002").unwrap();
        BodyPoint::new(1, 42, writer)
    }

    #[test]
    fn a_point_has_the_same_bytes_in_json_and_in_frames() {
        let json = serde_json::to_value(point()).unwrap();
        assert_eq!(json, HEX);
        assert_eq!(serde_json::from_value::<BodyPoint>(json).unwrap(), point());
        assert_eq!(hex::encode(point().as_bytes()), HEX);
        assert_eq!(BodyPoint::from(*point().as_bytes()), point());
        let (generation, seq, writer) = point().parts();
        assert_eq!(BodyPoint::new(generation, seq, writer), point());
        assert_eq!((generation, seq), (1, 42));
    }

    #[test]
    fn a_point_has_exactly_one_form() {
        for bad in [
            "",
            "00",
            &HEX[2..],
            &format!("{HEX}00"),
            &HEX.to_uppercase(),
        ] {
            assert_eq!(BodyPoint::try_from(bad.to_owned()), Err(BodyPointError));
        }
        assert_eq!(
            BodyPoint::decl(&Config::new()),
            r#"type BodyPoint = { "__brand": "BodyPoint" } & string;"#
        );
    }

    #[test]
    fn a_message_names_its_type_next_to_its_data() {
        let refused = PageServerMessage::Refused {
            first: 3,
            reason: EditRefusal::NotAllowed,
        };
        assert_eq!(
            serde_json::to_value(refused).unwrap(),
            serde_json::json!({ "type": "refused", "first": 3, "reason": "not_allowed" })
        );
    }

    #[test]
    fn a_person_has_the_same_colour_everywhere() {
        let name = DisplayName::try_from("Ana".to_owned()).unwrap();
        for (last, color) in [(0, 1), (7, 8), (8, 1), (255, 8)] {
            let id = UserId(Uuid::from_u128(last));
            assert_eq!(PresentPerson::new(id, name.clone()).color, color);
        }
    }
}
