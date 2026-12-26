//! What a change does, in one line that a person approves. The database finds out what it does, in the
//! transaction that does it, and here are the words.
//!
//! What happens comes first, then people, then numbers, and what somebody else has written comes last. Two
//! places are separated by an arrow, which no title keeps (`zettel_mcp::words`).

use zettel_api::{AccessLevel, SharingMode, WorkspaceRole};
use zettel_db::Scope;
use zettel_db::approval::{
    Approver, Change, Deed, InGroup, Named, Opens, Place, Readers, Thing, Who,
};
use zettel_mcp::{Approval, words};

/// Asks for every change whether its line is the one that was approved.
#[derive(Debug)]
struct Line(Approval);

impl Approver for Line {
    fn approves(&self, deed: &Deed) -> bool {
        self.0.covers(line(deed))
    }
}

/// The same caller, whose changes go through only if `approval` covers them.
pub(crate) fn asking(scope: Scope, approval: &Approval) -> Scope {
    scope.asking(std::sync::Arc::new(Line(approval.clone())))
}

fn line(deed: &Deed) -> String {
    match deed {
        Deed::Write { to, readers } => {
            words::writes_to(&place(to), (readers.people, readers.guests))
        }
        Deed::Copy {
            from,
            left_out,
            to,
            readers,
        } => format!(
            "Copy{}{}. Read by {}: {} → {}",
            along(from),
            some(
                *left_out,
                "restricted below it is left out",
                "restricted below it are left out"
            ),
            count(*readers),
            place(&from.place),
            place(to)
        ),
        Deed::Move { page, to, readers } => to_another_place("Move", page, *readers, to),
        Deed::Restore { page, to, readers } => {
            to_another_place("Out of the trash", page, *readers, to)
        }
        Deed::Trash { page, readers } => format!(
            "To the trash{}. Read by {}: {}",
            along(page),
            count(*readers),
            place(&page.place)
        ),
        Deed::DeletePage {
            page,
            kept,
            readers,
        } => format!(
            "For good{}{}. Read by {}: {}",
            along(page),
            some(
                *kept,
                "you cannot fully access is kept",
                "you cannot fully access are kept"
            ),
            count(*readers),
            place(&page.place)
        ),
        Deed::Share {
            who: person,
            before,
            after,
            on,
            readers,
        } => format!(
            "{} will {}; now {}. {}. {}: {}",
            who(person),
            may(*after, "have no access"),
            has(*before),
            change(*readers),
            thing(on),
            place(&on.place)
        ),
        Deed::ChangeList { to, page, readers } => format!(
            "{}. {}. {}. {}: {}",
            match to {
                SharingMode::Restricted => "Restrict to its own people",
                SharingMode::Inherited => "Share with whoever reads what it is in, and nobody else",
                SharingMode::Extended =>
                    "Share with whoever reads what it is in, and its own people",
            },
            losses(*readers),
            change(*readers),
            thing(page),
            place(&page.place)
        ),
        Deed::NewSpace {
            name,
            everyone,
            readers,
        } => format!(
            "New space, where everyone but guests will {}. Read by {}: {}",
            may(*everyone, "have no access"),
            count(*readers),
            words::title(name.as_str())
        ),
        Deed::DeleteSpace { name, readers } => format!(
            "For good: a space without pages. Read by {}: {}",
            count(*readers),
            words::title(name.as_str())
        ),
        Deed::Name { of, seen_by } => {
            let (what, now) = named(of);
            format!("{what}. The name is seen by {}{now}", count(*seen_by))
        }
        Deed::JoinGroup(change) => in_group("will be in a group", change),
        Deed::LeaveGroup(change) => in_group("will leave a group", change),
        Deed::DeleteGroup {
            group,
            people,
            shared,
        } => format!(
            "For good: a group of {}, which opens {shared} of the pages and spaces that you can see: {}",
            count(*people),
            words::title(group.as_str())
        ),
        Deed::ChangeRole {
            who: person,
            to,
            opens,
        } => format!("{} will be {}{}", who(person), role(*to), pages(*opens)),
    }
}

fn place(place: &Place) -> String {
    let titles = place.titles.iter().map(|title| title.as_str());
    let space = place.space.as_ref().map(|space| space.as_str());
    words::place(space, place.is_cut, titles)
}

fn count(readers: Readers) -> String {
    words::readers(readers.people, readers.guests)
}

/// `, and 3 below (1 hidden from you)`
fn along(thing: &Thing) -> String {
    let below = match thing.below {
        0 => return String::new(),
        below => format!(", and {below} below"),
    };
    match thing.hidden {
        0 => below,
        hidden => format!("{below} ({hidden} hidden from you)"),
    }
}

/// `; 2 <many>`, or nothing for none.
fn some(number: u32, one: &str, many: &str) -> String {
    match number {
        0 => String::new(),
        1 => format!("; 1 {one}"),
        number => format!("; {number} {many}"),
    }
}

