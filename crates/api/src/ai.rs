//! The assistant: which providers of language models the server may use, and who has allowed what.
//!
//! No answer has the key of a connection in it, or the way it is stored.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::body::decided;
use crate::newtypes::{is_forbidden, is_invisible, redacted_debug, wire_name};
use crate::text::wire_text;
use crate::words::words;
use crate::{AiConnectionId, Timestamp, WorkspaceId, WorkspaceName};

wire_name! {
    /// What the admins of the server call a connection to a provider: a single line.
    AiConnectionName, "connection name", max = 100
}
wire_name! {
    /// A model, as its provider calls it.
    AiModelName, "model", max = 200
}
wire_name! {
    /// What a provider says about a refusal, for a screen: a single line. Nobody knows what a provider writes, so
    /// only [`AiSaid::nearest`] makes one.
    AiSaid, "words of a provider", max = 300
}

impl AiSaid {
    /// The words of a provider on one line and cut, with every character written out as `‹U+202E›` that shows
    /// nothing or that turns the text beside it around. `None` if nothing is left to read.
    #[must_use]
    pub fn nearest(raw: &str) -> Option<Self> {
        let mut shown = String::new();
        for c in raw.chars() {
            if c.is_whitespace() || c.is_control() {
                shown.push(' ');
            } else if is_forbidden(c) || is_invisible(c) {
                shown.push_str(&format!("‹U+{:04X}›", u32::from(c)));
            } else {
                shown.push(c);
            }
        }
        let line = shown.split_whitespace().collect::<Vec<_>>().join(" ");
        let cut: String = line.chars().take(Self::MAX_CHARS).collect();
        Self::try_from(cut.trim_end().to_owned()).ok()
    }
}

wire_text! {
    /// Where a provider is: `https://api.example.org/v1`. White space around it is removed.
    #[derive(Debug)]
    AiAddress {
        what: "address",
        rule: "ASCII characters without spaces",
        format: "provider-address",
        chars: 1..=500,
        normalize: |raw| raw.trim().to_owned(),
        accept: is_visible_ascii,
        read: as_str,
        typescript: (type = "string"),
    }
}

wire_text! {
    /// What proves to a provider who pays. It goes to the server once and never comes back.
    AiKey {
        what: "key",
        rule: "ASCII characters without spaces",
        format: "password",
        chars: 1..=500,
        normalize: |raw| raw.trim().to_owned(),
        accept: is_visible_ascii,
        read: expose,
        typescript: (type = "string"),
    }
}
redacted_debug!(AiKey);

fn is_visible_ascii(text: &str) -> bool {
    text.bytes().all(|byte| byte.is_ascii_graphic())
}

/// How a provider is spoken to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum AiProvider {
    /// The Claude API.
    Claude,
    /// Chat completions as `OpenAI` has them, which most others understand as well.
    Compatible,
}

words! {
    AiProvider { Claude = "claude", Compatible = "compatible" }
}

/// Whose machine answers, as far as the address tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum AiPlace {
    /// Somebody else's.
    Outside,
    /// One in the network of the server. What runs there may still pass everything on.
    OwnNetwork,
}

/// Where the text goes: what a person agrees to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiDestination {
    /// The beginning of the address, without what comes after the name and the port.
    pub origin: AiAddress,
    pub place: AiPlace,
}

/// Whether a model can look things up, which it has to for a question about pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum AiTools {
    Yes,
    No,
    /// Nobody has tried it.
    Unknown,
}

words! {
    AiTools { Yes = "yes", No = "no", Unknown = "unknown" }
}

/// A model, with what is known of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiModel {
    pub name: AiModelName,
    pub tools: AiTools,
    /// How much it reads at once, in tokens. `null` if the provider does not say it.
    pub context_tokens: Option<u32>,
}

/// Which workspaces may choose a connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "to", rename_all = "snake_case")]
pub enum AiReach {
    /// Every workspace that an admin of the server made, also one that comes later. A workspace that somebody
    /// else made is none of them, whatever its maker becomes afterwards: it is chosen by name or has no connection.
    MadeByAdmins,
    /// These, whoever made them.
    Chosen { workspace_ids: Vec<WorkspaceId> },
}

