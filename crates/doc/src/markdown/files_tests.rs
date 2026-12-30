use proptest::prelude::*;
use uuid::Uuid;
use zettel_api::{FileId, FileName};

use super::*;
use crate::markdown::{Losses, Names, Parsed, parse, render};

fn file(id: u128, name: &str, kind: FileKind) -> StoredFile {
    StoredFile {
        id: FileId(Uuid::from_u128(id)),
        name: FileName::try_from(name.to_owned()).unwrap(),
        kind,
        size_bytes: 1,
    }
}

/// A picture and a document.
fn files() -> [StoredFile; 2] {
    [
        file(1, "map.png", FileKind::Image),
        file(2, "plan.pdf", FileKind::Document),
    ]
}

fn address(id: u128) -> String {
    format!("zettel:file/{}", Uuid::from_u128(id))
}

/// The text once its files are stored, and how many of them it does not name.
fn filled(markdown: &str) -> (String, usize) {
    let text = WithFiles::read(markdown.to_owned(), 2).unwrap();
    let Filled { mut texts, others } = fill(&[text], &files());
    (texts.remove(0), others.len())
}

#[test]
fn the_line_of_a_file_shows_it_by_its_kind() {
    let [map, plan] = files();
    assert_eq!(file_line(&map), format!("![map.png]({})", address(1)));
    assert_eq!(file_line(&plan), format!("[plan.pdf]({})", address(2)));
    let sound = file(3, "a [b] *c*.mp3", FileKind::Audio);
    let line = format!("[a \\[b\\] \\*c\\*.mp3]({})", address(3));
    assert_eq!(file_line(&sound), line);
}

#[test]
fn a_file_goes_where_the_text_names_it() {
    let (one, two) = (address(1), address(2));
    for (markdown, expected, others) in [
        ("![a](file:0)", format!("![a]({one})"), 1),
        (
            "See [the *plan*](file:1), and\n\n![](file:0)",
            format!("See [the *plan*]({two}), and\n\n![]({one})"),
            0,
        ),
        // Twice is twice.
        (
            "[a](file:1)\n\n[b](file:1)",
            format!("[a]({two})\n\n[b]({two})"),
            1,
        ),
        ("![a](<file:0> \"t\")", format!("![a](<{one}> \"t\")"), 1),
        ("![a](  file:0  )", format!("![a](  {one}  )"), 1),
        (
            "[a \\](file:1) b](file:0)",
            format!("[a \\](file:1) b]({one})"),
            1,
        ),
        (
            "![a][map]\n\n[map]: file:0",
            format!("![a][map]\n\n[map]: {one}"),
            1,
        ),
        // Of a picture inside of a link a page keeps the link alone, so the picture is shown at the end.
        ("[![a](file:0)](file:1)", format!("[![a]({one})]({two})"), 1),
        // An address that no link uses shows nothing.
        ("a\n\n[map]: file:0", format!("a\n\n[map]: {one}"), 2),
        // The author took a document for a picture.
        ("x ![a](file:1) y", format!("x [a]({two}) y"), 1),
    ] {
        assert_eq!(filled(markdown), (expected, others), "{markdown}");
    }
}

#[test]
fn what_is_no_link_to_a_file_that_came_stays() {
    for markdown in [
        "no file at all",
        "`![a](file:0)`",
        "```\n![a](file:0)\n```",
        "file:0",
        "<file:0>",
        "[a](file:00)",
        "[a](file:)",
        "[a](file:x)",
        "[a](file:///0)",
        "[a](https://example.org/file:0)",
        "\\![a\\](file:0)",
    ] {
        assert_eq!(filled(markdown), (markdown.to_owned(), 2), "{markdown}");
    }
}

/// Before anything is stored.
#[test]
fn a_file_that_did_not_come_is_named_in_the_refusal() {
    let read = |markdown: &str, count| WithFiles::read(markdown.to_owned(), count).err();
    assert_eq!(read("![a](file:0) [b](file:1)", 2), None);
    let missing = |number, count| Some(NoSuchFile { number, count });
    assert_eq!(read("![a](file:0) [b](file:2)", 2), missing(2, 2));
    assert_eq!(read("![a](file:0)", 0), missing(0, 0));
}

/// As the pieces of one change are.
#[test]
fn several_texts_share_the_files() {
    let texts = ["![a](file:0)", "nothing"];
    let texts = texts.map(|text| WithFiles::read(text.to_owned(), 2).unwrap());
    let [map, plan] = files();
    let filled = fill(&texts, &[map, plan.clone()]);
    assert_eq!(
        filled.texts,
        [format!("![a]({})", address(1)), "nothing".to_owned()]
    );
    assert_eq!(filled.others, [file_block(&plan)]);
}

fn kind() -> impl Strategy<Value = FileKind> {
    prop_oneof![
        Just(FileKind::Image),
        Just(FileKind::Audio),
        Just(FileKind::Video),
        Just(FileKind::Document),
    ]
}

proptest! {
    /// Whoever writes the line that they were told shows the file, whatever it is called. And the block that the server
    /// makes itself is written as that line.
    #[test]
    fn the_line_of_a_file_is_the_block_of_that_file(name in "\\PC{1,30}|[\\[\\]()*_`!<>&# .a-c]{1,12}", kind in kind()) {
        let Ok(name) = FileName::try_from(name) else { return Ok(()) };
        let stored = StoredFile { id: FileId(Uuid::from_u128(7)), name, kind, size_bytes: 1 };
        let line = file_line(&stored);
        prop_assert!(!line.contains('\n'));
        let Parsed { blocks, lost } = parse(&line, &Names::default()).unwrap();
        prop_assert_eq!(lost, Losses::new());
        let [Block { content, .. }] = blocks.as_slice() else {
            panic!("{line}: {blocks:?}");
        };
        let shown = match content {
            BlockContent::Image { file_id, .. } => (*file_id, true),
            BlockContent::File { file_id, .. } => (*file_id, false),
            other => panic!("{line}: {other:?}"),
        };
        prop_assert_eq!(shown, (Some(stored.id), kind == FileKind::Image));
        let written = render(&[file_block(&stored)], &Names::default()).unwrap();
        prop_assert_eq!(written.markdown.trim_end_matches('\n'), line);
    }

    /// Every file that came is shown, and the text around the addresses is as it was.
    #[test]
    fn no_file_is_left_out(text in "(!?\\[[a-c]{0,2}\\]\\(file:[01]\\)|[a-c`*\n ]|\\]|\\[|\\(){0,12}") {
        let read = WithFiles::read(text.clone(), 2).unwrap();
        let named = read.shown.clone();
        let filled = fill(&[read], &files());
        prop_assert_eq!(filled.others.len(), 2 - named.len());
        for number in named {
            prop_assert!(filled.texts[0].contains(&address(number as u128 + 1)));
        }
        let back = filled.texts[0].replace(&address(1), "file:0").replace(&address(2), "file:1");
        prop_assert_eq!(back.replace('!', ""), text.replace('!', ""));
    }
}
