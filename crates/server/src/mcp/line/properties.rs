//! What is done to properties, to the values of pages and to databases, in words. A value is not among them:
//! whoever asks shows that.

use zettel_api::{OptionName, PropertyName, ViewName};
use zettel_db::approval::{
    ColumnChange, Home, Label, Place, PropertyChange, PropertyDeed, Readers, ViewChange,
};
use zettel_tools::words;

use super::people::count;
use super::{and_hidden, mark, place, tagged};

pub(super) fn properties(deed: &PropertyDeed) -> String {
    match deed {
        PropertyDeed::SetValue {
            property,
            on,
            readers,
        } => on_page("Set a value on a page", property, on, *readers),
        PropertyDeed::ClearValue {
            property,
            on,
            readers,
        } => on_page("Empty a value on a page", property, on, *readers),
        PropertyDeed::SetValues {
            values,
            pages,
            database,
            readers,
        } => format!(
            "Change {} on {} of a database. Read by {}: {}",
            counted(*values, "value", "values"),
            counted(*pages, "page", "pages"),
            count(*readers),
            place(database)
        ),
        PropertyDeed::NewProperty { home, seen_by } => {
            let (what, at) = of(home);
            format!("New {what}. The name is seen by {}{at}", count(*seen_by))
        }
        PropertyDeed::ChangeProperty {
            property,
            what,
            home,
            seen_by,
        } => changed(property, what, home, *seen_by),
        PropertyDeed::DeleteProperty {
            property,
            home,
            pages,
        } => format!(
            "Delete a {} and its values on {}. It can be brought back for 30 days: {}",
            of(home).0,
            tagged(*pages),
            named_in(property_name(property), home)
        ),
        PropertyDeed::RestoreProperty {
            property,
            home,
            seen_by,
        } => format!(
            "Bring a deleted {} back, with its values. It is seen by {}: {}",
            of(home).0,
            count(*seen_by),
            named_in(property_name(property), home)
        ),
        PropertyDeed::DeleteOption {
            option,
            property,
            home,
            pages,
        } => format!(
            "For good: an option of a {}, which goes off {}: {} → {}",
            of(home).0,
            tagged(*pages),
            option_name(option),
            named_in(property_name(property), home)
        ),
        PropertyDeed::Column {
            property,
            what,
            database,
            seen_by,
        } => format!(
            "{}. It is seen by {}: {} → {}",
            column(*what),
            count(*seen_by),
            property_name(property),
            place(database)
        ),
        PropertyDeed::NewView { database, seen_by } => format!(
            "New view of a database, for everybody. It is seen by {}: {}",
            count(*seen_by),
            place(database)
        ),
        PropertyDeed::ChangeView {
            view,
            what,
            database,
            seen_by,
        } => format!(
            "{}, for everybody. It is seen by {}{}: {} → {}",
            view_change(*what),
            count(*seen_by),
            now(matches!(what, ViewChange::Rename)),
            view_name(view),
            place(database)
        ),
        PropertyDeed::DeleteView {
            view,
            database,
            seen_by,
        } => format!(
            "For good: a view of a database, for everybody. It is seen by {}: {} → {}",
            count(*seen_by),
            view_name(view),
            place(database)
        ),
        PropertyDeed::MakeDatabase {
            page,
            rows,
            hidden,
            readers,
        } => format!(
            "Turn a page into a database with {}: the pages right below it that you can see{}. There \
             is no way back but moving them out. Read by {}: {}",
            counted(*rows, "row", "rows"),
            and_hidden(*hidden, ""),
            count(*readers),
            place(page)
        ),
    }
}

/// `1 value`, `37 values`.
fn counted(number: u32, one: &str, many: &str) -> String {
    let what = if number == 1 { one } else { many };
    format!("{number} {what}")
}

/// `Set a value on a page. Read by 4 people: Status → Family / Tasks / Order seeds`
fn on_page(what: &str, property: &Label<PropertyName>, page: &Place, readers: Readers) -> String {
    let (property, page) = (property_name(property), place(page));
    format!("{what}. Read by {}: {property} → {page}", count(readers))
}

/// What a property is called in a sentence, and where it is, for one that is new and has no name to show.
fn of(home: &Home) -> (&'static str, String) {
    match home {
        Home::Workspace => ("property of the workspace", String::new()),
        Home::Database(database) => ("column of a database", format!(": {}", place(database))),
    }
}

/// `Status → Family / Tasks`, or the name alone for one of the workspace.
fn named_in(name: String, home: &Home) -> String {
    match home {
        Home::Workspace => name,
        Home::Database(database) => format!("{name} → {}", place(database)),
    }
}

/// ` Now` before the name that something has had, when it gets another one.
fn now(is_renamed: bool) -> &'static str {
    if is_renamed { ". Now" } else { "" }
}

fn changed(
    property: &Label<PropertyName>,
    what: &PropertyChange,
    home: &Home,
    seen_by: Readers,
) -> String {
    let kind = of(home).0;
    let (does, option) = match what {
        PropertyChange::Rename => (format!("Rename a {kind}"), None),
        PropertyChange::Offers => (format!("Change which pages a {kind} offers first"), None),
        PropertyChange::NewOption => (format!("New option of a {kind}"), None),
        PropertyChange::RenameOption(option) => {
            (format!("Rename an option of a {kind}"), Some(option))
        }
        PropertyChange::ColorOption(option) => (
            format!("Change the color of an option of a {kind}"),
            Some(option),
        ),
        PropertyChange::MoveOption(option) => (
            format!("Move an option of a {kind} among the others"),
            Some(option),
        ),
    };
    let is_renamed = matches!(
        what,
        PropertyChange::Rename | PropertyChange::RenameOption(_)
    );
    let option = option.map_or_else(String::new, |option| format!("{} → ", option_name(option)));
    format!(
        "{does}. It is seen by {}{}: {option}{}",
        count(seen_by),
        now(is_renamed),
        named_in(property_name(property), home)
    )
}

fn column(what: ColumnChange) -> &'static str {
    match what {
        ColumnChange::Add => "Make a property of the workspace a column of a database",
        ColumnChange::Move => "Move a column of a database among the others",
        ColumnChange::Remove => {
            "Take a property of the workspace out of the columns of a database. The pages keep \
             their values"
        }
    }
}

fn view_change(what: ViewChange) -> &'static str {
    match what {
        ViewChange::Rename => "Rename a view of a database",
        ViewChange::Setup => "Change what a view of a database shows",
        ViewChange::Move => "Move a view of a database among the others",
    }
}

fn property_name(name: &Label<PropertyName>) -> String {
    words::marked(words::name(name.name.as_str()), name.mark.map(mark))
}

fn option_name(name: &Label<OptionName>) -> String {
    words::marked(words::name(name.name.as_str()), name.mark.map(mark))
}

fn view_name(name: &Label<ViewName>) -> String {
    words::marked(words::name(name.name.as_str()), name.mark.map(mark))
}

#[cfg(test)]
#[path = "properties_tests.rs"]
mod tests;
