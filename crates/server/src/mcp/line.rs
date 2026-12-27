//! What a change does, in one line that a person approves. The database finds out what it does, in the
//! transaction that does it, and here are the words.
//!
//! What happens comes first, then people, then numbers, and what somebody else has written comes last. Two
//! places are separated by an arrow, which no title keeps (`zettel_mcp::words`).

use zettel_api::{AccessLevel, GroupName, SharingMode, SpaceName, TagName, WorkspaceRole};
use zettel_db::Scope;
use zettel_db::approval::{
    Approver, Change, Deed, Hidden, InGroup, Label, Mark, Named, Opens, Place, Readers, Returned,
    Shift, Tagged, Thing, Who,
};
use zettel_db::body::Beginning;
use zettel_doc::blocks::Extent;
use zettel_mcp::{Approval, words};

/// Asks for every change whether its line is the one that was approved.
#[derive(Debug)]
struct Line(Approval);

impl Approver for Line {
    fn approves(&self, deed: &Deed) -> bool {
        self.0.covers(line(deed))
    }

    fn look_of_title(&self, title: &str) -> String {
        words::title(title)
    }

    fn look_of_name(&self, name: &str) -> String {
        words::name(name)
    }
}

/// The same caller, whose changes go through only if `approval` covers them.
pub(crate) fn asking(scope: Scope, approval: &Approval) -> Scope {
    scope.asking(std::sync::Arc::new(Line(approval.clone())))
}

fn line(deed: &Deed) -> String {
    match deed {
        Deed::Write { to, readers } => {
            let who = (readers.people, readers.guests, readers.is_public);
            words::writes_to(&place(to), who)
        }
        Deed::Rewrite {
            page,
            extent,
            readers,
        } => format!(
            "{}. Read by {}. Page: {}",
            rewritten(*extent),
            count(*readers),
            place(page)
        ),
        Deed::Recover {
            page,
            with,
            readers,
        } => format!(
            "{}. Read by {}. Page: {}",
            recovered(*with),
            count(*readers),
            place(page)
        ),
        Deed::CopyFiles {
            count: files,
            from,
            to,
            readers,
        } => format!(
            "Copy {files} file{}. Read by {}. Page: {} → {}",
            if *files == 1 { "" } else { "s" },
            count(*readers),
            place(from),
            place(to)
        ),
        Deed::Copy {
            from,
            left_out,
            to,
            readers,
        } => format!(
            "Copy{}{}. Read by {}. Page: {} → {}",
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
        Deed::Move {
            page,
            to,
            readers,
            only_below,
        } => to_another_place("Move", page, (readers, *only_below), to),
        Deed::Restore {
            page,
            to,
            readers,
            only_below,
        } => to_another_place("Out of the trash", page, (readers, *only_below), to),
        Deed::Trash { page, readers } => format!(
            "To the trash{}. Read by {}. Page: {}",
            along(page),
            count(*readers),
            place(&page.place)
        ),
        Deed::DeletePage {
            page,
            keeps_some,
            readers,
        } => format!(
            "For good{}{}. Read by {}. Page: {}",
            along(page),
            if *keeps_some {
                "; some that you cannot fully access are kept"
            } else {
                ""
            },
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
            match person {
                // It is said already.
                Who::Person { .. } if is_about_one(readers) => count_change(readers),
                Who::Person { .. } | Who::Group { .. } | Who::Everyone => change(readers),
            },
            thing(on),
            place(&on.place)
        ),
        Deed::ChangeList { to, page, readers } => format!(
            "{}. {}. {}: {}",
            match to {
                SharingMode::Restricted => "Restrict to its own people",
                SharingMode::Inherited => "Share with whoever reads what it is in, and nobody else",
                SharingMode::Extended =>
                    "Share with whoever reads what it is in, and its own people",
            },
            if (readers.more.who.people, readers.less.who.people) == (0, 0) {
                format!("Nobody can do more or less. {}", change(readers))
            } else {
                change(readers)
            },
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
            space_name(name)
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
            group_name(group)
        ),
        Deed::ChangeRole {
            who: person,
            to,
            opens,
            returned,
        } => format!(
            "{} will be {}{}{}",
            who(person),
            role(*to),
            pages(*opens),
            returned.map(no_longer_in).unwrap_or_default()
        ),
        Deed::RebuildSearch => {
            "Make the search index of the whole workspace anew. No page is changed".to_owned()
        }
        Deed::RenameTag { tag, seen_by } => format!(
            "Rename a tag. The name is seen by {}. Now: {}",
            count(*seen_by),
            tag_name(tag)
        ),
        Deed::ColorTag { tag, seen_by } => format!(
            "Change the color of a tag. It is seen by {}: {}",
            count(*seen_by),
            tag_name(tag)
        ),
        Deed::DeleteTag { tag, pages } => format!(
            "For good: a tag, which goes off {}: {}",
            tagged(*pages),
            tag_name(tag)
        ),
        Deed::TagPage { tag, to, readers } => tag_on_page("Put a tag on a page", tag, to, *readers),
        Deed::UntagPage { tag, from, readers } => {
            tag_on_page("Take a tag off a page", tag, from, *readers)
        }
    }
}

/// `Change the text of a page of 120 blocks: 1 changed, 10 removed, and 312 characters are gone`
fn rewritten(extent: Extent) -> String {
    let Extent {
        blocks,
        changed,
        moved,
        gone,
        new,
        letters_gone,
        comments_gone,
        led_elsewhere,
        links_new,
        others_named,
        files_exchanged,
        things_gone,
        formatted,
    } = extent;
    let page = match blocks {
        1 => "a page of 1 block".to_owned(),
        blocks => format!("a page of {blocks} blocks"),
    };
    let parts = [
        (changed, "changed"),
        (gone, "removed"),
        (moved, "moved"),
        (new, "added"),
    ];
    let parts: Vec<_> = parts
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, what)| format!("{count} {what}"))
        .collect();
    if parts.is_empty() {
        return format!("Change nothing in the text of {page}");
    }
    // What the numbers before say little about. Whoever reads none of these knows that there is only more text.
    let more = [
        (letters_gone, "character is gone", "characters are gone"),
        (comments_gone, "comment is gone", "comments are gone"),
        (
            things_gone,
            "mention, link or file is gone",
            "mentions, links or files are gone",
        ),
        (
            led_elsewhere,
            "block has a link that leads elsewhere",
            "blocks have links that lead elsewhere",
        ),
        (links_new, "link is added", "links are added"),
        (
            others_named,
            "block names another person",
            "blocks name other people",
        ),
        (
            files_exchanged,
            "block has another picture or file",
            "blocks have other pictures or files",
        ),
        (
            formatted,
            "block is formatted differently",
            "blocks are formatted differently",
        ),
    ];
    let more = more.into_iter().map(|(count, one, many)| match count {
        0 => String::new(),
        1 => format!(", and 1 {one}"),
        count => format!(", and {count} {many}"),
    });
    let more: String = more.collect();
    format!("Change the text of {page}: {}{more}", parts.join(", "))
}

