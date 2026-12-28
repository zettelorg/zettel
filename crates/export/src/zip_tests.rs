use std::io::{Cursor, Read as _};
use std::process::Command;

use time::macros::datetime;

use super::*;
use crate::names::{Folder, Name, Used};

fn stamp() -> Stamp {
    Stamp::of(datetime!(2026-12-27 10:30:15 UTC))
}

/// A path of names that a folder gave, as every path of an archive is.
fn path(names: &[&str]) -> EntryPath {
    let names: Vec<Name> = names
        .iter()
        .map(|name| Folder::default().file(name, Used::NOTHING).name)
        .collect();
    let (last, above) = names.split_last().unwrap();
    EntryPath::new(above, last, "")
}

/// Bytes that no packing makes much smaller.
fn noise(length: usize) -> Vec<u8> {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state.to_le_bytes()[0]
    };
    (0..length).map(|_| next()).collect()
}

type Entries = Vec<(EntryPath, Pack, Vec<u8>)>;

/// Everything that is left to take.
fn rest(zip: &mut ZipWriter) -> Vec<u8> {
    let pieces = std::iter::from_fn(|| Some(zip.take()).filter(|piece| !piece.is_empty()));
    pieces.flatten().collect()
}

fn entries() -> Entries {
    vec![
        (path(&["Trip.md"]), Pack::Small, b"# Trip\n".repeat(5000)),
        (path(&["Trip", "map.png"]), Pack::AsItIs, noise(700_000)),
        (path(&["Trip", "empty.txt"]), Pack::AsItIs, Vec::new()),
        (
            path(&["Заметки", "日本語 ノート.md"]),
            Pack::Small,
            "こんにちは".as_bytes().to_vec(),
        ),
        (
            path(&["Caf\u{e9} \u{1f9f3}.md"]),
            Pack::Small,
            noise(70_000),
        ),
    ]
}

/// The archive of `entries`, taken in pieces as it is made, and the largest piece.
fn written(entries: &Entries) -> (Vec<u8>, usize) {
    let mut zip = ZipWriter::new(stamp());
    let (mut all, mut largest) = (Vec::new(), 0);
    let mut take = |zip: &mut ZipWriter| {
        let piece = zip.take();
        largest = largest.max(piece.len());
        all.extend(piece);
    };
    for (path, pack, bytes) in entries {
        zip.start(path, *pack, bytes.len() as u64).unwrap();
        for chunk in bytes.chunks(64 << 10) {
            zip.write(chunk).unwrap();
            take(&mut zip);
        }
        zip.end().unwrap();
    }
    zip.finish().unwrap();
    all.extend(rest(&mut zip));
    assert_eq!(zip.written(), all.len() as u64);
    (all, largest)
}

#[test]
fn another_program_reads_back_what_was_written() {
    let entries = entries();
    let (bytes, largest) = written(&entries);
    // Nothing waits for the end of an entry: a piece is about as large as what went in.
    assert!(largest < 200 << 10, "{largest}");
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    assert_eq!(archive.len(), entries.len());
    for (number, (path, pack, bytes)) in entries.iter().enumerate() {
        let mut entry = archive.by_index(number).unwrap();
        assert_eq!(entry.name().unwrap(), path.as_str());
        assert_eq!(entry.size(), bytes.len() as u64);
        let packed = entry.compressed_size();
        match pack {
            Pack::Small if bytes.len() > 30_000 && path.as_str() == "Trip.md" => {
                assert!(packed < 2000, "{packed}");
            }
            Pack::Small | Pack::AsItIs => assert!(packed <= bytes.len() as u64 + 200, "{packed}"),
        }
        let mut read = Vec::new();
        entry.read_to_end(&mut read).unwrap();
        assert!(read == *bytes, "{}", path.as_str());
        let stamp = entry.last_modified().unwrap();
        assert_eq!((stamp.year(), stamp.month(), stamp.day()), (2026, 12, 27));
        assert_eq!((stamp.hour(), stamp.minute(), stamp.second()), (10, 30, 14));
    }
}

/// `program` with `arguments`, if it is on this machine. Its output, and whether it was content.
fn run(program: &str, arguments: &[&str]) -> Option<(String, bool)> {
    let output = Command::new(program).args(arguments).output().ok()?;
    let said = String::from_utf8_lossy(&output.stdout).into_owned();
    Some((said, output.status.success()))
}

