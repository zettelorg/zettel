use zettel_api::{PageTitle, SpaceName};
use zettel_db::approval::{Hidden, Tagged};

use super::*;

fn people(people: u32, guests: u32) -> Readers {
    Readers {
        people,
        guests,
        is_public: false,
    }
}

fn plain<T>(name: T) -> Label<T> {
    Label { name, mark: None }
}

fn tasks() -> Place {
    Place {
        space: Some(plain(SpaceName::try_from("Family".to_owned()).unwrap())),
        is_cut: false,
        titles: vec![plain(PageTitle::try_from("Tasks".to_owned()).unwrap())],
    }
}

fn a_row() -> Place {
    let mut place = tasks();
    let title = PageTitle::try_from("Order seeds".to_owned()).unwrap();
    place.titles.push(plain(title));
    place
}

/// A name that tries to look like a place: the arrow is ours alone.
fn status() -> Label<PropertyName> {
    plain(PropertyName::try_from("Status → Family".to_owned()).unwrap())
}

fn waiting() -> Label<OptionName> {
    plain(OptionName::try_from("Waiting".to_owned()).unwrap())
}

fn board() -> Label<ViewName> {
    plain(ViewName::try_from("Board".to_owned()).unwrap())
}

fn some_pages(seen: u32, hidden: Hidden) -> Tagged {
    Tagged {
        seen,
        trashed: 0,
        hidden,
    }
}

#[test]
fn a_value_is_named_by_its_property_and_its_page() {
    let (property, on, readers) = (status(), a_row(), people(4, 1));
    let set = PropertyDeed::SetValue {
        property: property.clone(),
        on: on.clone(),
        readers,
    };
    let says = "Set a value on a page. Read by 4 people, 1 of them a guest: Status Family → Family / \
                Tasks / Order seeds";
    assert_eq!(properties(&set), says);
    let clear = PropertyDeed::ClearValue {
        property,
        on,
        readers: people(1, 0),
    };
    let says =
        "Empty a value on a page. Read by 1 person: Status Family → Family / Tasks / Order seeds";
    assert_eq!(properties(&clear), says);
    let many = PropertyDeed::SetValues {
        values: 37,
        pages: 12,
        database: tasks(),
        readers: people(4, 0),
    };
    let says = "Change 37 values on 12 pages of a database. Read by 4 people: Family / Tasks";
    assert_eq!(properties(&many), says);
    let one = PropertyDeed::SetValues {
        values: 1,
        pages: 1,
        database: tasks(),
        readers: people(1, 0),
    };
    let says = "Change 1 value on 1 page of a database. Read by 1 person: Family / Tasks";
    assert_eq!(properties(&one), says);
}

#[test]
fn a_property_says_whose_it_is() {
    let seen_by = people(4, 0);
    let in_tasks = || Home::Database(tasks());
    let change = |what, home| PropertyDeed::ChangeProperty {
        property: status(),
        what,
        home,
        seen_by,
    };
    for (deed, says) in [
        (
            PropertyDeed::NewProperty {
                home: Home::Workspace,
                seen_by,
            },
            "New property of the workspace. The name is seen by 4 people",
        ),
        (
            PropertyDeed::NewProperty {
                home: in_tasks(),
                seen_by,
            },
            "New column of a database. The name is seen by 4 people: Family / Tasks",
        ),
        (
            change(PropertyChange::Rename, Home::Workspace),
            "Rename a property of the workspace. It is seen by 4 people. Now: Status Family",
        ),
        (
            change(PropertyChange::Rename, in_tasks()),
            "Rename a column of a database. It is seen by 4 people. Now: Status Family → Family / Tasks",
        ),
        (
            change(PropertyChange::Offers, in_tasks()),
            "Change which pages a column of a database offers first. It is seen by 4 people: Status \
             Family → Family / Tasks",
        ),
        (
            change(PropertyChange::NewOption, in_tasks()),
            "New option of a column of a database. It is seen by 4 people: Status Family → Family / \
             Tasks",
        ),
        (
            change(PropertyChange::RenameOption(waiting()), in_tasks()),
            "Rename an option of a column of a database. It is seen by 4 people. Now: Waiting → \
             Status Family → Family / Tasks",
        ),
        (
            change(PropertyChange::ColorOption(waiting()), Home::Workspace),
            "Change the color of an option of a property of the workspace. It is seen by 4 people: \
             Waiting → Status Family",
        ),
        (
            change(PropertyChange::MoveOption(waiting()), in_tasks()),
            "Move an option of a column of a database among the others. It is seen by 4 people: \
             Waiting → Status Family → Family / Tasks",
        ),
    ] {
        assert_eq!(properties(&deed), says);
    }
}