/// The key of a connection, as much of it as anybody gets to see.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AiKeyState {
    None,
    Set {
        /// The end of the key. `null` for a short one, of which that would say too much.
        last_four: Option<String>,
    },
    /// The server cannot open it, because its secret key is another one by now, or is missing. The key has to
    /// be entered again.
    Unreadable,
}

/// What happens to the key when a connection is saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum AiKeyChange {
    /// Not possible for a new connection, or if the beginning of the address becomes another one: the key was
    /// entered for that one.
    Keep,
    None,
    Set {
        key: AiKey,
    },
}

/// A connection as an admin of the server enters it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiConnectionInput {
    pub name: AiConnectionName,
    pub provider: AiProvider,
    /// May be in the network of the server, which is why nobody else enters one.
    pub address: AiAddress,
    pub key: AiKeyChange,
    /// Those that workspaces may choose from, up to 50. A workspace whose model is not among them any more has
    /// no assistant until its admins choose again.
    pub models: Vec<AiModelName>,
    pub reach: AiReach,
    /// How much one person may use in a day, in tokens. At least 1.
    pub person_daily_tokens: u32,
    /// How much one workspace may use in a day, in tokens. At least 1.
    pub workspace_daily_tokens: u32,
}

/// A connection to a provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiConnection {
    pub id: AiConnectionId,
    pub name: AiConnectionName,
    pub provider: AiProvider,
    pub address: AiAddress,
    pub destination: AiDestination,
    pub key: AiKeyState,
    pub models: Vec<AiModel>,
    pub reach: AiReach,
    pub person_daily_tokens: u32,
    pub workspace_daily_tokens: u32,
    pub check: AiCheck,
}

/// Whether a connection works. The server forgets it when it starts anew, and when the connection is changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AiCheck {
    Never,
    Running,
    Done {
        at: Timestamp,
        list: AiModelList,
        /// `null` if no model was tried.
        model: Option<AiModelCheck>,
    },
}

/// Whether the provider says which models it has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum AiModelList {
    Listed { models: Vec<AiModel> },
    Failed { failure: AiFailure },
}

/// What one model did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiModelCheck {
    pub model: AiModelName,
    pub result: AiModelResult,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum AiModelResult {
    Answered {
        tools: AiTools,
        long_text: AiLongText,
    },
    Failed {
        failure: AiFailure,
    },
}

/// What a model made of a text of some 6,000 tokens. Some programs for models at home cut what is longer than
/// 4,096 and do not say so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum AiLongText {
    Kept,
    /// The beginning was gone.
    Forgotten,
    /// The provider says how much it reads.
    NotTried,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiFailure {
    pub why: AiTrouble,
    /// In the words of the provider.
    pub said: Option<AiSaid>,
}

/// Why a provider did not do what it was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum AiTrouble {
    /// Nothing answers there, or not in time.
    NotReached,
    /// The name leads to an address where no provider can be.
    AddressNotAllowed,
    /// The address is one of the network of the server, and its name leads to an address that is not of it.
    LeadsOutside,
    KeyRefused,
    /// The account at the provider has nothing left.
    NoCredit,
    /// Too many ask at the moment.
    Busy,
    /// The provider does not know the model, or the address has a part too much or too little.
    ModelUnknown,
    /// Something answers, but not like a provider.
    BadAnswer,
    /// The provider refuses for a reason of its own.
    Refused,
}

/// Which model to try. `null` only asks which there are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiCheckInput {
    #[serde(deserialize_with = "decided")]
    #[schema(required = true)]
    pub model: Option<AiModelName>,
}

/// Whether the server can keep keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum AiSecretKey {
    Set,
    /// `ZETTEL_SECRET_KEY` is not set. Only connections without a key work.
    Missing,
}

/// Who made a workspace, as far as it matters for a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum AiMaker {
    /// Somebody who was an admin of the server at that moment.
    ServerAdmin,
    /// Somebody who made it for themselves. It gets a connection only by name.
    SomebodyElse,
}

/// A workspace that a connection can be for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiWorkspace {
    pub id: WorkspaceId,
    pub name: WorkspaceName,
    pub maker: AiMaker,
}

