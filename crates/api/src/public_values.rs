//! What a visitor with a public link gets of a database: its views, its rows and their values.
//!
//! These are types of their own, like the rest of what a visitor gets. They hold no id of a person, and name nothing that the link
//! does not show: a new kind of property has to be decided about here before a visitor sees any of it. What a view asks of its rows
//! is not said: the server asks it.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::parts::wire_list;
use crate::{
    BlockColor, CellNumber, Day, DisplayName, GroupKey, Icon, LinkHref, OptionName, PageId,
    PageKind, PageTitle, Pixels, PropertyId, PropertyKind, PropertyName, PublicPageRef, ViewId,
    ViewLayout, ViewName,
};

/// A database, for a visitor. Its rows are asked for by themselves, for one of its views.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicDatabase {
    /// In their order. There is one at least.
    pub views: Vec<PublicView>,
}

/// A view that the people of the workspace have saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicView {
    pub id: ViewId,
    pub name: ViewName,
    pub layout: ViewLayout,
    /// How wide it shows the title. `null` is the usual.
    pub title_width: Option<Pixels>,
    /// Those that it shows, in its order.
    pub columns: Vec<PublicColumn>,
    /// The one by which its rows are in groups.
    pub group_by: Option<PublicGrouping>,
}

/// What a column holds and what it is called.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicColumn {
    pub property_id: PropertyId,
    pub name: PropertyName,
    pub kind: PropertyKind,
    /// `null` is the usual for its kind.
    pub width: Option<Pixels>,
}

/// By what rows are in groups, which need be no column that the view shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicGrouping {
    pub name: PropertyName,
    pub kind: PropertyKind,
}

/// One of the options of a select, or a tag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicOption {
    pub name: OptionName,
    pub color: BlockColor,
}

/// What a page has of a property, for a visitor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PublicValue {
    Text {
        text: String,
    },
    Number {
        number: CellNumber,
    },
    Checkbox {
        ticked: bool,
    },
    Date {
        day: Day,
        last_day: Option<Day>,
    },
    Select {
        option: PublicOption,
    },
    MultiSelect {
        options: Vec<PublicOption>,
    },
    /// The tags of this page and no others: whoever made them a column wants them seen there.
    Tags {
        tags: Vec<PublicOption>,
    },
    /// The names of people, as the text of a page has them. `null` for somebody who is not in the workspace.
    Person {
        people: Vec<Option<DisplayName>>,
    },
    /// Those pages that the link shows. Nothing says whether there are others: with no such page there is no value.
    Relation {
        pages: Vec<PublicPageRef>,
    },
    /// Never an address on this server, which would lead a visitor nowhere.
    Url {
        url: LinkHref,
    },
}

/// A value in the line of a row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicCell {
    pub property_id: PropertyId,
    pub value: PublicValue,
}

/// A value with the name of its column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicNamedValue {
    pub name: PropertyName,
    pub value: PublicValue,
}

/// A row: its page, and its values in the columns that the view shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicRow {
    pub page_id: PageId,
    pub title: PageTitle,
    pub icon: Option<Icon>,
    pub kind: PageKind,
    /// Without those that have none.
    pub values: Vec<PublicCell>,
    /// The group that it is under here. `null` if the rows are in no groups.
    pub group: Option<GroupKey>,
}

/// The rows of one option, of one person, or that are ticked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicRowsGroup {
    /// `none`, `true`, `false`, or what stands for an option or a person: good for asking this list and for nothing else.
    pub group: GroupKey,
    /// What the option or the person is called. `null` for a checkbox, for rows without a value, and for people who are not in
    /// the workspace.
    pub name: Option<String>,
    /// How many rows it has that the link shows.
    pub count: u32,
    /// Where the group goes on: send it as `after`, together with this `group`. `null` if all of its rows are here, and for a
    /// group of which none are: ask for that `group` alone.
    pub next: Option<PageId>,
}

wire_list! {
    /// Rows of a database that a public link shows, as one of its views has them. In groups, the first 25 of each of the first 40
    /// groups, one group after the other.
    PublicRowList of PublicRow, after PageId, at most 200, else 100, {
        /// How many rows the view has in all, of those that the link shows.
        count: u32,
        /// Every group with a row. Empty if the rows are in no groups, or if one group was asked for.
        groups: Vec<PublicRowsGroup>,
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    PublicDatabase::export_all(config)?;
    PublicRowList::export_all(config)
}
