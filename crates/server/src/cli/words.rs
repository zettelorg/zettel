//! What `zettel verify` says: numbers and ids, and never a title or a name.

use std::fmt::Write as _;

use zettel_db::body::Damage;
use zettel_db::comments::{CommentDamage, DamagedComment};
use zettel_db::databases::DamagedDatabase;
use zettel_db::files::{BlobDamage, FilePlace};
use zettel_db::public::ClosedAddress;
use zettel_server::verify::{Disk, News, Sealed, Verified};

/// What to do about a key that does not open. Nothing of the key is said, and not what the connection is called.
pub(super) const KEYS_DO_NOT_OPEN: &str = "A key that does not open was sealed with another ZETTEL_SECRET_KEY than \
                                           the one that is set here, or it is not what was stored.\nSet the secret \
                                           key that the server had when the key was entered, or enter the key \
                                           again under Server admin, Assistant. No page and no file is lost by it.\n";

/// What to do about the address of a public link that does not open. The link is not lost.
const ADDRESSES_DO_NOT_OPEN: &str = "An address that does not open was sealed with another \
                                                ZETTEL_SECRET_KEY than the one that is set here, or it is not \
                                                what was stored.\nThe link still works for whoever has its \
                                                address, and the address cannot be copied again. Set the secret \
                                                key that the server had when the link was made, or make a new \
                                                address for the link under Share on its page.\n";

/// For one that opens with the right key, and is not the address of its link.
const SEALED_ADDRESSES_ARE_DAMAGED: &str = "An address that is damaged under the key that is set here opens with no \
                                            other key either.\nThe link still works for whoever has its address. \
                                            Make a new address for the link under Share on its page.\n";

/// For one that was never sealed, so nothing is said about a key.
const PLAIN_ADDRESSES_ARE_DAMAGED: &str = "An address that is stored as it is and does not open is not what was \
                                           stored.\nThe link still works for whoever has its address. Make a new \
                                           address for the link under Share on its page.\n";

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
    match found.disk {
        Disk::Sound => {}
        Disk::Failing => text.push_str(DISK_FAILS),
    }
    text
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
mod tests {
    use uuid::Uuid;
    use zettel_api::{FileId, PageId};

    use super::*;

    const FOUND: Verified = Verified {
        disk: Disk::Sound,
        tables: 40,
        damaged_tables: 0,
        pages: 1_234_567,
        damaged_pages: 0,
        waiting_pages: 0,
        files: 86,
        file_bytes: 0,
        damaged_files: 0,
        uploads: 0,
        comments: 0,
        damaged_comments: 0,
        damaged_notifications: 0,
        databases: 0,
        damaged_databases: 0,
        keys: Sealed::None,
        sealed_addresses: Sealed::None,
        damaged_sealed_addresses: 0,
        plain_addresses: 0,
        damaged_plain_addresses: 0,
    };

    #[test]
    fn whoever_has_nothing_to_do_reads_three_lines() {
        assert_eq!(
            summary(&FOUND),
            "Tables: 40. All of them can be read.\nPages: 1,234,567. All of them open.\nFiles: 86, 0 bytes. All of them are whole.\n"
        );
    }

    #[test]
    fn what_is_damaged_and_what_is_only_unfinished_are_told_apart() {
        let found = Verified {
            damaged_pages: 2,
            waiting_pages: 1000,
            damaged_files: 1,
            file_bytes: 5 << 29,
            uploads: 3,
            ..FOUND
        };
        assert_eq!(
            summary(&found),
            "Tables: 40. All of them can be read.\nPages: 1,234,567. Cannot be opened: 2.\nFiles: 86, 2.5 GiB. Damaged: 1.\n\
             Pages that a running server still has work to do for: 1,000. Nothing of them is missing.\n\
             Uploads that have not ended: 3. They are not looked at.\n"
        );
    }

