//! Properties: what a page can have a value of, such as a status, a day or a number.

use std::collections::BTreeSet;

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::lists::a_few_if_any;
use crate::newtypes::wire_name;
use crate::parts::wire_list;
use crate::{BlockColor, ListEnd, OptionId, PageId, PropertyId, Timestamp, WrongField};

wire_name! {
    /// What a property is called: a single line. White space around it is removed. Two properties of one home
    /// may not have the same name but for case, accents and the width of letters.
    PropertyName, "property", max = 100
}

wire_name! {
    /// A property by its name, whatever its case and its accents, or by its id.
    PropertyRef, "name or id of a property", max = 100
}

wire_name! {
    /// What an option of a property is called: a single line. White space around it is removed. Two options
    /// of a property may not differ in case only.
    OptionName, "option", max = 100
}

impl PropertyRef {
    /// The id, if it is one.
    #[must_use]
    pub fn id(&self) -> Option<PropertyId> {
        crate::IdText::Id.read(self.as_str()).map(PropertyId)
    }
}

impl From<PropertyId> for PropertyRef {
    fn from(id: PropertyId) -> Self {
        Self(id.0.to_string())
    }
}

/// What kind of value a property holds. It never changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum PropertyKind {
    Text,
    Number,
    Checkbox,
    /// A day, or the days from one to another.
    Date,
    /// One of its options.
    Select,
    /// Any number of its options.
    MultiSelect,
    /// The tags of the workspace. `list_tags` has them.
    Tags,
    /// People of the workspace.
    Person,
    /// Other pages.
    Relation,
    /// The address of something on the web.
    Url,
}

/// Where a property belongs, as far as the reader is told. It is the same for one reader wherever the property
/// stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum PropertyHome {
    /// Any page of the workspace can have a value of it. Said to members who are no guests, and to no program
    /// for one space: they know every property of the workspace.
    Workspace,
    /// It belongs to one database, which the reader can open.
    Database,
    /// The reader knows the property by a page that has a value of it, and is not told where it belongs. A guest
    /// and a program for one space are told this of a property of the workspace as well, so that a page which
    /// was shared with them alone does not say that it is a row of a database that they cannot open. A member
    /// knows that such a property belongs to no database of theirs and not to the workspace: whoever shares a
    /// row with a member shares the names of its columns with it.
    NotTold,
}

/// One of the values that a select can have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PropertyOption {
    pub id: OptionId,
    pub name: OptionName,
    pub color: BlockColor,
}

/// Something that pages can have a value of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Property {
    pub id: PropertyId,
    pub name: PropertyName,
    pub kind: PropertyKind,
    /// The options of a select, in their order. Left out for other kinds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub options: Option<Vec<PropertyOption>>,
    /// Of a relation: the database whose rows it offers first. Left out if there is none that you can open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub relates_to: Option<PageId>,
    pub home: PropertyHome,
    /// The database that it belongs to, with the `home` `database`. Left out otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub database_id: Option<PageId>,
}

/// A property that was deleted and can still be brought back, with `restore_property`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct DeletedProperty {
    pub id: PropertyId,
    pub name: PropertyName,
    pub kind: PropertyKind,
    pub deleted_at: Timestamp,
    /// From then on it cannot be brought back.
    pub goes_at: Timestamp,
}

wire_list! {
    /// The properties of a workspace.
    PropertyList of Property, whole, {
        /// Those that were deleted in the last 30 days, the newest first. Only for an admin, who can bring them back.
        deleted: Vec<DeletedProperty>,
    }
}

/// The kind of a property that is made. Tags are there from the start and cannot be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum NewPropertyKind {
    Text,
    Number,
    Checkbox,
    Date,
    Select,
    MultiSelect,
    Person,
    Relation,
    Url,
}

