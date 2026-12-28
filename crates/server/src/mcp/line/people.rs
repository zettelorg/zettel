//! How many people read something, before and after.

use zettel_api::AccessLevel;
use zettel_db::approval::{Change, Readers, Shift};
use zettel_tools::words;

pub(super) fn count(readers: Readers) -> String {
    words::readers(readers.people, readers.guests, readers.is_public)
}

/// The number of people where the sentence goes on after it.
pub(super) fn and_then(readers: Readers) -> String {
    let comma = if readers.guests == 0 && !readers.is_public {
        ""
    } else {
        ","
    };
    format!("{}{comma}", count(readers))
}

/// `Readers: 4 → 5, 1 a guest. 3 people can do more: 2 edit, 1 full access`: how many read it, and what becomes
/// of what they can do.
pub(super) fn change(readers: &Change) -> String {
    let more = shift("more", &readers.more);
    let less = shift("less", &readers.less);
    count_change(readers) + &more + &less
}

/// `Readers: 4 → 5, 1 a guest`, or `Read by 4 people` if they are as many as before. Whether anybody else reads it
/// is said in either case.
pub(super) fn count_change(readers: &Change) -> String {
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

pub(super) fn is_about_one(readers: &Change) -> bool {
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