    #[test]
    fn comments_are_counted_where_there_are_some_and_named_where_they_are_damaged() {
        let with = |comments, damaged_comments| Verified {
            comments,
            damaged_comments,
            ..FOUND
        };
        let whole = with(1200, 0);
        assert!(whole.is_whole());
        let said = summary(&whole);
        assert!(
            said.ends_with("\nComments: 1,200. All of them can be read.\n"),
            "{said}"
        );
        let damaged = with(1200, 2);
        assert!(!damaged.is_whole());
        let said = summary(&damaged);
        let counted = "\nComments: 1,200. Threads and comments that cannot be read: 2.\n";
        assert!(said.ends_with(counted), "{said}");
        // A notification that names a comment where it is not is no comment that cannot be read.
        let told = Verified {
            comments: 1200,
            damaged_notifications: 5,
            ..FOUND
        };
        assert!(!told.is_whole());
        let said = summary(&told);
        let counted = "\nComments: 1,200. All of them can be read.\nNotifications about a comment that is not \
                       where they say: 5. No comment is lost with them.\n";
        assert!(said.ends_with(counted), "{said}");
        let (page, thread) = (Uuid::nil(), Uuid::max());
        let found = |comment: Option<Uuid>, damage| {
            line(&News::DamagedComment(DamagedComment {
                page: zettel_api::PageId(page),
                thread: zettel_api::ThreadId(thread),
                comment: comment.map(zettel_api::CommentId),
                damage,
            }))
        };
        let place = "thread ffffffff-ffff-ffff-ffff-ffffffffffff on page 00000000-0000-0000-0000-000000000000";
        assert_eq!(
            found(None, CommentDamage::Empty),
            format!("Comment {place}: it has no comment.")
        );
        assert_eq!(
            found(None, CommentDamage::Word),
            format!(
                "Comment {place}: a newer version of Zettel wrote it, and this one cannot read it."
            )
        );
        assert_eq!(
            found(None, CommentDamage::Quote),
            format!("Comment {place}: the words that it is about cannot be read.")
        );
        assert_eq!(
            found(Some(page), CommentDamage::Body),
            format!(
                "Comment 00000000-0000-0000-0000-000000000000 in {place}: what it says cannot be read."
            )
        );
    }

    #[test]
    fn a_view_that_cannot_be_read_is_named_with_its_database() {
        let found = Verified {
            databases: 3,
            damaged_databases: 1,
            ..FOUND
        };
        assert!(!found.is_whole());
        let said = summary(&found);
        let counted = "\nDatabases: 3. Views that cannot be read or are missing: 1.\n";
        assert!(said.ends_with(counted), "{said}");
        let (page, view) = (PageId(Uuid::nil()), zettel_api::ViewId(Uuid::max()));
        let one = |view| line(&News::DamagedDatabase(DamagedDatabase { page, view }));
        assert_eq!(
            one(Some(view)),
            "View ffffffff-ffff-ffff-ffff-ffffffffffff of the database 00000000-0000-0000-0000-000000000000: it cannot be read."
        );
        assert!(one(None).ends_with("it has no view."));
    }

    #[test]
    fn whoever_has_a_failing_disk_is_told_what_to_do() {
        let found = Verified {
            disk: Disk::Failing,
            damaged_tables: 1,
            ..FOUND
        };
        let said = summary(&found);
        assert!(
            said.starts_with("Tables: 40. Cannot be read: 1.\n"),
            "{said}"
        );
        assert!(said.ends_with(DISK_FAILS), "{said}");
        let name = "users".to_owned();
        assert_eq!(
            line(&News::DamagedTable { name }),
            "Table users: a part of it cannot be read."
        );
    }

    #[test]
    fn keys_that_do_not_open_are_damage_and_keys_that_nobody_tried_are_not() {
        let with = |keys| Verified { keys, ..FOUND };
        let whole = with(Sealed::Looked {
            stored: 2,
            damaged: 0,
        });
        assert!(whole.is_whole());
        assert!(
            summary(&whole).ends_with("\nKeys of connections to providers: 2. All of them open.\n")
        );
        let damaged = with(Sealed::Looked {
            stored: 2,
            damaged: 1,
        });
        assert!(!damaged.is_whole());
        let said = summary(&damaged);
        let counted = "\nKeys of connections to providers: 2. Do not open: 1.\n";
        assert!(
            said.contains(counted) && said.ends_with(KEYS_DO_NOT_OPEN),
            "{said}"
        );
        let untried = with(Sealed::NotLookedAt { stored: 2 });
        assert!(untried.is_whole());
        let said = summary(&untried);
        assert!(said.contains("They are not looked at, because ZETTEL_SECRET_KEY is not set here"));
        let connection = zettel_api::AiConnectionId(Uuid::nil());
        assert_eq!(
            line(&News::DamagedKey { connection }),
            "Connection 00000000-0000-0000-0000-000000000000 to a provider of language models: its key does not open."
        );
    }