#[test]
fn what_is_deleted_says_how_many_pages_lose_it() {
    for (deed, says) in [
        (
            PropertyDeed::DeleteProperty {
                property: status(),
                home: Home::Database(tasks()),
                pages: some_pages(212, Hidden::FromThePerson),
            },
            "Delete a column of a database and its values on 212 of the pages that you can see, and \
             some that you cannot see. It can be brought back for 30 days: Status Family → Family / \
             Tasks",
        ),
        (
            PropertyDeed::DeleteProperty {
                property: status(),
                home: Home::Workspace,
                pages: some_pages(3, Hidden::Nothing),
            },
            "Delete a property of the workspace and its values on 3 of the pages that you can see. It \
             can be brought back for 30 days: Status Family",
        ),
        (
            PropertyDeed::RestoreProperty {
                property: status(),
                home: Home::Database(tasks()),
                seen_by: people(4, 0),
            },
            "Bring a deleted column of a database back, with its values. It is seen by 4 people: \
             Status Family → Family / Tasks",
        ),
        (
            PropertyDeed::DeleteOption {
                option: waiting(),
                property: status(),
                home: Home::Database(tasks()),
                pages: some_pages(18, Hidden::FromTheProgram),
            },
            "For good: an option of a column of a database, which goes off 18 of the pages that you \
             can see, and some that this token cannot see: Waiting → Status Family → Family / Tasks",
        ),
    ] {
        assert_eq!(properties(&deed), says);
    }
}

#[test]
fn a_database_says_that_everybody_sees_it_alike() {
    let (database, seen_by) = (tasks, people(4, 0));
    let column = |what| PropertyDeed::Column {
        property: status(),
        what,
        database: database(),
        seen_by,
    };
    let view = |what| PropertyDeed::ChangeView {
        view: board(),
        what,
        database: database(),
        seen_by,
    };
    for (deed, says) in [
        (
            column(ColumnChange::Add),
            "Make a property of the workspace a column of a database. It is seen by 4 people: Status \
             Family → Family / Tasks",
        ),
        (
            column(ColumnChange::Move),
            "Move a column of a database among the others. It is seen by 4 people: Status Family → \
             Family / Tasks",
        ),
        (
            column(ColumnChange::Remove),
            "Take a property of the workspace out of the columns of a database. The pages keep their \
             values. It is seen by 4 people: Status Family → Family / Tasks",
        ),
        (
            PropertyDeed::NewView {
                database: database(),
                seen_by,
            },
            "New view of a database, for everybody. It is seen by 4 people: Family / Tasks",
        ),
        (
            view(ViewChange::Rename),
            "Rename a view of a database, for everybody. It is seen by 4 people. Now: Board → Family / \
             Tasks",
        ),
        (
            view(ViewChange::Setup),
            "Change what a view of a database shows, for everybody. It is seen by 4 people: Board → \
             Family / Tasks",
        ),
        (
            view(ViewChange::Move),
            "Move a view of a database among the others, for everybody. It is seen by 4 people: Board \
             → Family / Tasks",
        ),
        (
            PropertyDeed::DeleteView {
                view: board(),
                database: database(),
                seen_by,
            },
            "For good: a view of a database, for everybody. It is seen by 4 people: Board → Family / \
             Tasks",
        ),
        (
            PropertyDeed::MakeDatabase {
                page: database(),
                rows: 40,
                hidden: Hidden::FromThePerson,
                readers: people(4, 1),
            },
            "Turn a page into a database with 40 rows: the pages right below it that you can see, and \
             some that you cannot see. There is no way back but moving them out. Read by 4 people, 1 of \
             them a guest: Family / Tasks",
        ),
        (
            PropertyDeed::MakeDatabase {
                page: database(),
                rows: 1,
                hidden: Hidden::Nothing,
                readers: people(1, 0),
            },
            "Turn a page into a database with 1 row: the pages right below it that you can see. There is \
             no way back but moving them out. Read by 1 person: Family / Tasks",
        ),
    ] {
        assert_eq!(properties(&deed), says);
    }
}
