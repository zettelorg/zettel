//! Folders of notes, as somebody can have packed them.

use std::io::Cursor;
use std::time::Instant;

use anyhow::{Context as _, Result};
use proptest::prelude::*;
use zettel_doc::markdown::{Address, Dialect};
use zettel_import::{
    Archive, Front, ImportError, Kind, Leaf, Limits, MetaError, Program, Thing, Vault, Written,
};

use crate::support::{Reader, zip};

type Files<'a> = &'a [(&'a str, &'a str)];

fn open_with(files: Files<'_>, limits: &Limits) -> Result<Vault<Reader>> {
    let files: Vec<_> = files
        .iter()
        .map(|(name, text)| (*name, text.as_bytes()))
        .collect();
    let archive = Archive::open(Cursor::new(zip(&files)?), limits)?;
    assert_eq!(Program::of(&archive), Some(Program::Notes));
    Ok(Vault::of(archive, limits)?)
}

fn open(files: Files<'_>) -> Result<Vault<Reader>> {
    open_with(files, &Limits::default())
}

fn leaf<'v>(vault: &'v Vault<Reader>, id: &str) -> Result<(usize, &'v Leaf)> {
    let mut leaves = vault.leaves().iter().enumerate();
    leaves
        .find(|(_, leaf)| leaf.id == id)
        .context(id.to_owned())
}

/// What a link in a note leads to, by its path.
fn leads(vault: &Vault<Reader>, from: &str, address: Address<'_>) -> Result<Option<String>> {
    let (from, _) = leaf(vault, from)?;
    Ok(vault.leads(from, address).map(|thing| match thing {
        Thing::Page(place) => vault.leaves()[place].id.clone(),
        Thing::File(place) => vault.files()[place].id.clone(),
    }))
}

#[test]
fn a_folder_says_by_itself_whose_it_is() -> Result<()> {
    let of = |files: Files<'_>| -> Result<Dialect> { Ok(open(files)?.dialect()) };
    assert_eq!(of(&[("a.md", "#tag and [[b]]")])?, Dialect::Markdown);
    assert_eq!(
        of(&[("a.md", "[b](b.md)"), ("b.md", "")])?,
        Dialect::Markdown
    );
    // A link by name to something that is there.
    assert_eq!(of(&[("a.md", "[[b]]"), ("x/b.md", "")])?, Dialect::Obsidian);
    assert_eq!(
        of(&[("a.md", "`[[b]]`"), ("x/b.md", "")])?,
        Dialect::Markdown
    );
    assert_eq!(
        of(&[("v/a.md", ""), ("v/.obsidian/app.json", "{}")])?,
        Dialect::Obsidian
    );
    for none in [
        ("a.html", "x"),
        (".trash/a.md", "x"),
        ("__MACOSX/._a.md", "x"),
    ] {
        let archive = Archive::open(
            Cursor::new(zip(&[(none.0, none.1.as_bytes())])?),
            &Limits::default(),
        )?;
        assert_eq!(Program::of(&archive), None);
    }
    Ok(())
}

#[test]
fn a_link_leads_where_obsidian_goes() -> Result<()> {
    use Address::{Name, Relative};
    let vault = open(&[
        ("v/.obsidian/app.json", ""),
        ("v/Note.md", ""),
        ("v/a/Note.md", ""),
        ("v/a/b/Note.md", ""),
        ("v/a/b/Only.md", ""),
        ("v/a/b/from.md", ""),
        ("v/x/caf\u{e9} one.md", ""),
        ("v/x/pic.PNG", ""),
        ("v/x/index.md", ""),
    ])?;
    let from = "/a/b/from.md";
    for (address, expected) in [
        // The whole path, then beside it, then the one with the fewest folders above.
        (Name("Note"), Some("/Note.md")),
        (Name("a/note"), Some("/a/Note.md")),
        (Name("b/Note.md"), Some("/a/b/Note.md")),
        (Name("only"), Some("/a/b/Only.md")),
        (Name("CAFE\u{301} ONE"), Some("/x/caf\u{e9} one.md")),
        (Name("pic.png"), Some("/x/pic.PNG")),
        (Name("../Note"), Some("/a/Note.md")),
        (Name("nly"), None),
        (Name("Note/Only"), None),
        (
            Relative("../../x/caf%C3%A9%20one.md"),
            Some("/x/caf\u{e9} one.md"),
        ),
        (Relative("../../x/"), Some("/x/")),
        (Relative("/x"), Some("/x/")),
        (Relative("Only"), Some("/a/b/Only.md")),
        (Relative("../../../x/pic.PNG"), None),
        (Relative("x/pic.PNG"), Some("/x/pic.PNG")),
    ] {
        assert_eq!(
            leads(&vault, from, address)?.as_deref(),
            expected,
            "{address:?}"
        );
    }
    // In plain Markdown a way to a file is only that.
    let plain = open(&[("a.md", ""), ("x/b.md", "")])?;
    assert_eq!(leads(&plain, "/a.md", Relative("b.md"))?, None);
    assert_eq!(
        leads(&plain, "/a.md", Relative("x/b.md"))?.as_deref(),
        Some("/x/b.md")
    );
    Ok(())
}