fn thing(on: &Thing) -> String {
    let what = if on.place.titles.is_empty() {
        "Space"
    } else {
        "Page"
    };
    format!("{what}{}", along(on))
}

fn to_another_place(what: &str, page: &Thing, readers: Change, to: &Place) -> String {
    format!(
        "{what}{}. {}: {} → {}",
        along(page),
        change(readers),
        place(&page.place),
        place(to)
    )
}

/// `Readers: 4 → 5, 1 a guest`, or `Read by 4 people` if they are the same as before.
fn change(readers: Change) -> String {
    let Change {
        before,
        after,
        gain,
        lose,
    } = readers;
    if (gain.people, lose.people) == (0, 0) {
        return format!("Read by {}", count(after));
    }
    let guests = match after.guests {
        0 => String::new(),
        1 => ", 1 a guest".to_owned(),
        guests => format!(", {guests} guests"),
    };
    // The two numbers do not say it when some go and others come.
    let new = match (gain.people, lose.people) {
        (0, _) | (_, 0) => String::new(),
        (new, _) => format!(", {new} new"),
    };
    let (before, after) = (before.people, after.people);
    format!("Readers: {before} → {after}{guests}{new}")
}

fn losses(readers: Change) -> String {
    let (gain, lose) = (count(readers.gain), count(readers.lose));
    match (readers.gain.people, readers.lose.people) {
        (0, 0) => "Nobody gains or loses access".to_owned(),
        (0, _) => format!("Loses access: {lose}"),
        (_, 0) => format!("Gains access: {gain}"),
        (_, _) => format!("Loses access: {lose}. Gains access: {gain}"),
    }
}

fn who(who: &Who) -> String {
    match who {
        Who::Everyone => "Everyone but guests".to_owned(),
        Who::Person { name, email, role } => {
            let role = match role {
                WorkspaceRole::Guest => "guest",
                WorkspaceRole::Member => "member",
                WorkspaceRole::Admin => "admin",
                WorkspaceRole::Owner => "owner",
            };
            let (name, email) = (words::name(name.as_str()), words::title(email.as_str()));
            format!("{name} ({role}, {email})")
        }
        Who::Group { name, people } => {
            format!(
                "{} (group of {})",
                words::name(name.as_str()),
                count(*people)
            )
        }
    }
}

fn may(level: Option<AccessLevel>, nothing: &str) -> String {
    let word = match level {
        None => nothing,
        Some(AccessLevel::View) => "be able to view",
        Some(AccessLevel::Comment) => "be able to comment",
        Some(AccessLevel::Edit) => "be able to edit",
        Some(AccessLevel::Full) => "have full access, and can share and delete",
    };
    word.to_owned()
}

fn has(level: Option<AccessLevel>) -> &'static str {
    match level {
        None => "has no access",
        Some(AccessLevel::View) => "can view",
        Some(AccessLevel::Comment) => "can comment",
        Some(AccessLevel::Edit) => "can edit",
        Some(AccessLevel::Full) => "has full access",
    }
}

fn role(role: WorkspaceRole) -> &'static str {
    match role {
        WorkspaceRole::Guest => "a guest",
        WorkspaceRole::Member => "a member",
        WorkspaceRole::Admin => "an admin, who manages people, groups and spaces",
        WorkspaceRole::Owner => "an owner, who can do everything",
    }
}

/// `. Of the pages that you can see, they open 12 more`
fn pages(opens: Opens) -> String {
    let change = match (opens.more, opens.fewer) {
        (0, 0) => "the same as now".to_owned(),
        (more, 0) => format!("{more} more"),
        (0, fewer) => format!("{fewer} fewer"),
        (more, fewer) => format!("{more} more and {fewer} fewer"),
    };
    format!(". Of the pages that you can see, they open {change}")
}

fn in_group(what: &str, change: &InGroup) -> String {
    format!(
        "{} {what}, then of {}{}. Group: {}",
        who(&change.who),
        count(change.people),
        pages(change.opens),
        words::title(change.group.as_str())
    )
}

/// What happens, and which name there is now.
fn named(of: &Named) -> (&'static str, String) {
    let now = |name: &str| format!(". Now: {}", words::title(name));
    match of {
        Named::Workspace(name) => ("Rename the workspace", now(name.as_str())),
        Named::Group(name) => ("Rename a group", now(name.as_str())),
        Named::NewGroup => ("New group", String::new()),
    }
}

#[cfg(test)]
mod tests {
    use zettel_api::{DisplayName, EmailAddress, GroupName, PageTitle, SpaceName};

    use super::*;

    fn people(people: u32, guests: u32) -> Readers {
        Readers { people, guests }
    }

