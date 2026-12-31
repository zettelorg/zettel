//! What `zettel verify` says: numbers and ids, and never a title or a name.

use std::fmt::Write as _;

use zettel_db::body::Damage;
use zettel_db::comments::{CommentDamage, DamagedComment};
use zettel_db::databases::DamagedDatabase;
use zettel_db::files::{BlobDamage, FilePlace};
use zettel_db::public::ClosedAddress;
use zettel_server::verify::{Disk, News, Sealed, UnderAnOldKey, Verified};

/// What to do about a key that does not open. Nothing of the key is said, and not what the connection is called.
pub(super) const KEYS_DO_NOT_OPEN: &str = "A key that does not open was sealed with another ZETTEL_SECRET_KEY than \
                                           the one that is set here, or it is not what was stored.\nPut the \
                                           secret key that the server had when the key was entered into \
                                           ZETTEL_SECRET_KEY_BEFORE, or enter the key again under Server admin, Assistant. No page and no file is lost by it.\n";

/// What to do about the address of a public link that does not open. The link is not lost.
const ADDRESSES_DO_NOT_OPEN: &str = "An address that does not open was sealed with another \
                                                ZETTEL_SECRET_KEY than the one that is set here, or it is not \
                                                what was stored.\nThe link still works for whoever has its \
                                                address, and the address cannot be copied again. Put the secret \
                                                key that the server had when the link was made into \
                                                ZETTEL_SECRET_KEY_BEFORE, or make a new address for the link under Share on its page.\n";

/// For one that opens with the right key, and is not the address of its link.
const SEALED_ADDRESSES_ARE_DAMAGED: &str = "An address that is damaged under the key that is set here opens with no \
                                            other key either.\nThe link still works for whoever has its address. \
                                            Make a new address for the link under Share on its page.\n";

/// For one that was never sealed, so nothing is said about a key.
const PLAIN_ADDRESSES_ARE_DAMAGED: &str = "An address that is stored as it is and does not open is not what was \
                                           stored.\nThe link still works for whoever has its address. Make a new \
                                           address for the link under Share on its page.\n";

/// For what is stored for search by meaning, which nobody has to mend.
const MEANINGS_ARE_DAMAGED: &str = "No page is lost by that, and nothing has to be done: a server with ZETTEL_MEANING on makes it anew within a day.\n";

/// What to do then. The first instinct is to make a backup quickly, which would take the place of a good one.
pub(super) const DISK_FAILS: &str = "A part of the disk cannot be read. Keep all backups that you have, and let no \
                                     new one take the place of an old one.\nRestore the newest one that is whole, \
                                     best on another disk: docs/backup.md says how.\n";

pub(super) fn line(news: &News) -> String {
    match news {
        News::Tables { done, of } => {
            format!("{} of {} tables", grouped(*done), grouped(*of))
        }
        News::Pages { done, of } => {
            format!("{} of {} pages", grouped(*done), grouped(*of))
        }
        News::Files { done, of } => {
            format!("{} of {} files", grouped(*done), grouped(*of))
        }
        News::DamagedTable { name } => {
            format!("Table {name}: a part of it cannot be read.")
        }
        News::DamagedPage { page, damage } => {
            format!("Page {}: {}.", page.0, wrong_with_page(*damage))
        }
        News::DamagedFile { places, damage } => {
            let wrong = wrong_with_file(*damage);
            if places.is_empty() {
                return format!("A file that is on no page: {wrong}.");
            }
            let places: Vec<String> = places.iter().map(place).collect();
            format!("{}: {wrong}.", places.join(", "))
        }
        News::DamagedKey { connection } => {
            format!(
                "Connection {} to a provider of language models: its key does not open.",
                connection.0
            )
        }
        News::DamagedAddress { link, page, why } => {
            let (link, page, wrong) = (link.0, page.0, wrong_with_address(*why));
            format!("Public link {link} of page {page}: {wrong}.")
        }
        News::DamagedComment(damaged) => comment(damaged),
        News::DamagedMeaning { page } => format!(
            "Page {}: what is stored of its meaning for search cannot be read.",
            page.0
        ),
        News::DamagedDatabase(DamagedDatabase { page, view }) => match view {
            Some(view) => format!(
                "View {} of the database {}: it cannot be read.",
                view.0, page.0
            ),
            None => format!("Database {}: it has no view.", page.0),
        },
    }
}