#[test]
fn a_note_says_what_its_page_is() -> Result<()> {
    let top = "---\ntitle: \"A title\"\nAliases: [One, \"\"]\ntags: \"#x, y/z\"\ncreated: 2024-01-02\nmood: fine\ndate: 2020-01-01\nalias: Two\n---\n# Not this\n#z #7 `#no`";
    let vault_files = [
        ("a.md", top),
        ("b.md", "# Heading\ntext"),
        ("c.md", "text\n# Later"),
        (".obsidian/x", ""),
    ];
    let mut vault = open(&vault_files)?;
    let titles = |vault: &Vault<Reader>| {
        vault
            .leaves()
            .iter()
            .map(|it| it.title.as_str().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(titles(&vault), ["A title", "b", "c"]);
    let (place, a) = leaf(&vault, "/a.md")?;
    let names: Vec<_> = a.other_names.iter().map(|name| name.as_str()).collect();
    assert_eq!(names, ["One", "Two", "a"]);
    assert_eq!(a.tags, ["x", "y/z", "z"]);
    let made = a.times.context("no time")?.0;
    assert_eq!(serde_json::to_value(made)?, "2024-01-02T00:00:00.000000Z");
    // What the page has already is not said twice.
    let Some(Written::Note {
        front: Front::Properties(rest),
        text,
        ..
    }) = vault.written(place, 1 << 20)?
    else {
        anyhow::bail!("no note");
    };
    assert_eq!(
        rest.iter().map(|it| &*it.name).collect::<Vec<_>>(),
        ["mood", "date"]
    );
    assert!(text.starts_with("# Not this"));

    let plain = open(&vault_files[..3])?;
    assert_eq!(titles(&plain), ["A title", "Heading", "Later"]);
    assert_eq!(leaf(&plain, "/a.md")?.1.tags, ["x", "y/z"]);
    Ok(())
}

#[test]
fn nothing_of_a_folder_goes_without_a_word() -> Result<()> {
    let vault = open(&[
        ("a.md", "![](shown.png)"),
        ("shown.png", ""),
        ("loose.png", ""),
        ("alone/x/deep.pdf", ""),
        ("notes/b.md", ""),
        ("notes/files/c.pdf", ""),
        (".git/config", ""),
        ("notes/.DS_Store", ""),
    ])?;
    assert_eq!(vault.hidden(), 2);
    let files = |id: &str| -> Result<Vec<String>> {
        let (_, leaf) = leaf(&vault, id)?;
        Ok(leaf
            .files
            .iter()
            .map(|at| vault.files()[*at].id.clone())
            .collect())
    };
    assert_eq!(files("/notes/")?, ["/notes/files/c.pdf"]);
    // Those that nobody would find, on a page of their own at the end.
    assert_eq!(files("/")?, ["/alone/x/deep.pdf", "/loose.png"]);
    let last = vault.leaves().last().context("no page")?;
    assert_eq!((last.kind, last.title.as_str()), (Kind::Files, "Files"));
    Ok(())
}

/// A name that a hundred thousand files have, links in circles and long paths take no more than their share.
#[test]
fn hostile_folders_take_no_more_than_their_share() -> Result<()> {
    let many: Vec<(String, String)> = (0..20_000)
        .map(|at| {
            (
                format!("{at}/Same.md"),
                "[[Same]] [[same]] [x](../0/Same.md)".to_owned(),
            )
        })
        .chain([(".obsidian/x".to_owned(), String::new())])
        .collect();
    let circle = [
        ("a.md".to_owned(), "[[b]] ![[b]] ![[a]]".to_owned()),
        ("b.md".to_owned(), "![[a]]".to_owned()),
    ];
    let front = [
        (
            "a.md".to_owned(),
            format!("---\n{}\n---\nx", "a: &a [*a, *a]\n".repeat(100_000)),
        ),
        (
            "b.md".to_owned(),
            format!("---\n{}: 1\n---\nx", "[".repeat(500_000)),
        ),
        (
            "c.md".to_owned(),
            format!("---\n{}", "k: v\n".repeat(200_000)),
        ),
    ];
    let signs = [
        ("a.md".to_owned(), "[[*`#a ".repeat(200_000)),
        ("b.md".to_owned(), "> ".repeat(500_000)),
    ];
    let deep: Vec<_> = (0..50)
        .map(|at| (format!("{}{at}.md", "d/".repeat(1_500)), String::new()))
        .collect();
    for (name, files) in [
        ("many", &many[..]),
        ("circle", &circle),
        ("front", &front),
        ("signs", &signs),
        ("deep", &deep),
    ] {
        let files: Vec<_> = files
            .iter()
            .map(|(name, text)| (name.as_str(), text.as_bytes()))
            .collect();
        let packed = zip(&files)?;
        for max_held_bytes in [8 << 20, 128 << 20] {
            let limits = Limits {
                max_held_bytes,
                max_expansion_ratio: u64::MAX,
                ..Limits::default()
            };
            let (packed, mut opened, begun) = (packed.clone(), None, Instant::now());
            let taken = allocation_counter::measure(|| {
                let archive = Archive::open(Cursor::new(packed), &limits);
                opened = Some(
                    archive
                        .map_err(ImportError::from)
                        .and_then(|archive| Vault::of(archive, &limits)),
                );
            });
            let most = u64::try_from(max_held_bytes)? + (4 << 20);
            assert!(
                taken.bytes_max <= most,
                "{name}: {taken:?} of {max_held_bytes}"
            );
            assert!(
                begun.elapsed().as_secs() < 60,
                "{name}: {:?}",
                begun.elapsed()
            );
            match opened.context("it was not called")? {
                Ok(vault) => assert!(vault.held_bytes() <= max_held_bytes),
                Err(ImportError::Meta(MetaError::TooManyDetails)) if max_held_bytes < 128 << 20 => {
                }
                Err(error) => anyhow::bail!("{name}: {error}"),
            }
        }
    }
    Ok(())
}

#[test]
fn a_note_is_read_or_there_is_nothing_of_it() -> Result<()> {
    let long = "word ".repeat(10_000);
    let limits = Limits {
        max_body_bytes: 1_000,
        ..Limits::default()
    };
    let mut vault = open_with(&[("a.md", "x"), ("b.md", &long)], &limits)?;
    assert!(matches!(
        vault.written(0, 0),
        Err(ImportError::NoRoom { .. })
    ));
    assert!(vault.written(0, 100)?.is_some());
    assert_eq!(vault.written(1, 1 << 20)?, None);
    assert_eq!(vault.written(7, 1 << 20)?, None);
    assert!(vault.leaves()[1].note.is_some());
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Whatever the names are: each file is a page or a file, each page is there once, below one that comes before it, and has
    /// an id of its own.
    #[test]
    fn every_file_has_a_place(
        paths in prop::collection::btree_set("([ab.]|A|index|README|a\u{301}){1,2}(/([abc]|b\\.md|a\\.canvas|c\\.png)){0,3}(\\.md|\\.png)?", 1..25),
    ) {
        let files: Vec<(&str, &str)> = paths.iter().map(|path| (path.as_str(), "[[a]] #t")).collect();
        let bytes: Vec<_> = files.iter().map(|(name, text)| (*name, text.as_bytes())).collect();
        let Ok(archive) = Archive::open(Cursor::new(zip(&bytes).unwrap()), &Limits::default()) else {
            return Ok(());
        };
        let count = archive.paths().count();
        let vault = Vault::of(archive, &Limits::default()).unwrap();
        let notes = vault.leaves().iter().filter(|leaf| leaf.note.is_some()).count();
        prop_assert_eq!(notes + vault.files().len() + vault.hidden(), count);
        let ids: std::collections::BTreeSet<&str> = vault.leaves().iter().map(|leaf| &*leaf.id).collect();
        prop_assert_eq!(ids.len(), vault.leaves().len());
        for (at, leaf) in vault.leaves().iter().enumerate() {
            prop_assert!(leaf.parent.is_none_or(|parent| parent < at));
            prop_assert!(leaf.id.starts_with('/'));
        }
    }
}
