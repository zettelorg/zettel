//! What `zettel verify` says: numbers and ids, and never a title or a name.

use std::fmt::Write as _;

use zettel_db::body::Damage;
use zettel_db::files::{BlobDamage, FilePlace};
use zettel_server::verify::{Disk, News, Verified};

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
    match found.disk {
        Disk::Sound => {}
        Disk::Failing => text.push_str(DISK_FAILS),
    }
    text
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