fn comment(damaged: &DamagedComment) -> String {
    let (page, thread) = (damaged.page.0, damaged.thread.0);
    let wrong = match damaged.damage {
        CommentDamage::Empty => "it has no comment",
        CommentDamage::Word => "a newer version of Zettel wrote it, and this one cannot read it",
        CommentDamage::Body => "what it says cannot be read",
        CommentDamage::Quote => "the words that it is about cannot be read",
        CommentDamage::Told => "a notification names it there, and it is not there",
    };
    match damaged.comment {
        None => format!("Comment thread {thread} on page {page}: {wrong}."),
        Some(comment) => format!(
            "Comment {} in thread {thread} on page {page}: {wrong}.",
            comment.0
        ),
    }
}

fn place(place: &FilePlace) -> String {
    format!("File {} on page {}", place.file.0, place.page.0)
}

fn wrong_with_page(damage: Damage) -> &'static str {
    match damage {
        Damage::Checksum => "its text is not what was stored",
        Damage::Gap => "a part of its text is missing",
        Damage::Snapshot | Damage::Log => "its text cannot be read",
        Damage::Schema => "a newer version of Zettel wrote it, and this one cannot open it",
    }
}

fn wrong_with_address(why: ClosedAddress) -> &'static str {
    match why {
        ClosedAddress::NotKept => "nothing is kept of its address",
        ClosedAddress::NoKey => "its address is sealed, and ZETTEL_SECRET_KEY is not set here",
        ClosedAddress::AnotherKey => {
            "its address does not open with the ZETTEL_SECRET_KEY that is set here"
        }
        ClosedAddress::DamagedSealed => "its address opens, and is not the one of the link",
        ClosedAddress::DamagedPlain => {
            "its address is stored as it is, and is not the one of the link"
        }
    }
}

fn wrong_with_file(damage: BlobDamage) -> &'static str {
    match damage {
        BlobDamage::Size => "a part of it is missing",
        BlobDamage::Content => "its content is not what was stored",
        BlobDamage::Unreadable => "it cannot be read",
    }
}

/// Everything that was found, in a few lines.
pub(super) fn summary(found: &Verified) -> String {
    let mut text = String::new();
    // Writing to a string does not fail.
    let tables = judged(
        found.damaged_tables,
        "All of them can be read.",
        "Cannot be read",
    );
    let _ = writeln!(text, "Tables: {}. {tables}", grouped(found.tables));
    let pages = judged(found.damaged_pages, "All of them open.", "Cannot be opened");
    let _ = writeln!(text, "Pages: {}. {pages}", grouped(found.pages));
    let files = judged(found.damaged_files, "All of them are whole.", "Damaged");
    let (count, bytes) = (grouped(found.files), size(found.file_bytes));
    let _ = writeln!(text, "Files: {count}, {bytes}. {files}");
    if found.comments + found.damaged_comments > 0 {
        let comments = judged(
            found.damaged_comments,
            "All of them can be read.",
            "Threads and comments that cannot be read",
        );
        let _ = writeln!(text, "Comments: {}. {comments}", grouped(found.comments));
    }
    if found.damaged_notifications > 0 {
        let _ = writeln!(
            text,
            "Notifications about a comment that is not where they say: {}. No comment is lost with them.",
            grouped(found.damaged_notifications)
        );
    }
    if found.databases + found.damaged_databases > 0 {
        let databases = judged(
            found.damaged_databases,
            "All of their views can be read.",
            "Views that cannot be read or are missing",
        );
        let _ = writeln!(text, "Databases: {}. {databases}", grouped(found.databases));
    }
    if found.meanings + found.damaged_meanings > 0 {
        let meanings = judged(
            found.damaged_meanings,
            "All of it can be read.",
            "Cannot be read",
        );
        let _ = writeln!(
            text,
            "Pages with something stored for search by meaning: {}. {meanings}",
            grouped(found.meanings)
        );
    }
    if found.damaged_meanings > 0 {
        text.push_str(MEANINGS_ARE_DAMAGED);
    }
    if found.waiting_pages > 0 {
        let _ = writeln!(
            text,
            "Pages that a running server still has work to do for: {}. Nothing of them is missing.",
            grouped(found.waiting_pages)
        );
    }
    if found.uploads > 0 {
        let _ = writeln!(
            text,
            "Uploads that have not ended: {}. They are not looked at.",
            grouped(found.uploads)
        );
    }
    text.push_str(&sealed(found.keys, &KEYS));
    text.push_str(&sealed(found.sealed_addresses, &ADDRESSES));
    let damaged = found.damaged_sealed_addresses;
    if found.sealed_addresses.damaged() > damaged {
        text.push_str(ADDRESSES_DO_NOT_OPEN);
    }
    if damaged > 0 {
        text.push_str(SEALED_ADDRESSES_ARE_DAMAGED);
    }
    if found.plain_addresses > 0 {
        let counts = (found.plain_addresses, found.damaged_plain_addresses);
        text.push_str(&looked(
            PLAIN_ADDRESSES,
            counts,
            PLAIN_ADDRESSES_ARE_DAMAGED,
        ));
    }
    text.push_str(&sealed(found.tokens, &TOKENS));
    text.push_str(&under_an_old_key(found.under_an_old_key));
    match found.disk {
        Disk::Sound => {}
        Disk::Failing => text.push_str(DISK_FAILS),
    }
    text
}

