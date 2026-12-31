//! The caps on archives, and reading from one.

use std::io::{Cursor, Write as _};

use anyhow::Result;
use zettel_import::{
    Archive, ArchiveError, EntryPath, IgnoredReason, Limits, PathProblem, RATIO_FLOOR_BYTES,
};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::support::{Reader, zip, zip_with};

fn open(bytes: Vec<u8>, limits: Limits) -> Result<Archive<Reader>, ArchiveError> {
    Archive::open(Cursor::new(bytes), &limits)
}

/// Replaces every occurrence of `from`, which must have the same length as `to`. This makes the
/// malformed archives that a well-behaved writer refuses to produce.
fn patch(bytes: &[u8], from: &[u8], to: &[u8]) -> Result<Vec<u8>> {
    anyhow::ensure!(from.len() == to.len(), "a patch must not move anything");
    let mut patched = bytes.to_vec();
    let mut found = 0;
    for start in 0..bytes.len().saturating_sub(from.len() - 1) {
        if bytes[start..].starts_with(from) {
            patched[start..start + to.len()].copy_from_slice(to);
            found += 1;
        }
    }
    anyhow::ensure!(found > 0, "nothing to patch");
    Ok(patched)
}

#[test]
fn entries_are_listed_and_read() -> Result<()> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer.add_directory("dir/", SimpleFileOptions::default())?;
    writer.start_file("dir/ünï.txt", SimpleFileOptions::default())?;
    writer.write_all(b"hello")?;
    let mut archive = open(writer.finish()?.into_inner(), Limits::default())?;
    let path = EntryPath::parse("dir/ünï.txt")?;
    assert_eq!(archive.paths().collect::<Vec<_>>(), [&path]);
    assert_eq!(archive.size_of(&path), Some(5));
    assert_eq!(archive.read(&path, 5)?, b"hello");
    assert!(matches!(
        archive.read(&path, 4),
        Err(ArchiveError::EntryTooLarge {
            size: 5,
            limit: 4,
            ..
        })
    ));
    assert!(matches!(
        archive.read(&EntryPath::parse("nope")?, 4),
        Err(ArchiveError::NotFound { .. })
    ));
    let mut full = Cursor::new([0_u8; 2]);
    assert!(matches!(
        archive.copy_to(&path, &mut full),
        Err(ArchiveError::Write(_))
    ));
    Ok(())
}

#[test]
fn each_cap_has_its_own_error() -> Result<()> {
    let bytes = zip(&[("a", b"12345"), ("b", b"12345")])?;
    let limits = Limits::default();
    let exact = Limits {
        max_entries: 2,
        max_entry_bytes: 5,
        max_total_bytes: 10,
        ..limits
    };
    assert!(open(bytes.clone(), exact).is_ok());
    let few = Limits {
        max_entries: 1,
        ..exact
    };
    assert!(matches!(
        open(bytes.clone(), few),
        Err(ArchiveError::TooManyEntries { count: 2, limit: 1 })
    ));
    let tight = Limits {
        max_total_bytes: 9,
        ..exact
    };
    assert!(matches!(
        open(bytes, tight),
        Err(ArchiveError::TotalTooLarge { limit: 9 })
    ));
    Ok(())
}

#[test]
fn zip_bombs_are_refused_before_unpacking() -> Result<()> {
    let zeros = vec![0; usize::try_from(RATIO_FLOOR_BYTES)? + 1];
    let files: [(&str, &[u8]); 2] = [("a", &zeros), ("!!!meta.json", b"")];
    let bomb = zip_with(CompressionMethod::Deflated, &files)?;
    assert!(bomb.len() < 10_000);
    assert!(matches!(
        open(bomb, Limits::default()),
        Err(ArchiveError::ExpansionTooHigh { culprit, limit: 200 }) if culprit == "a"
    ));
    let smaller = zeros.split_last().map_or(&[][..], |(_, rest)| rest);
    let harmless = zip_with(CompressionMethod::Deflated, &[("a", smaller)])?;
    assert!(open(harmless, Limits::default()).is_ok());
    Ok(())
}

