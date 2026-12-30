//! Tags on pages.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::lists::{a_few_if_any, up_to};
use crate::newtypes::wire_name;
use crate::{BlockColor, TagId};

/// How many tags a page may have, and so how many one request names. An import leaves out what is over.
pub const MOST_TAGS_ON_A_PAGE: usize = 100;

/// Reads names of tags that may be left out. There are none then.
pub(crate) fn some_tags<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<TagName>, D::Error> {
    up_to(json, MOST_TAGS_ON_A_PAGE, "tags")
}

/// The same for a field that a client of ours need not say.
pub(crate) fn some_tags_if_any<'de, D: Deserializer<'de>>(
    json: D,
) -> Result<Option<Vec<TagName>>, D::Error> {
    a_few_if_any(json, 0..=MOST_TAGS_ON_A_PAGE, "tags")
}

wire_name! {
    /// What a tag is called: a single line. White space around it is removed. Two tags of a workspace may
    /// not differ in case only.
    TagName, "tag", max = 100
}

/// A tag of a workspace. Pages name it by its id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Tag {
    pub id: TagId,
    pub name: TagName,
    pub color: BlockColor,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewTag {
    pub name: TagName,
    /// Left out, it goes by the name: the same name always gets the same one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub color: Option<BlockColor>,
}

/// One change to a tag, on every page that has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema, TS)]
#[serde(tag = "edit", rename_all = "snake_case")]
pub enum TagEdit {
    Rename { name: TagName },
    SetColor { color: BlockColor },
}

/// Written out for the same reason as that of [`SpaceEdit`](crate::SpaceEdit): so that a value that is wrong
/// is named.
impl<'de> Deserialize<'de> for TagEdit {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum Edit {
            Rename,
            SetColor,
        }

        #[derive(Deserialize)]
        struct Fields {
            edit: Edit,
            name: Option<TagName>,
            color: Option<BlockColor>,
        }

        let fields = Fields::deserialize(deserializer)?;
        let missing = D::Error::missing_field;
        Ok(match fields.edit {
            Edit::Rename => Self::Rename {
                name: fields.name.ok_or_else(|| missing("name"))?,
            },
            Edit::SetColor => Self::SetColor {
                color: fields.color.ok_or_else(|| missing("color"))?,
            },
        })
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    Tag::export_all(config)?;
    NewTag::export_all(config)?;
    TagEdit::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn every_edit_is_read_as_it_is_written_and_needs_what_belongs_to_it() {
        let name = TagName::try_from("Soup".to_owned()).unwrap();
        let color = BlockColor::Amber;
        for (edit, field) in [
            (TagEdit::Rename { name }, "name"),
            (TagEdit::SetColor { color }, "color"),
        ] {
            let mut written = serde_json::to_value(&edit).unwrap();
            assert_eq!(
                serde_json::from_value::<TagEdit>(written.clone()).unwrap(),
                edit
            );
            written.as_object_mut().unwrap().remove(field).unwrap();
            let missing = serde_json::from_value::<TagEdit>(written).unwrap_err();
            assert_eq!(missing.to_string(), format!("missing field `{field}`"));
        }
        for not_an_edit in [json!({}), json!({ "edit": "delete" }), json!("rename")] {
            assert!(serde_json::from_value::<TagEdit>(not_an_edit).is_err());
        }
    }
}