/// Whether `ZETTEL_SECRET_KEY_BEFORE` can go.
fn under_an_old_key(left: UnderAnOldKey) -> String {
    match left {
        UnderAnOldKey::NotAsked => String::new(),
        UnderAnOldKey::CanGo => "Sealed with a key of ZETTEL_SECRET_KEY_BEFORE: nothing. That variable can go. Keep the \
                                   key as long as you keep backups that were made before this.\n"
            .to_owned(),
        UnderAnOldKey::Unclear { closed } => format!(
            "Sealed with a key of ZETTEL_SECRET_KEY_BEFORE: nothing. But {} of all that is sealed open with no key that is set \
             here: the key in that variable is another one than the server had, or one more belongs there.\n",
            grouped(closed)
        ),
        UnderAnOldKey::Left(left) => format!(
            "Sealed with a key of ZETTEL_SECRET_KEY_BEFORE: {}. The server seals them again while it runs, and needs that \
             variable until nothing is left.\n",
            grouped(left)
        ),
    }
}

/// What is sealed with the secret key of the server, and what a server without that key does with it.
struct SealedWords {
    what: &'static str,
    without_key: &'static str,
    advice: &'static str,
}

const KEYS: SealedWords = SealedWords {
    what: "Keys of connections to providers",
    without_key: "A server without it opens none of them.",
    advice: KEYS_DO_NOT_OPEN,
};

const ADDRESSES: SealedWords = SealedWords {
    what: "Addresses of public links, sealed",
    without_key: "A server without it shows none of them again, and the links work.",
    // It goes by why they do not open: see `summary`.
    advice: "",
};

const TOKENS: SealedWords = SealedWords {
    what: "Refresh tokens, with which the sign-in provider is asked about people",
    without_key: "A server without it asks about nobody.",
    advice: "A token that does not open was sealed with another ZETTEL_SECRET_KEY than the one that is set here, or it is not \
             what was stored.\nPut the secret key that the server had then into ZETTEL_SECRET_KEY_BEFORE, or have those people \
             sign in through the provider once more. Nothing else is lost by it.\n",
};

/// What a server without a secret key has kept.
const PLAIN_ADDRESSES: &str = "Addresses of public links, stored as they are";

/// Nothing for a server that has none of them.
fn sealed(found: Sealed, words: &SealedWords) -> String {
    let what = words.what;
    match found {
        Sealed::None => String::new(),
        Sealed::NotLookedAt { stored } => format!(
            "{what}: {}. They are not looked at, because ZETTEL_SECRET_KEY is not set here. {}\n",
            grouped(stored),
            words.without_key
        ),
        Sealed::Looked { stored, damaged } => looked(what, (stored, damaged), words.advice),
    }
}

fn looked(what: &str, (stored, damaged): (u64, u64), advice: &str) -> String {
    let judged = judged(damaged, "All of them open.", "Do not open");
    let advice = if damaged == 0 { "" } else { advice };
    format!("{what}: {}. {judged}\n{advice}", grouped(stored))
}

fn judged(damaged: u64, good: &str, bad: &str) -> String {
    if damaged == 0 {
        good.to_owned()
    } else {
        format!("{bad}: {}.", grouped(damaged))
    }
}

/// `1234567` as `1,234,567`.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

fn size(bytes: u64) -> String {
    const UNITS: [(&str, u64); 3] = [("GiB", 1 << 30), ("MiB", 1 << 20), ("KiB", 1 << 10)];
    let unit = UNITS.into_iter().find(|(_, unit)| bytes >= *unit);
    match unit {
        None => format!("{bytes} bytes"),
        Some((name, unit)) => {
            let tenths = u128::from(bytes) * 10 / u128::from(unit);
            format!("{}.{} {name}", tenths / 10, tenths % 10)
        }
    }
}

#[cfg(test)]
#[path = "words_tests.rs"]
mod tests;