    fn at(space: &str, titles: &[&str]) -> Place {
        let title = |title: &&str| PageTitle::try_from((*title).to_owned()).unwrap();
        Place {
            space: Some(SpaceName::try_from(space.to_owned()).unwrap()),
            is_cut: false,
            titles: titles.iter().map(title).collect(),
        }
    }

    fn page(below: u32, hidden: u32) -> Thing {
        Thing {
            place: at("Family", &["Recipes"]),
            below,
            hidden,
        }
    }

    /// Before, after, those who come and those who go.
    fn from_to(numbers: [(u32, u32); 4]) -> Change {
        let [before, after, gain, lose] = numbers.map(|(all, guests)| people(all, guests));
        Change {
            before,
            after,
            gain,
            lose,
        }
    }

    #[test]
    fn numbers_never_hide_who_comes() {
        for (readers, says) in [
            ([(4, 0), (4, 0), (0, 0), (0, 0)], "Read by 4 people"),
            (
                [(4, 0), (5, 1), (1, 1), (0, 0)],
                "Readers: 4 → 5, 1 a guest",
            ),
            ([(4, 1), (6, 3), (2, 2), (0, 0)], "Readers: 4 → 6, 3 guests"),
            ([(5, 1), (4, 0), (0, 0), (1, 1)], "Readers: 5 → 4"),
            (
                [(4, 0), (4, 1), (3, 1), (3, 0)],
                "Readers: 4 → 4, 1 a guest, 3 new",
            ),
        ] {
            assert_eq!(change(from_to(readers)), says);
        }
        for (readers, says) in [
            (
                [(4, 0), (4, 0), (0, 0), (0, 0)],
                "Nobody gains or loses access",
            ),
            (
                [(4, 0), (5, 1), (1, 1), (0, 0)],
                "Gains access: 1 person, a guest",
            ),
            ([(4, 0), (1, 0), (0, 0), (3, 0)], "Loses access: 3 people"),
            (
                [(4, 0), (4, 1), (3, 1), (3, 0)],
                "Loses access: 3 people. Gains access: 3 people, 1 of them a guest",
            ),
        ] {
            assert_eq!(losses(from_to(readers)), says);
        }
    }

    #[test]
    fn what_goes_along_and_what_stays_is_counted() {
        for (below, hidden, says) in [
            (0, 0, "To the trash. Read by 1 person: Family / Recipes"),
            (
                3,
                0,
                "To the trash, and 3 below. Read by 1 person: Family / Recipes",
            ),
            (
                3,
                2,
                "To the trash, and 3 below (2 hidden from you). Read by 1 person: Family / Recipes",
            ),
        ] {
            let deed = Deed::Trash {
                page: page(below, hidden),
                readers: people(1, 0),
            };
            assert_eq!(line(&deed), says);
        }
        let deed = Deed::DeletePage {
            page: page(12, 0),
            kept: 2,
            readers: people(3, 0),
        };
        assert_eq!(
            line(&deed),
            "For good, and 12 below; 2 you cannot fully access are kept. Read by 3 people: Family / Recipes"
        );
        let deed = Deed::Copy {
            from: page(2, 0),
            left_out: 1,
            to: at("Garden", &[]),
            readers: people(3, 1),
        };
        assert_eq!(
            line(&deed),
            "Copy, and 2 below; 1 restricted below it is left out. Read by 3 people, 1 of them a guest: \
             Family / Recipes → Garden"
        );
    }

    /// Everybody chooses their own name, and somebody else has named every group and page.
    #[test]
    fn no_name_can_say_something_else() {
        let name = "Mum (owner, mum@example.org) → x: \u{202e}\"yes\"";
        let person = Who::Person {
            name: DisplayName::try_from("Mum (owner, mum@example.org)".to_owned()).unwrap(),
            email: EmailAddress::try_from("gus@example.org".to_owned()).unwrap(),
            role: WorkspaceRole::Guest,
        };
        let said = who(&person);
        assert!(said.ends_with(" (guest, gus@example.org)"), "{said}");
        assert_eq!(said.matches('(').count(), 1, "{said}");
        let group = Who::Group {
            name: GroupName::try_from("Family (group of 1 person)".to_owned()).unwrap(),
            people: people(9, 2),
        };
        let said = who(&group);
        assert!(
            said.ends_with(" (group of 9 people, 2 of them guests)"),
            "{said}"
        );
        assert_eq!(said.matches('(').count(), 1, "{said}");
        assert_eq!(words::title(name).matches(['→', '\u{202e}']).count(), 0);
    }

    #[test]
    fn a_role_says_what_it_opens() {
        for (more, fewer, says) in [
            (0, 0, "the same as now"),
            (3, 0, "3 more"),
            (0, 2, "2 fewer"),
            (3, 2, "3 more and 2 fewer"),
        ] {
            let said = pages(Opens { more, fewer });
            assert_eq!(
                said,
                format!(". Of the pages that you can see, they open {says}")
            );
        }
    }
}