    #[test]
    fn the_addresses_of_links_are_counted_as_they_are_stored() {
        let found = Verified {
            sealed_addresses: Sealed::NotLookedAt { stored: 2 },
            plain_addresses: 3,
            ..FOUND
        };
        assert!(found.is_whole());
        let said = summary(&found);
        let sealed = "\nAddresses of public links, sealed: 2. They are not looked at, because ZETTEL_SECRET_KEY is not set here.";
        assert!(said.contains(sealed), "{said}");
        let plain = "\nAddresses of public links, stored as they are: 3. All of them open.\n";
        assert!(said.ends_with(plain), "{said}");
        let damaged = Verified {
            damaged_plain_addresses: 1,
            ..found
        };
        assert!(!damaged.is_whole());
        let said = summary(&damaged);
        assert!(said.contains("stored as they are: 3. Do not open: 1.\n"));
        assert!(said.ends_with(PLAIN_ADDRESSES_ARE_DAMAGED), "{said}");
        assert!(!PLAIN_ADDRESSES_ARE_DAMAGED.contains("key"));
    }

    /// Another key is looked for only where one can help.
    #[test]
    fn an_address_that_does_not_open_has_the_advice_of_its_reason() {
        let with = |damaged, under_the_key| {
            let sealed_addresses = Sealed::Looked { stored: 4, damaged };
            let found = Verified {
                sealed_addresses,
                damaged_sealed_addresses: under_the_key,
                ..FOUND
            };
            assert!(!found.is_whole());
            let said = summary(&found);
            let (_, advice) = said.split_once("Do not open: ").unwrap();
            advice[3..].to_owned()
        };
        assert_eq!(with(2, 0), ADDRESSES_DO_NOT_OPEN);
        assert_eq!(with(2, 2), SEALED_ADDRESSES_ARE_DAMAGED);
        let both = format!("{ADDRESSES_DO_NOT_OPEN}{SEALED_ADDRESSES_ARE_DAMAGED}");
        assert_eq!(with(2, 1), both);

        let (link, page) = (zettel_api::PublicLinkId(Uuid::nil()), PageId(Uuid::nil()));
        let said = |why| line(&News::DamagedAddress { link, page, why });
        let another = said(ClosedAddress::AnotherKey);
        assert!(
            another.ends_with(
                "its address does not open with the ZETTEL_SECRET_KEY that is set here."
            )
        );
        let sealed = said(ClosedAddress::DamagedSealed);
        assert!(sealed.ends_with("its address opens, and is not the one of the link."));
        let plain = said(ClosedAddress::DamagedPlain);
        assert!(plain.ends_with("its address is stored as it is, and is not the one of the link."));
    }

    #[test]
    fn numbers_and_sizes_can_be_read() {
        for (number, text) in [
            (0, "0"),
            (999, "999"),
            (1000, "1,000"),
            (100_000, "100,000"),
        ] {
            assert_eq!(grouped(number), text);
        }
        for (bytes, text) in [
            (1023, "1023 bytes"),
            (1024, "1.0 KiB"),
            ((1 << 20) - 1, "1023.9 KiB"),
            (u64::MAX, "17179869183.9 GiB"),
        ] {
            assert_eq!(size(bytes), text);
        }
    }

    #[test]
    fn a_damaged_file_is_named_wherever_it_is() {
        let id = Uuid::from_u128;
        let place = |file, page| FilePlace {
            file: FileId(id(file)),
            page: PageId(id(page)),
        };
        let damaged = |places| {
            line(&News::DamagedFile {
                places,
                damage: BlobDamage::Size,
            })
        };
        assert_eq!(
            damaged(vec![place(1, 2), place(3, 4)]),
            "File 00000000-0000-0000-0000-000000000001 on page 00000000-0000-0000-0000-000000000002, \
             File 00000000-0000-0000-0000-000000000003 on page 00000000-0000-0000-0000-000000000004: \
             a part of it is missing."
        );
        assert_eq!(
            damaged(vec![]),
            "A file that is on no page: a part of it is missing."
        );
    }
}