/// The programs that most people open a ZIP with read data descriptors and ZIP64 in their own ways.
#[test]
fn unzip_and_bsdtar_unpack_it_if_they_are_here() {
    let entries = entries();
    let (bytes, _) = written(&entries);
    let folder = tempfile::tempdir().unwrap();
    let archive = folder.path().join("notes.zip");
    std::fs::write(&archive, &bytes).unwrap();
    let archive = archive.to_str().unwrap();
    for program in ["unzip", "bsdtar"] {
        let into = folder.path().join(program);
        std::fs::create_dir(&into).unwrap();
        let folder = into.to_str().unwrap();
        let arguments = match program {
            "unzip" => vec!["-q", archive, "-d", folder],
            _ => vec!["-x", "-f", archive, "-C", folder],
        };
        let Some((said, content)) = run(program, &arguments) else {
            continue;
        };
        assert!(content, "{program}: {said}");
        for (path, _, bytes) in &entries {
            let unpacked = std::fs::read(into.join(path.as_str())).unwrap();
            assert!(unpacked == *bytes, "{program}: {}", path.as_str());
        }
    }
}

/// More entries than the old directory can count. Every one has its own name from one folder.
fn many() -> (Vec<u8>, usize) {
    const ENTRIES: usize = 66_000;
    let mut folder = Folder::default();
    let mut zip = ZipWriter::new(stamp());
    for number in 0..ENTRIES {
        let name = folder.file(&format!("{number}.md"), Used::NOTHING).name;
        zip.start(&EntryPath::new([], &name, ""), Pack::Small, 0)
            .unwrap();
        zip.end().unwrap();
    }
    zip.finish().unwrap();
    (rest(&mut zip), ENTRIES)
}

#[test]
fn more_entries_than_the_old_format_counts() {
    let (bytes, entries) = many();
    let mut archive = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    assert_eq!(archive.len(), entries);
    assert_eq!(
        archive.by_index(entries - 1).unwrap().name().unwrap(),
        "65999.md"
    );
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("many.zip");
    std::fs::write(&file, &bytes).unwrap();
    let file = file.to_str().unwrap();
    let listings: [(&str, &[&str]); 2] = [
        ("unzip", &["-Z", "-1", file]),
        ("bsdtar", &["-t", "-f", file]),
    ];
    for (program, arguments) in listings {
        let Some((said, content)) = run(program, arguments) else {
            continue;
        };
        assert!(content, "{program}");
        assert_eq!(said.lines().count(), entries, "{program}");
    }
}

fn number<const N: usize>(bytes: &[u8], at: usize) -> u64 {
    let mut wide = [0; 8];
    wide[..N].copy_from_slice(&bytes[at..at + N]);
    u64::from_le_bytes(wide)
}

/// Where `signature` begins, the last time.
fn last(bytes: &[u8], signature: u32) -> usize {
    let signature = signature.to_le_bytes();
    let found = bytes.windows(4).rposition(|window| window == signature);
    found.unwrap()
}

