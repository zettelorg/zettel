//! What a change to properties, to the values of pages and to databases does, as facts.

use zettel_api::{OptionName, PropertyName, ViewName};

use super::deed::{Hidden, Label, Place, Readers, Tagged};

/// Where a property belongs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Home {
    /// Every member who is no guest sees its name.
    Workspace,
    /// It is a column of this database.
    Database(Place),
}

/// What becomes of a property.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropertyChange {
    Rename,
    /// A relation offers other pages first.
    Offers,
    NewOption,
    /// Each with the name that the option has had.
    RenameOption(Label<OptionName>),
    ColorOption(Label<OptionName>),
    MoveOption(Label<OptionName>),
}

/// What becomes of a column that is a property of the workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnChange {
    Add,
    Move,
    /// The pages keep their values.
    Remove,
}

/// What becomes of a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewChange {
    Rename,
    /// What it shows, and how.
    Setup,
    Move,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropertyDeed {
    /// A page gets a value, or another one.
    SetValue {
        property: Label<PropertyName>,
        on: Place,
        readers: Readers,
    },
    ClearValue {
        property: Label<PropertyName>,
        on: Place,
        readers: Readers,
    },
    /// Many at once, on rows of one database.
    SetValues {
        values: u32,
        pages: u32,
        database: Place,
        /// Of any of those pages.
        readers: Readers,
    },
    /// These people see the new name.
    NewProperty { home: Home, seen_by: Readers },
    ChangeProperty {
        /// With the name that it has had.
        property: Label<PropertyName>,
        what: PropertyChange,
        home: Home,
        seen_by: Readers,
    },
    /// With its values, on every page that has one. It can be brought back for a while.
    DeleteProperty {
        property: Label<PropertyName>,
        home: Home,
        pages: Tagged,
    },
    RestoreProperty {
        property: Label<PropertyName>,
        home: Home,
        seen_by: Readers,
    },
    /// Off every page that has it, for good.
    DeleteOption {
        option: Label<OptionName>,
        property: Label<PropertyName>,
        home: Home,
        pages: Tagged,
    },
    Column {
        property: Label<PropertyName>,
        what: ColumnChange,
        database: Place,
        seen_by: Readers,
    },
    /// For everybody who reads the database.
    NewView { database: Place, seen_by: Readers },
    ChangeView {
        /// With the name that it has had.
        view: Label<ViewName>,
        what: ViewChange,
        database: Place,
        seen_by: Readers,
    },
    DeleteView {
        view: Label<ViewName>,
        database: Place,
        seen_by: Readers,
    },
    /// The pages right below a page become its rows. Only moving them out undoes that.
    MakeDatabase {
        page: Place,
        /// How many of them the caller can see.
        rows: u32,
        hidden: Hidden,
        readers: Readers,
    },
}