fn recovered(with: Beginning) -> String {
    match with {
        Beginning::Empty => "Begin a damaged page again without any text".to_owned(),
        Beginning::AsItWas(at) => format!(
            "Begin a damaged page again with its text of {}",
            words::to_the_second(at)
        ),
    }
}

/// `Put a tag on a page. Read by 4 people: Soup → Family / Recipes`
fn tag_on_page(what: &str, tag: &Label<TagName>, page: &Place, readers: Readers) -> String {
    let (tag, page) = (tag_name(tag), place(page));
    format!("{what}. Read by {}: {tag} → {page}", count(readers))
}

/// `3 of the pages that you can see, 1 of them in the trash, and some that you cannot see`
fn tagged(pages: Tagged) -> String {
    let trashed = match pages.trashed {
        0 => String::new(),
        trashed => format!(", {trashed} of them in the trash"),
    };
    let hidden = and_hidden(pages.hidden, "");
    format!(
        "{} of the pages that you can see{trashed}{hidden}",
        pages.seen
    )
}

fn place(place: &Place) -> String {
    let titles = place.titles.iter();
    let titles = titles.map(|title| (title.name.as_str(), title.mark.map(mark)));
    let space = place.space.as_ref();
    let space = space.map(|space| (space.name.as_str(), space.mark.map(mark)));
    words::place(space, place.is_cut, titles)
}

fn mark(mark: Mark) -> words::Mark {
    match mark {
        Mark::Twin { nth, of, made } => words::Mark::Twin { nth, of, made },
        Mark::Made(made) => words::Mark::Made(made),
    }
}

fn space_name(name: &Label<SpaceName>) -> String {
    words::marked(words::title(name.name.as_str()), name.mark.map(mark))
}

fn group_name(name: &Label<GroupName>) -> String {
    words::marked(words::name(name.name.as_str()), name.mark.map(mark))
}

fn tag_name(name: &Label<TagName>) -> String {
    words::marked(words::name(name.name.as_str()), name.mark.map(mark))
}

fn count(readers: Readers) -> String {
    words::readers(readers.people, readers.guests, readers.is_public)
}

/// `, and 3 below, and some below that you cannot see`. How many those are is said to nobody.
fn along(thing: &Thing) -> String {
    let below = match thing.below {
        0 => String::new(),
        below => format!(", and {below} below"),
    };
    below + &and_hidden(thing.hidden, " below")
}