/// No test writes 4 GiB. The numbers of an entry that long, and of everything after it, are held to the format here:
/// APPNOTE 4.3.9, 4.4.8, 4.4.9, 4.5.3, 4.3.14 to 4.3.16.
#[test]
fn an_entry_over_4_gib_has_long_numbers_where_the_short_ones_are_full() {
    const LONG: u64 = 5 << 30;
    let mut zip = ZipWriter::new(stamp());
    zip.start(&path(&["film.mp4"]), Pack::AsItIs, LONG).unwrap();
    zip.write(b"abc").unwrap();
    zip.pretend(LONG);
    zip.end().unwrap();
    let first = zip.take();
    zip.start(&path(&["after.md"]), Pack::Small, 5).unwrap();
    zip.write(b"after").unwrap();
    zip.end().unwrap();
    zip.finish().unwrap();
    let rest = rest(&mut zip);

    // The entry itself: it needs version 4.5, says nothing of its sizes but that they are long, and gives both
    // after its data, in 8 bytes each.
    assert_eq!(number::<4>(&first, 0), u64::from(LOCAL));
    assert_eq!(number::<2>(&first, 4), 45);
    assert_eq!(number::<2>(&first, 6), 0x0808);
    assert_eq!(number::<2>(&first, 28), 20);
    let extra = 30 + "film.mp4".len();
    assert_eq!(number::<2>(&first, extra), 1);
    assert_eq!(number::<2>(&first, extra + 2), 16);
    let descriptor = first.len() - 24;
    assert_eq!(number::<4>(&first, descriptor), u64::from(DESCRIPTOR));
    let packed = number::<8>(&first, descriptor + 8);
    assert_eq!(number::<8>(&first, descriptor + 16), LONG + 3);
    assert!(packed > LONG + 3 && packed < LONG + 20, "{packed}");

    // The directory: both sizes of the first entry are in its extra field, and of the second one only where it
    // begins, which is after 4 GiB.
    let after = first.len() as u64 + LONG;
    let directory = rest
        .windows(4)
        .position(|window| window == CENTRAL.to_le_bytes())
        .unwrap();
    assert_eq!(number::<2>(&rest, directory + 6), 45);
    assert_eq!(number::<4>(&rest, directory + 20), u64::from(u32::MAX));
    assert_eq!(number::<4>(&rest, directory + 24), u64::from(u32::MAX));
    assert_eq!(number::<4>(&rest, directory + 42), 0);
    let extra = directory + 46 + "film.mp4".len();
    assert_eq!(number::<2>(&rest, directory + 30), 20);
    assert_eq!(
        (number::<2>(&rest, extra), number::<2>(&rest, extra + 2)),
        (1, 16)
    );
    assert_eq!(number::<8>(&rest, extra + 4), LONG + 3);
    assert_eq!(number::<8>(&rest, extra + 12), packed);
    let second = extra + 20;
    assert_eq!(number::<4>(&rest, second), u64::from(CENTRAL));
    assert_eq!(number::<4>(&rest, second + 24), 5);
    assert_eq!(number::<4>(&rest, second + 42), u64::from(u32::MAX));
    let extra = second + 46 + "after.md".len();
    assert_eq!(
        (number::<2>(&rest, extra), number::<2>(&rest, extra + 2)),
        (1, 8)
    );
    assert_eq!(number::<8>(&rest, extra + 4), after);

    // The end: the long record with the true numbers, where it is, and the old record with full ones.
    let long_end = last(&rest, END_64);
    let begins = after + directory as u64;
    assert_eq!(long_end, extra + 12);
    assert_eq!(number::<8>(&rest, long_end + 4), 44);
    assert_eq!(number::<8>(&rest, long_end + 24), 2);
    assert_eq!(number::<8>(&rest, long_end + 32), 2);
    assert_eq!(
        number::<8>(&rest, long_end + 40),
        (long_end - directory) as u64
    );
    assert_eq!(number::<8>(&rest, long_end + 48), begins);
    let locator = last(&rest, LOCATOR_64);
    assert_eq!(locator, long_end + 56);
    assert_eq!(number::<8>(&rest, locator + 8), after + long_end as u64);
    let end = last(&rest, END);
    assert_eq!(end, locator + 20);
    assert_eq!(rest.len(), end + 22);
    assert_eq!(number::<2>(&rest, end + 10), u64::from(u16::MAX));
    assert_eq!(number::<4>(&rest, end + 16), u64::from(u32::MAX));
}

#[test]
fn what_is_out_of_turn_is_refused() {
    let mut zip = ZipWriter::new(stamp());
    assert!(matches!(zip.write(b"a"), Err(ZipError::NotOpen)));
    assert!(matches!(zip.end(), Err(ZipError::NotOpen)));
    zip.start(&path(&["a.md"]), Pack::Small, 1).unwrap();
    assert!(matches!(
        zip.start(&path(&["b.md"]), Pack::Small, 1),
        Err(ZipError::Open)
    ));
    assert!(matches!(zip.finish(), Err(ZipError::Open)));
    // It said that it would be short.
    zip.pretend(5 << 30);
    assert!(matches!(zip.end(), Err(ZipError::Longer { said: 1 })));
    let deep = "x".repeat(80);
    let deep: Vec<&str> = std::iter::repeat_n(deep.as_str(), 900).collect();
    let refused = zip.start(&path(&deep), Pack::Small, 1);
    assert!(matches!(refused, Err(ZipError::Path { bytes: 72_899 })));
}

#[test]
fn a_time_is_one_that_the_format_has() {
    let early = Stamp::of(datetime!(1970-01-01 00:00:00 UTC));
    assert_eq!((early.date, early.time), ((1 << 5) | 1, 0));
    let late = Stamp::of(datetime!(2200-12-31 23:59:59 UTC));
    assert_eq!(late.date >> 9, 127);
    assert_eq!(late.time, (23 << 11) | (59 << 5) | 29);
}
