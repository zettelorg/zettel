//! Tags on pages.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::lists::{a_few_if_any, up_to};
use crate::newtypes::wire_name;
use crate::parts::wire_list;
use crate::{BlockColor, TagId, WrongField};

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

wire_list! {
    /// Tags, by name.
    TagList of Tag, whole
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

/// Changes of a tag, on every page that has it: both, or none if one of them cannot be made. Whatever is left out stays
/// as it is.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangeTag {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub name: Option<TagName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub color: Option<BlockColor>,
}

/// What is to change about a tag. There is always something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagEdit {
    Rename { name: TagName },
    Recolor { color: BlockColor },
    Both { name: TagName, color: BlockColor },
}

impl TagEdit {
    #[must_use]
    pub fn name(&self) -> Option<&TagName> {
        match self {
            Self::Rename { name } | Self::Both { name, .. } => Some(name),
            Self::Recolor { .. } => None,
        }
    }

    #[must_use]
    pub fn color(&self) -> Option<BlockColor> {
        match self {
            Self::Recolor { color } | Self::Both { color, .. } => Some(*color),
            Self::Rename { .. } => None,
        }
    }
}

impl TryFrom<ChangeTag> for TagEdit {
    type Error = WrongField;

    fn try_from(ChangeTag { name, color }: ChangeTag) -> Result<Self, WrongField> {
        match (name, color) {
            (Some(name), Some(color)) => Ok(Self::Both { name, color }),
            (Some(name), None) => Ok(Self::Rename { name }),
            (None, Some(color)) => Ok(Self::Recolor { color }),
            (None, None) => Err(WrongField {
                field: "name",
                message: "say what to change, with `name`, `color` or both",
            }),
        }
    }
}

/// How a program of ours says it.
impl From<TagEdit> for ChangeTag {
    fn from(edit: TagEdit) -> Self {
        Self {
            name: edit.name().cloned(),
            color: edit.color(),
        }
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    TagList::export_all(config)?;
    NewTag::export_all(config)?;
    ChangeTag::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_change_says_one_thing_or_both_and_never_nothing() {
        let read = |body| TagEdit::try_from(serde_json::from_value::<ChangeTag>(body).unwrap());
        for body in [
            json!({ "name": "Soup" }),
            json!({ "color": "amber" }),
            json!({ "name": "Soup", "color": "amber" }),
        ] {
            let edit = read(body.clone()).unwrap();
            assert_eq!(serde_json::to_value(ChangeTag::from(edit)).unwrap(), body);
        }
        for nothing in [json!({}), json!({ "name": null, "color": null })] {
            assert_eq!(read(nothing).unwrap_err().field, "name");
        }
        let blank = json!({ "name": " ", "color": "amber" });
        assert!(serde_json::from_value::<ChangeTag>(blank).is_err());
    }
}
