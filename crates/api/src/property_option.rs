//! The options of a select.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::newtypes::wire_name;
use crate::property::ListPlace;
use crate::{BlockColor, ListEnd, OptionId, Timestamp, WrongField};

wire_name! {
    /// What an option of a property is called: a single line. White space around it is removed. Two options
    /// of a property may not differ in case only.
    OptionName, "option", max = 100
}

/// One of the values that a select can have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PropertyOption {
    pub id: OptionId,
    pub name: OptionName,
    pub color: BlockColor,
}

/// An option to make. It is the last one if nothing says where it goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewOption {
    pub name: OptionName,
    /// Left out, it goes by the name: the same name always gets the same one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub color: Option<BlockColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub position: Option<ListEnd>,
    /// Directly after this option.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub after_option_id: Option<OptionId>,
}

/// Changes of an option, on every page that has it: all of them, or none. What is left out stays.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangeOption {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub name: Option<OptionName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub color: Option<BlockColor>,
    /// Among the other options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub position: Option<ListEnd>,
    /// Directly after this option.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub after_option_id: Option<OptionId>,
    /// From a `was`: the name that the new one may replace. If it has another one by now, nothing is changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub expected_name: Option<OptionName>,
    /// The same for `color`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub expected_color: Option<BlockColor>,
}

/// What is to change about an option. There is always something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionEdit {
    pub name: Option<OptionName>,
    /// What the new name may replace. `None`: whatever is there.
    pub expected_name: Option<OptionName>,
    pub color: Option<BlockColor>,
    pub expected_color: Option<BlockColor>,
    pub place: Option<ListPlace<OptionId>>,
}

impl TryFrom<ChangeOption> for OptionEdit {
    type Error = WrongField;

    fn try_from(said: ChangeOption) -> Result<Self, WrongField> {
        let ChangeOption {
            name,
            color,
            position,
            after_option_id,
            expected_name,
            expected_color,
        } = said;
        let place = ListPlace::read(position, after_option_id)?;
        if name.is_none() && expected_name.is_some() {
            return Err(WrongField {
                field: "expected_name",
                message: "`expected_name` is the one that a new `name` may replace: say that as well, or leave it out",
            });
        }
        if color.is_none() && expected_color.is_some() {
            return Err(WrongField {
                field: "expected_color",
                message: "`expected_color` is the one that a new `color` may replace: say that as well, or leave it out",
            });
        }
        if name.is_none() && color.is_none() && place.is_none() {
            return Err(WrongField {
                field: "name",
                message: "say what to change, with `name`, `color`, `position` or `after_option_id`",
            });
        }
        Ok(Self {
            name,
            expected_name,
            color,
            expected_color,
            place,
        })
    }
}

/// An option that was deleted and can still be brought back with `restore_option`, to every page that had it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct DeletedOption {
    pub id: OptionId,
    pub name: OptionName,
    pub color: BlockColor,
    pub deleted_at: Timestamp,
    /// From then on it cannot be brought back.
    pub goes_at: Timestamp,
}

/// An option after a change of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangedOption {
    pub id: OptionId,
    pub name: OptionName,
    pub color: BlockColor,
    /// What was there before, of what the change made another one. Send it as a request to undo the change. Left out if nothing was
    /// changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub was: Option<ChangeOption>,
}

impl ChangedOption {
    /// `place` is where it stood, if the change moved it.
    #[must_use]
    pub fn new(
        before: &PropertyOption,
        now: PropertyOption,
        place: Option<ListPlace<OptionId>>,
    ) -> Self {
        let mut was = ChangeOption::default();
        if before.name != now.name {
            was.name = Some(before.name.clone());
            was.expected_name = Some(now.name.clone());
        }
        if before.color != now.color {
            was.color = Some(before.color);
            was.expected_color = Some(now.color);
        }
        (was.position, was.after_option_id) = ListPlace::said(place);
        let PropertyOption { id, name, color } = now;
        Self {
            id,
            name,
            color,
            was: (was != ChangeOption::default()).then_some(was),
        }
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    ChangedOption::export_all(config)?;
    NewOption::export_all(config)?;
    ChangeOption::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_place_is_said_in_one_way() {
        let option = OptionId::generate();
        let read =
            |body| OptionEdit::try_from(serde_json::from_value::<ChangeOption>(body).unwrap());
        let after = read(json!({ "after_option_id": option })).unwrap();
        assert_eq!(after.place, Some(ListPlace::After(option)));
        let first = read(json!({ "position": "first", "name": null })).unwrap();
        assert_eq!(first.place, Some(ListPlace::First));
        let both = read(json!({ "position": "first", "after_option_id": option }));
        assert_eq!(both.unwrap_err().field, "position");
        assert_eq!(read(json!({})).unwrap_err().field, "name");
    }

    /// Whoever guards one thing and changes another has said something else than they mean.
    #[test]
    fn what_may_be_replaced_goes_with_what_replaces_it() {
        let read =
            |body| OptionEdit::try_from(serde_json::from_value::<ChangeOption>(body).unwrap());
        for (body, field) in [
            (
                json!({ "color": "rose", "expected_name": "Doing" }),
                "expected_name",
            ),
            (
                json!({ "name": "Doing", "expected_color": "rose" }),
                "expected_color",
            ),
            (json!({ "expected_name": "Doing" }), "expected_name"),
        ] {
            assert_eq!(read(body).unwrap_err().field, field);
        }
        let both = json!({ "name": "Done", "expected_name": "Doing" });
        assert!(read(both).unwrap().expected_name.is_some());
    }
}
