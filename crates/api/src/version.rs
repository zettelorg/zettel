//! Older versions of a page.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::body::decided;
use crate::newtypes::wire_name;
use crate::words::words;
use crate::{Block, Editor, MarkdownLoss, PageTitle, PageVersion, Timestamp, VersionId};

wire_name! {
    /// What somebody calls a version of a page: a single line. White space around it is removed. Two versions
    /// may have the same one.
    VersionName, "name of a version", max = 100
}

/// Why a version is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum VersionCause {
    /// Some time has passed, or everybody has left. The first one of a page is kept some seconds after its first words.
    Auto,
    /// Before the page got the content of an older version.
    BeforeRestore,
    /// Before a program replaced what was on the page, or pieces of it.
    BeforeReplace,
    /// Before the page got a new document.
    BeforeRestart,
}
words!(VersionCause {
    Auto = "auto",
    BeforeRestore = "before_restore",
    BeforeReplace = "before_replace",
    BeforeRestart = "before_restart",
});

/// What the edits after a version began with. People may have typed after that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum VersionChange {
    /// People have typed, or programs have added something. Also for the first version.
    Edited,
    /// The page got the content of an older version.
    Restored,
    /// A program replaced what was on the page, or pieces of it.
    Replaced,
    /// The page got a new document.
    Restarted,
}

/// A version of a page that is kept, without what was on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct KeptVersion {
    pub id: VersionId,
    /// When it was kept.
    pub at: Timestamp,
    /// One with a name stays for as long as the page does. Of those without one the last of every ten minutes stays for
    /// a day, of every hour for a week, of every day for 90 days, and then of every month. One from before a restore or
    /// a replacement stays beside those that follow it: for a week, and for 90 days if a person had written something in it.
    pub name: Option<VersionName>,
    pub cause: VersionCause,
    /// What the page was called then. Restoring a version does not bring it back.
    pub title: PageTitle,
    /// What was done to the version before this one.
    pub change: VersionChange,
    /// Who has written something since the version before this one, also somebody who has left the workspace. Whoever
    /// has typed and let a program write is there twice.
    pub contributors: Vec<Editor>,
    /// How many letters the text has more than in the version before this one, or less if it is below 0. `null` if
    /// nobody has counted them. 0 can also mean that words took the place of others that are as long.
    pub letters_more: Option<i32>,
}

/// Up to 50 versions of a page, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct VersionList {
    pub versions: Vec<KeptVersion>,
    /// Where the next part starts; `null` on the last one.
    pub next: Option<PageVersion>,
}

/// A version with what was on the page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct VersionBody {
    pub version: KeptVersion,
    /// From top to bottom, as in a [`PageBody`](crate::PageBody). Its files are still files of the page.
    pub blocks: Vec<Block>,
}

/// A version as Markdown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct VersionMarkdown {
    pub version: KeptVersion,
    /// Pages and people are called what they are called today.
    pub markdown: String,
    /// What this version has and Markdown cannot say.
    pub loses: Vec<MarkdownLoss>,
}

/// What a version is compared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum CompareWith {
    /// The version before it: what has become of that one. The first version is compared with an empty page.
    Before,
    /// The page now: what has become of this version since.
    Now,
}

/// One block of the older or the newer of two texts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum BlockChange {
    Same {
        block: Block,
    },
    Added {
        block: Block,
    },
    /// Only the older text has it.
    Removed {
        block: Block,
    },
    /// It can also be at another place.
    Changed {
        before: Block,
        after: Block,
    },
    /// It is as before, and at another place. It is listed only there.
    Moved {
        block: Block,
    },
}

/// What is different between two texts of a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct VersionChanges {
    /// All blocks of the newer text from top to bottom, and between them those that only the older one has, where
    /// they were.
    pub blocks: Vec<BlockChange>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct RenameVersion {
    /// `null` takes the name away, which has to be said: the version may be deleted then.
    #[serde(deserialize_with = "decided")]
    #[schema(required = true)]
    pub name: Option<VersionName>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct RestoredVersion {
    /// The version of the page that has the restored text.
    pub version: PageVersion,
    /// What was on the page before that: restore it to undo this. `null` if the page had this text already.
    pub kept: Option<VersionId>,
    /// What could not be brought back: `comment`, or `unknown_block`, whose text is a paragraph now.
    pub lost: Vec<MarkdownLoss>,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    VersionList::export_all(config)?;
    VersionBody::export_all(config)?;
    VersionMarkdown::export_all(config)?;
    CompareWith::export_all(config)?;
    VersionChanges::export_all(config)?;
    RenameVersion::export_all(config)?;
    RestoredVersion::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_name_is_taken_away_only_by_somebody_who_says_so() {
        let rename = |json| serde_json::from_value::<RenameVersion>(json);
        assert_eq!(rename(json!({ "name": null })).unwrap().name, None);
        let name = rename(json!({ "name": "  Before the move " }))
            .unwrap()
            .name;
        assert_eq!(name.unwrap().as_str(), "Before the move");
        for wrong in [json!({}), json!({ "name": " " }), json!({ "name": "a\nb" })] {
            assert!(rename(wrong.clone()).is_err(), "{wrong}");
        }
    }
}