impl From<NewPropertyKind> for PropertyKind {
    fn from(kind: NewPropertyKind) -> Self {
        match kind {
            NewPropertyKind::Text => Self::Text,
            NewPropertyKind::Number => Self::Number,
            NewPropertyKind::Checkbox => Self::Checkbox,
            NewPropertyKind::Date => Self::Date,
            NewPropertyKind::Select => Self::Select,
            NewPropertyKind::MultiSelect => Self::MultiSelect,
            NewPropertyKind::Person => Self::Person,
            NewPropertyKind::Relation => Self::Relation,
            NewPropertyKind::Url => Self::Url,
        }
    }
}

/// A property to make.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewProperty {
    pub name: PropertyName,
    pub kind: NewPropertyKind,
    /// The names of the options of a `select` or a `multi_select`, in their order.
    #[serde(
        default,
        deserialize_with = "some_options",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false, max_items = 100)]
    #[ts(optional)]
    pub options: Option<Vec<OptionName>>,
    /// Of a `relation`: the database whose rows it offers first. Any page can be chosen all the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub relates_to: Option<PageId>,
}

pub(crate) fn some_options<'de, D: Deserializer<'de>>(
    json: D,
) -> Result<Option<Vec<OptionName>>, D::Error> {
    a_few_if_any(json, 0..=100, "options")
}

/// A property to make, whose kind goes with what else is said of it. See [`NewProperty`], which is how a request says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyDraft {
    pub name: PropertyName,
    pub kind: NewPropertyKind,
    /// None but for a select.
    pub options: Vec<OptionName>,
    /// `None` but for a relation.
    pub relates_to: Option<PageId>,
}

impl TryFrom<NewProperty> for PropertyDraft {
    type Error = WrongField;

    fn try_from(said: NewProperty) -> Result<Self, WrongField> {
        let NewProperty {
            name,
            kind,
            options,
            relates_to,
        } = said;
        let is_select = matches!(kind, NewPropertyKind::Select | NewPropertyKind::MultiSelect);
        if options.is_some() && !is_select {
            return Err(WrongField {
                field: "options",
                message: "only a `select` and a `multi_select` have options: leave them out, or say another `kind`",
            });
        }
        if relates_to.is_some() && kind != NewPropertyKind::Relation {
            return Err(WrongField {
                field: "relates_to",
                message: "only a `relation` leads to pages: leave it out, or say another `kind`",
            });
        }
        let options = options.unwrap_or_default();
        let names = options.iter().map(|name| name.as_str().to_lowercase());
        if names.collect::<BTreeSet<_>>().len() < options.len() {
            return Err(WrongField {
                field: "options",
                message: "two of the options have the same name: say each once",
            });
        }
        Ok(Self {
            name,
            kind,
            options,
            relates_to,
        })
    }
}

/// A database, or `""` for none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(try_from = "String", into = "String")]
#[schema(value_type = String, max_length = 2048, format = "database-or-none")]
#[ts(type = "string")]
pub struct DatabaseOrNone(Option<PageId>);

/// Why a text is no [`DatabaseOrNone`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("say the id or the address of a database, or \"\" for none")]
pub struct NoDatabase;

impl DatabaseOrNone {
    #[must_use]
    pub const fn page_id(self) -> Option<PageId> {
        self.0
    }
}

impl TryFrom<String> for DatabaseOrNone {
    type Error = NoDatabase;

    fn try_from(text: String) -> Result<Self, NoDatabase> {
        if text.is_empty() {
            return Ok(Self(None));
        }
        let page = crate::IdText::IdOrAddress.read(&text);
        page.map(|page| Self(Some(PageId(page)))).ok_or(NoDatabase)
    }
}

impl From<DatabaseOrNone> for String {
    fn from(database: DatabaseOrNone) -> Self {
        database
            .0
            .map(|page| page.0.to_string())
            .unwrap_or_default()
    }
}

/// Changes of a property, wherever it stands: all of them, or none. What is left out stays.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangeProperty {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub name: Option<PropertyName>,
    /// Of a relation: the database whose rows it offers first; `""` for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub relates_to: Option<DatabaseOrNone>,
}

impl ChangeProperty {
    /// # Errors
    ///
    /// If it says nothing.
    pub fn check(&self) -> Result<(), WrongField> {
        if self.name.is_none() && self.relates_to.is_none() {
            return Err(WrongField {
                field: "name",
                message: "say what to change, with `name`, `relates_to` or both",
            });
        }
        Ok(())
    }
}

