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
    meanings: 0,
    damaged_meanings: 0,
    keys: Sealed::None,
    sealed_addresses: Sealed::None,
    damaged_sealed_addresses: 0,
    plain_addresses: 0,
    damaged_plain_addresses: 0,
    tokens: Sealed::None,
    under_an_old_key: UnderAnOldKey::NotAsked,
};

#[test]
fn whoever_has_changed_the_secret_key_reads_when_the_old_one_can_go() {
    let said = |under_an_old_key| {
        summary(&Verified {
            under_an_old_key,
            ..FOUND
        })
    };
    assert!(!summary(&FOUND).contains("BEFORE"));
    let some = said(UnderAnOldKey::Left(1_200));
    let none = said(UnderAnOldKey::CanGo);
    let unclear = said(UnderAnOldKey::Unclear { closed: 2 });
    assert!(
        unclear.contains("2 of all that is sealed open with no key") && !unclear.contains("can go")
    );
    assert!(some.contains("ZETTEL_SECRET_KEY_BEFORE: 1,200. The server seals them again"));
    assert!(!some.contains("can go"), "{some}");
    assert!(none.contains("ZETTEL_SECRET_KEY_BEFORE: nothing. That variable can go."));
}

#[test]
fn tokens_that_do_not_open_are_counted_and_are_no_damage() {
    let tokens = Sealed::Looked {
        stored: 3,
        damaged: 1,
    };
    let found = Verified { tokens, ..FOUND };
    let said = summary(&found);
    assert!(
        said.contains("asked about people: 3. Do not open: 1."),
        "{said}"
    );
    assert!(found.is_whole(), "their next sign-in brings another one");
}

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
    let place =
        "thread ffffffff-ffff-ffff-ffff-ffffffffffff on page 00000000-0000-0000-0000-000000000000";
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
        another.ends_with("its address does not open with the ZETTEL_SECRET_KEY that is set here.")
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

#[test]
fn meanings_that_cannot_be_read_are_counted_and_are_no_damage() {
    let found = Verified {
        meanings: 1200,
        damaged_meanings: 2,
        ..FOUND
    };
    assert!(found.is_whole(), "the server makes them anew");
    let said = summary(&found);
    let counted =
        "\nPages with something stored for search by meaning: 1,200. Cannot be read: 2.\n";
    assert!(said.contains(counted), "{said}");
    assert!(said.ends_with(MEANINGS_ARE_DAMAGED), "{said}");
    let page = PageId(Uuid::nil());
    assert_eq!(
        line(&News::DamagedMeaning { page }),
        "Page 00000000-0000-0000-0000-000000000000: what is stored of its meaning for search cannot be read."
    );
}