/// What an admin of the server sets up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiOverview {
    pub secret_key: AiSecretKey,
    pub connections: Vec<AiConnection>,
    /// Every workspace, by name.
    pub workspaces: Vec<AiWorkspace>,
}

/// The connection and the model of a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiChoice {
    pub connection_id: AiConnectionId,
    pub model: AiModelName,
}

/// A connection that a workspace may choose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiOffer {
    pub connection_id: AiConnectionId,
    pub name: AiConnectionName,
    pub destination: AiDestination,
    pub models: Vec<AiModel>,
    pub person_daily_tokens: u32,
    pub workspace_daily_tokens: u32,
}

/// The assistant of a workspace, for its admins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiSettings {
    /// `null` if the assistant is off, also because the admins of the server have taken the model away.
    pub choice: Option<AiChoice>,
    pub offers: Vec<AiOffer>,
}

/// Switches the assistant of a workspace on or off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiSettingsInput {
    /// `null` switches it off, and has to be said. What people have agreed to stays.
    #[serde(deserialize_with = "decided")]
    #[schema(required = true)]
    pub choice: Option<AiChoice>,
}

/// The assistant of a workspace, for one of its members.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AiStanding {
    Off {
        why: AiOff,
    },
    On {
        model: AiModelName,
        destination: AiDestination,
        agreement: AiAgreement,
    },
}

/// Why a workspace has no assistant, which is also who can change that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum AiOff {
    /// The admin of the server has turned every AI feature off.
    OnServer,
    /// The admins of the server have connected no model that this workspace may use.
    NotOffered,
    /// There is one to choose, and the admins of the workspace have not.
    NotChosen,
}

/// Whether somebody has agreed that their text goes to the destination of now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AiAgreement {
    /// Nothing of theirs is sent.
    Missing,
    Given {
        at: Timestamp,
    },
}

/// The consent of the caller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiAgreementInput {
    /// The one that they were shown.
    pub origin: AiAddress,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    AiOverview::export_all(config)?;
    AiConnectionInput::export_all(config)?;
    AiCheckInput::export_all(config)?;
    AiSettings::export_all(config)?;
    AiSettingsInput::export_all(config)?;
    AiStanding::export_all(config)?;
    AiAgreementInput::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_key_can_be_sent_and_never_seen() {
        let sent = json!({ "change": "set", "key": " sk-made-up-0123456789\n" });
        let change: AiKeyChange = serde_json::from_value(sent).unwrap();
        assert_eq!(format!("{change:?}"), "Set { key: AiKey(..) }");
        let AiKeyChange::Set { key } = change else {
            panic!("another change");
        };
        assert_eq!(key.expose(), "sk-made-up-0123456789");
        // It becomes a header, and the error must not repeat it.
        for bad in ["", "two words", "two\nlines", "schlüssel", &"x".repeat(501)] {
            let refused = AiKey::try_from(bad.to_owned()).unwrap_err().to_string();
            assert_eq!(
                refused,
                "key must be 1 to 500 ASCII characters without spaces"
            );
        }
    }

    #[test]
    fn the_words_of_a_provider_hide_nothing_and_turn_nothing_around() {
        let said = AiSaid::nearest("no\u{202e}yek\u{202c} such\u{200b}key\r\n\u{1b}[31m here ");
        assert_eq!(
            said.as_ref().map(AiSaid::as_str),
            Some("no‹U+202E›yek‹U+202C› such‹U+200B›key [31m here")
        );
        let long = AiSaid::nearest(&"\u{e0041}".repeat(900)).unwrap();
        assert_eq!(long.as_str().chars().count(), AiSaid::MAX_CHARS);
        for nothing in ["", " \n\t", "\u{7}"] {
            assert_eq!(AiSaid::nearest(nothing), None, "{nothing:?}");
        }
        // Nothing else is one: what comes from elsewhere is checked like a name.
        assert!(serde_json::from_value::<AiSaid>(json!("a\u{202e}b")).is_err());
    }

    #[test]
    fn a_choice_that_is_left_out_is_not_one_for_off() {
        let off: AiSettingsInput = serde_json::from_value(json!({ "choice": null })).unwrap();
        assert_eq!(off.choice, None);
        assert!(serde_json::from_value::<AiSettingsInput>(json!({ "chioce": 1 })).is_err());
    }
}