#[test]
fn many_small_bombs_are_refused_together() -> Result<()> {
    let zeros = vec![0; 512 * 1024];
    let names: Vec<String> = (0..8).map(|n| n.to_string()).collect();
    let files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &zeros[..])).collect();
    assert!(matches!(
        open(
            zip_with(CompressionMethod::Deflated, &files)?,
            Limits::default()
        ),
        Err(ArchiveError::ExpansionTooHigh { .. })
    ));
    Ok(())
}

#[test]
fn unsafe_names_are_refused() -> Result<()> {
    let bytes = zip(&[("!!!meta.json", b""), ("aaaaaaaa", b"")])?;
    for (name, problem) in [
        ("../../ab", PathProblem::Traversal),
        ("aa/../bb", PathProblem::Traversal),
        ("/etc/abc", PathProblem::Absolute),
        ("C:/abcde", PathProblem::Absolute),
        ("..\\..\\ab", PathProblem::Backslash),
        ("aaa//aaa", PathProblem::EmptyComponent),
        ("aaaa\0aaa", PathProblem::Nul),
    ] {
        let bytes = patch(&bytes, b"aaaaaaaa", name.as_bytes())?;
        match open(bytes, Limits::default()) {
            Err(ArchiveError::UnsafePath { problem: found, .. }) => assert_eq!(found, problem),
            other => anyhow::bail!("{name:?}: {other:?}"),
        }
    }
    Ok(())
}

#[test]
fn duplicate_names_are_refused() -> Result<()> {
    let same = patch(&zip(&[("aaaa", b"1"), ("bbbb", b"2")])?, b"bbbb", b"aaaa")?;
    let equivalent = patch(
        &zip(&[("x/yy", b"1"), ("bbbbbb", b"2")])?,
        b"bbbbbb",
        b"./x/yy",
    )?;
    for bytes in [same, equivalent] {
        assert!(matches!(
            open(bytes, Limits::default()),
            Err(ArchiveError::DuplicateEntry { .. })
        ));
    }
    Ok(())
}

#[test]
fn symlinks_and_undecodable_names_are_left_out() -> Result<()> {
    let of = |first: &str| -> Result<Vec<u8>> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer.start_file(first, SimpleFileOptions::default())?;
        writer.add_symlink("link", "/etc/passwd", SimpleFileOptions::default())?;
        writer.start_file("abcd", SimpleFileOptions::default())?;
        writer.start_file("kept", SimpleFileOptions::default())?;
        patch(&writer.finish()?.into_inner(), b"abcd", b"ab\x81\x82")
    };
    // In a folder of notes it is what somebody has called a file on an older system.
    let archive = open(of("a.md")?, Limits::default())?;
    let kept: Vec<_> = archive.paths().map(EntryPath::as_str).collect();
    assert_eq!(kept, ["a.md", "abüé", "kept"]);
    assert_eq!(archive.ignored().len(), 1);
    // An export of Trilium has no such name.
    let archive = open(of("!!!meta.json")?, Limits::default())?;
    let kept: Vec<_> = archive.paths().map(EntryPath::as_str).collect();
    assert_eq!(kept, ["!!!meta.json", "kept"]);
    let ignored: Vec<_> = archive
        .ignored()
        .iter()
        .map(|entry| (entry.name.as_str(), entry.reason))
        .collect();
    assert_eq!(
        ignored,
        [
            ("link", IgnoredReason::Symlink),
            ("ab\u{FFFD}\u{FFFD}", IgnoredReason::NameNotUtf8)
        ]
    );
    Ok(())
}

#[test]
fn damage_is_found_when_an_entry_is_read() -> Result<()> {
    let path = EntryPath::parse("a")?;
    let bytes = zip(&[("a", b"the content")])?;

    let changed = patch(&bytes, b"the content", b"the CONTENT")?;
    // The sizes in both headers: a directory that understates what an entry holds.
    let understated = patch(
        &bytes,
        &[11, 0, 0, 0, 11, 0, 0, 0],
        &[11, 0, 0, 0, 3, 0, 0, 0],
    )?;
    // It has all the bytes that are packed, and would end without a word.
    let overstated = patch(
        &bytes,
        &[11, 0, 0, 0, 11, 0, 0, 0],
        &[11, 0, 0, 0, 12, 0, 0, 0],
    )?;
    for bytes in [changed, understated, overstated] {
        let mut archive = open(bytes, Limits::default())?;
        match archive.read(&path, 100) {
            Err(ArchiveError::Corrupt { .. } | ArchiveError::Invalid { .. }) => {}
            other => anyhow::bail!("{other:?}"),
        }
    }
    Ok(())
}

