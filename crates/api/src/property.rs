//! Properties: what a page can have a value of, such as a status, a day or a number.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::newtypes::wire_name;
use crate::parts::wire_list;
use crate::{BlockColor, OptionId, PageId, PropertyId, Timestamp};

wire_name! {
    /// What a property is called: a single line. White space around it is removed. Two properties of one home
    /// may not have the same name but for case, accents and the width of letters.
    PropertyName, "property", max = 100
}

wire_name! {
    /// What an option of a property is called: a single line. White space around it is removed. Two options
    /// of a property may not differ in case only.
    OptionName, "option", max = 100
}

/// Something that pages can have a value of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Property {
    pub id: PropertyId,
    pub name: PropertyName,
    pub kind: PropertyKind,
    pub home: PropertyHome,
}

wire_list! {
    /// The properties of a workspace.
    PropertyList of Property, whole
}

/// What kind of value a property holds. It never changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PropertyKind {
    Text,
    Number,
    Checkbox,
    /// A day, or the days from one to another.
    Date,
    /// One of its options.
    Select {
        options: Vec<PropertyOption>,
    },
    /// Any number of its options.
    MultiSelect {
        options: Vec<PropertyOption>,
    },
    /// The tags of the workspace. They are not listed here: there may be thousands.
    Tags,
    Person,
    /// Other pages.
    Relation {
        offers: RelationOffers,
    },
    /// The address of something on the web.
    Url,
}

/// Where a property belongs, as far as the reader is told. It is the same for one reader wherever the property
/// stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "home", rename_all = "snake_case")]
pub enum PropertyHome {
    /// Any page of the workspace can have a value of it. Said to members who are no guests, and to no program
    /// for one space: they know every property of the workspace.
    Workspace,
    /// It belongs to this database, which the reader can open.
    Database { page_id: PageId },
    /// The reader knows the property by a page that has a value of it, and is not told where it belongs. A guest
    /// and a program for one space are told this of a property of the workspace as well, so that a page which
    /// was shared with them alone does not say that it is a row of a database that they cannot open. A member
    /// knows that such a property belongs to no database of theirs and not to the workspace: whoever shares a
    /// row with a member shares the names of its columns with it.
    NotTold,
}

/// Which pages a relation offers first. Any page can be chosen all the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "offers", rename_all = "snake_case")]
pub enum RelationOffers {
    /// Also said of a database that the reader cannot open.
    AnyPage,
    RowsOf {
        page_id: PageId,
    },
}

/// One of the values that a select can have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PropertyOption {
    pub id: OptionId,
    pub name: OptionName,
    pub color: BlockColor,
}

/// A property to make. Tags are there from the start and cannot be made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewProperty {
    pub name: PropertyName,
    pub kind: NewPropertyKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NewPropertyKind {
    Text,
    Number,
    Checkbox,
    Date,
    Select,
    MultiSelect,
    Person,
    Relation { offers: RelationOffers },
    Url,
}

/// One change to a property, wherever it stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "edit", rename_all = "snake_case")]
pub enum PropertyEdit {
    Rename {
        name: PropertyName,
    },
    /// Of a relation.
    SetOffers {
        offers: RelationOffers,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewOption {
    pub name: OptionName,
    pub color: OptionColor,
    pub to: OptionPlace,
}

/// The colour of a new option.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "color", rename_all = "snake_case")]
pub enum OptionColor {
    /// The same name always gets the same one.
    ByName,
    This {
        is: BlockColor,
    },
}

/// Where an option goes among the others of its property.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "to", rename_all = "snake_case")]
pub enum OptionPlace {
    First,
    Last,
    After { option_id: OptionId },
}

/// One change to an option, on every page that has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "edit", rename_all = "snake_case")]
pub enum OptionEdit {
    Rename { name: OptionName },
    SetColor { color: BlockColor },
    Move { to: OptionPlace },
}

/// A column that was deleted and can still be brought back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct DeletedColumn {
    pub property: Property,
    pub deleted_at: Timestamp,
    /// From then on it cannot be brought back.
    pub goes_at: Timestamp,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    PropertyList::export_all(config)?;
    NewProperty::export_all(config)?;
    PropertyEdit::export_all(config)?;
    NewOption::export_all(config)?;
    OptionEdit::export_all(config)?;
    DeletedColumn::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_kind_says_what_it_is_in_one_word() {
        let kind: PropertyKind =
            serde_json::from_value(json!({ "kind": "multi_select", "options": [] })).unwrap();
        assert_eq!(kind, PropertyKind::MultiSelect { options: vec![] });
        assert_eq!(
            serde_json::to_value(PropertyKind::Tags).unwrap(),
            json!({ "kind": "tags" })
        );
        // Tags are there from the start.
        assert!(serde_json::from_value::<NewPropertyKind>(json!({ "kind": "tags" })).is_err());
    }
}