/// `, and some below that you cannot see`
fn and_hidden(hidden: Hidden, place: &str) -> String {
    let who = match hidden {
        Hidden::Nothing => return String::new(),
        Hidden::FromThePerson => "you",
        Hidden::FromTheProgram => "this token",
    };
    format!(", and some{place} that {who} cannot see")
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

fn to_another_place(
    what: &str,
    page: &Thing,
    (readers, only_below): (&Change, Readers),
    to: &Place,
) -> String {
    format!(
        "{what}{}. {}{}. Page: {} → {}",
        along(page),
        change(readers),
        others(only_below),
        place(&page.place),
        place(to)
    )
}

/// `. 1 person, a guest, reads only something below it`
fn others(readers: Readers) -> String {
    let who = and_then(readers);
    match readers.people {
        0 => String::new(),
        1 => format!(". {who} reads only something below it"),
        _ => format!(". {who} read only something below it"),
    }
}

/// `. Their private space is theirs alone again: 2 people, and you are one of them, have no access any more`
fn no_longer_in(returned: Returned) -> String {
    let who = match (returned.from.people, returned.from_the_caller) {
        (1, true) => "you have".to_owned(),
        (_, true) => format!("{}, and you are one of them, have", count(returned.from)),
        (1, false) => format!("{} has", and_then(returned.from)),
        (_, false) => format!("{} have", and_then(returned.from)),
    };
    format!(". Their private space is theirs alone again: {who} no access to it any more")
}

/// The number of people where the sentence goes on after it.
fn and_then(readers: Readers) -> String {
    let comma = if readers.guests == 0 && !readers.is_public {
        ""
    } else {
        ","
    };
    format!("{}{comma}", count(readers))
}

/// `Readers: 4 → 5, 1 a guest. 3 people can do more: 2 edit, 1 full access`: how many read it, and what becomes
/// of what they can do.
fn change(readers: &Change) -> String {
    let more = shift("more", &readers.more);
    let less = shift("less", &readers.less);
    count_change(readers) + &more + &less
}

/// `Readers: 4 → 5, 1 a guest`, or `Read by 4 people` if they are as many as before. Whether anybody else reads it
/// is said in either case.
fn count_change(readers: &Change) -> String {
    let (before, after) = (readers.before, readers.after);
    let no_longer = if before.is_public && !after.is_public {
        format!(", and no longer by {}", words::ANYBODY)
    } else {
        String::new()
    };
    if before.people == after.people {
        return format!("Read by {}{no_longer}", count(after));
    }
    let guests = match after.guests {
        0 => String::new(),
        1 => ", 1 a guest".to_owned(),
        guests => format!(", {guests} guests"),
    };
    let anybody = if after.is_public {
        format!(", and {}", words::ANYBODY)
    } else {
        no_longer
    };
    format!(
        "Readers: {} → {}{guests}{anybody}",
        before.people, after.people
    )
}

fn is_about_one(readers: &Change) -> bool {
    let (more, less) = (readers.more.who.people, readers.less.who.people);
    more.saturating_add(less) <= 1
}

/// `. 3 people can do more: 2 edit, 1 full access`
fn shift(what: &str, shift: &Shift) -> String {
    if shift.who.people == 0 {
        return String::new();
    }
    let who = and_then(shift.who);
    let to = shift.to.iter().map(|(level, people)| {
        let level = match level {
            None => "no access",
            Some(AccessLevel::View) => "view",
            Some(AccessLevel::Comment) => "comment",
            Some(AccessLevel::Edit) => "edit",
            Some(AccessLevel::Full) => "full access",
        };
        format!("{people} {level}")
    });
    format!(
        ". {who} can do {what}: {}",
        to.collect::<Vec<_>>().join(", ")
    )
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
            format!("{} (group of {})", group_name(name), count(*people))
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

/// `. Of the pages that you can see, they open 12 more, and can do more with 3`
fn pages(opens: Opens) -> String {
    let parts = [
        (opens.new, "open", "more"),
        (opens.gone, "open", "fewer"),
        (opens.more, "can do more with", "that they can open now"),
        (opens.less, "can do less with", "that they can open now"),
    ];
    let parts = parts.into_iter().filter(|(count, _, _)| *count > 0);
    let parts: Vec<_> = parts
        .map(|(count, does, what)| format!("{does} {count} {what}"))
        .collect();
    if parts.is_empty() {
        return ". Of the pages that you can see, they open the same as now, and can do the same"
            .to_owned();
    }
    format!(
        ". Of the pages that you can see, they {}",
        parts.join(", and ")
    )
}

fn in_group(what: &str, change: &InGroup) -> String {
    format!(
        "{} {what}, then of {}{}. Group: {}",
        who(&change.who),
        count(change.people),
        pages(change.opens),
        group_name(&change.group)
    )
}

/// What happens, and which name there is now.
fn named(of: &Named) -> (&'static str, String) {
    let now = |name: String| format!(". Now: {name}");
    match of {
        Named::Workspace(name) => ("Rename the workspace", now(words::title(name.as_str()))),
        Named::Group(name) => ("Rename a group", now(group_name(name))),
        Named::NewGroup => ("New group", String::new()),
        Named::NewTag => ("New tag", String::new()),
    }
}

#[cfg(test)]
#[path = "line_tests.rs"]
mod tests;