#[test]
fn an_understated_size_cannot_smuggle_out_more() -> Result<()> {
    let content = vec![b'x'; 100_000];
    let bytes = zip_with(CompressionMethod::Deflated, &[("a", &content)])?;
    let real = u32::try_from(content.len())?.to_le_bytes();
    let bytes = patch(&bytes, &real, &10_u32.to_le_bytes())?;
    let mut archive = open(bytes, Limits::default())?;
    let mut out = Vec::new();
    assert!(archive.copy_to(&EntryPath::parse("a")?, &mut out).is_err());
    assert!(out.len() <= 11, "{} bytes came out", out.len());
    Ok(())
}

#[test]
fn files_that_are_not_archives() {
    for bytes in [
        Vec::new(),
        b"PK".to_vec(),
        vec![0; 5000],
        b"<html>".to_vec(),
    ] {
        assert!(matches!(
            open(bytes, Limits::default()),
            Err(ArchiveError::Invalid { .. })
        ));
    }
}

#[test]
fn an_oversized_entry_is_left_out_but_still_judged() -> Result<()> {
    let limits = Limits {
        max_entry_bytes: 100,
        max_total_bytes: 150,
        ..Limits::default()
    };
    let bytes = zip(&[("big", &[b'x'; 101]), ("a", &[b'x'; 100]), ("b", b"small")])?;
    let mut archive = open(bytes, limits)?;
    let kept: Vec<_> = archive.paths().map(EntryPath::as_str).collect();
    assert_eq!(kept, ["a", "b"]);
    let reason = IgnoredReason::TooLarge { size: 101 };
    assert_eq!(archive.ignored().first().map(|e| e.reason), Some(reason));
    assert!(matches!(
        archive.read(&EntryPath::parse("big")?, 1000),
        Err(ArchiveError::EntryTooLarge { size: 101, .. })
    ));

    let total = zip(&[("a", &[b'x'; 100]), ("b", &[b'x'; 100])])?;
    assert!(matches!(
        open(total, limits),
        Err(ArchiveError::TotalTooLarge { limit: 150 })
    ));
    let bomb = vec![0; usize::try_from(RATIO_FLOOR_BYTES)? + 1];
    let files: [(&str, &[u8]); 2] = [("a", &bomb), ("!!!meta.json", b"")];
    let bomb = zip_with(CompressionMethod::Deflated, &files)?;
    assert!(matches!(
        open(bomb, limits),
        Err(ArchiveError::ExpansionTooHigh { .. })
    ));
    let twice = patch(&zip(&[("aa", &[b'x'; 101]), ("bb", b"")])?, b"bb", b"aa")?;
    assert!(matches!(
        open(twice, limits),
        Err(ArchiveError::DuplicateEntry { .. })
    ));
    // Which of the two is meant nobody knows, also if only one of them would be read.
    let one = patch(&zip(&[("aa", &[b'x'; 101]), ("bb", b"")])?, b"bb", b"aa")?;
    let other = patch(&zip(&[("aa", b""), ("bb", &[b'x'; 101])])?, b"bb", b"aa")?;
    for bytes in [one, other] {
        let opened = open(bytes, limits);
        assert!(matches!(opened, Err(ArchiveError::DuplicateEntry { .. })));
    }
    Ok(())
}

#[test]
fn reading_the_same_entry_again_uses_up_a_budget() -> Result<()> {
    let limits = Limits {
        max_read_bytes: 25,
        ..Limits::default()
    };
    let mut archive = open(zip(&[("a", &[b'x'; 10])])?, limits)?;
    let path = EntryPath::parse("a")?;
    assert!(archive.read(&path, 10).is_ok());
    assert!(archive.read(&path, 10).is_ok());
    assert!(matches!(
        archive.read(&path, 10),
        Err(ArchiveError::ReadTooMuch)
    ));
    Ok(())
}