/// Where something goes among others of its kind: an option, a column or a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListPlace<Id> {
    First,
    Last,
    After(Id),
}

impl<Id> ListPlace<Id> {
    /// What two fields of a request mean together. `None` if they say nothing.
    ///
    /// # Errors
    ///
    /// If both say something.
    pub fn read(position: Option<ListEnd>, after: Option<Id>) -> Result<Option<Self>, WrongField> {
        match (position, after) {
            (Some(_), Some(_)) => Err(WrongField {
                field: "position",
                message: "leave out `position`: what it goes after says the exact place",
            }),
            (Some(ListEnd::First), None) => Ok(Some(Self::First)),
            (Some(ListEnd::Last), None) => Ok(Some(Self::Last)),
            (None, Some(id)) => Ok(Some(Self::After(id))),
            (None, None) => Ok(None),
        }
    }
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
}

/// What is to change about an option. There is always something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionEdit {
    pub name: Option<OptionName>,
    pub color: Option<BlockColor>,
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
        } = said;
        let place = ListPlace::read(position, after_option_id)?;
        if name.is_none() && color.is_none() && place.is_none() {
            return Err(WrongField {
                field: "name",
                message: "say what to change, with `name`, `color`, `position` or `after_option_id`",
            });
        }
        Ok(Self { name, color, place })
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    PropertyList::export_all(config)?;
    PropertyRef::export_all(config)?;
    NewProperty::export_all(config)?;
    ChangeProperty::export_all(config)?;
    NewOption::export_all(config)?;
    ChangeOption::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn draft(body: Value) -> Result<PropertyDraft, WrongField> {
        serde_json::from_value::<NewProperty>(body)
            .unwrap()
            .try_into()
    }

    #[test]
    fn a_kind_goes_with_what_else_is_said_of_a_property() {
        let page = PageId::generate();
        let select =
            draft(json!({ "name": "Status", "kind": "select", "options": ["To do", "Done"] }));
        assert_eq!(select.unwrap().options.len(), 2);
        let relation =
            draft(json!({ "name": "Goes with", "kind": "relation", "relates_to": page }));
        assert_eq!(relation.unwrap().relates_to, Some(page));
        for (wrong, field) in [
            (
                json!({ "name": "Effort", "kind": "number", "options": [] }),
                "options",
            ),
            (
                json!({ "name": "Effort", "kind": "number", "relates_to": page }),
                "relates_to",
            ),
        ] {
            assert_eq!(draft(wrong).unwrap_err().field, field);
        }
        // Tags are there from the start.
        let tags = json!({ "name": "More tags", "kind": "tags" });
        assert!(serde_json::from_value::<NewProperty>(tags).is_err());
    }

    #[test]
    fn a_property_is_named_by_its_id_or_its_name() {
        let read = |text: &str| PropertyRef::try_from(text.to_owned()).unwrap();
        let id = PropertyId::generate();
        assert_eq!(read(&id.0.to_string()).id(), Some(id));
        assert_eq!(read(&id.0.simple().to_string()).id(), Some(id));
        assert_eq!(read("Status").id(), None);
        assert_eq!(PropertyRef::from(id).id(), Some(id));
    }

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

    #[test]
    fn a_relation_leads_to_a_database_or_to_none() {
        let page = PageId::generate();
        let read = |body| serde_json::from_value::<ChangeProperty>(body).unwrap();
        let none = read(json!({ "relates_to": "" }));
        assert_eq!(none.relates_to.and_then(DatabaseOrNone::page_id), None);
        assert!(none.check().is_ok());
        let one = read(json!({ "relates_to": page })).relates_to.unwrap();
        assert_eq!(one.page_id(), Some(page));
        assert!(read(json!({ "relates_to": null })).check().is_err());
        assert!(
            serde_json::from_value::<ChangeProperty>(json!({ "relates_to": "Tasks" })).is_err()
        );
    }
}
