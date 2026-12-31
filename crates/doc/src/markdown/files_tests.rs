use proptest::prelude::*;
use uuid::Uuid;
use zettel_api::{FileId, FileName};

use super::*;
use crate::markdown::{Losses, Parsed, render};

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

/// The text once its files are stored, and how many of them it does not show.
fn filled(markdown: &str) -> (String, usize) {
    let text = WithFiles::read(markdown.to_owned(), 2).unwrap();
    let Filled { mut texts, others } = fill(&[text], &files()).unwrap();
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
        (
            "Look!![plan](file:1)",
            format!("Look!<!-- -->[plan]({two})"),
            1,
        ),
        ("\\![plan](file:1)", format!("\\![plan]({two})"), 1),
        ("\\!![plan](file:1)", format!("\\!<!-- -->[plan]({two})"), 1),
        ("![a][p]\n\n[p]: file:1", format!("[a][p]\n\n[p]: {two}"), 1),
        // Behind a `]` it would be a link to what its name is defined as.
        (
            "[b]![p](file:1)\n\n[p]: https://example.org",
            format!("[b]<!-- -->[p]({two})\n\n[p]: https://example.org"),
            1,
        ),
        // Its name alone would be the box of a to-do, or a name for another address.
        (
            "- ![x] a\n\n[x]: file:1",
            format!("- [x][] a\n\n[x]: {two}"),
            1,
        ),
        (
            "![x]: a\n\n[x]: file:1",
            format!("[x][]: a\n\n[x]: {two}"),
            1,
        ),
        // Without its `!` the picture would be a link, and end the one that it is in.
        ("[![a](file:1)](file:0)", format!("[![a]({two})]({one})"), 1),
        // Written in a way that is not found here: the address stays, which no link of a page can have.
        ("![a](file\\:0)", "![a](file\\:0)".to_owned(), 2),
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

/// So nobody has to read a long text once more for files that it cannot name.
#[test]
fn a_text_that_names_a_file_is_known_at_a_glance() {
    for (markdown, may) in [
        ("![a](file:0)", true),
        ("[a][b]\n\n[b]: file:12", true),
        ("see [this](zettel:file/7) file", false),
        ("", false),
    ] {
        assert_eq!(names_files(markdown), may, "{markdown}");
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
    for (count, words) in [
        (0, "no file came with it"),
        (1, "one file came with it, which is `file:0`"),
        (2, "2 files came with it: the first is `file:0`"),
    ] {
        let said = NoSuchFile { number: 7, count }.to_string();
        assert_eq!(said, format!("the text names `file:7`, and {words}"));
    }
}

/// What makes no page has none that could show a file.
#[test]
fn a_text_that_is_too_much_for_a_page_is_refused() {
    let text = WithFiles::read("- a\n".repeat(20_001), 2).unwrap();
    let refused = fill(&[text], &files());
    assert!(matches!(refused, Err(ParseError::TooManyBlocks { .. })));
}

/// The files that somebody sees on a page with this Markdown and these blocks after it. This looks at the blocks by itself,
/// or it would only repeat what `fill` thinks.
fn seen_on(markdown: &str, others: &[Block]) -> BTreeSet<FileId> {
    let mut blocks = parse(markdown, &Names::default()).unwrap().blocks;
    blocks.extend_from_slice(others);
    let written = serde_json::to_string(&blocks).unwrap();
    let is_seen = |file: &StoredFile| {
        let id = Some(file.id);
        let is_block = |block: &Block| match file.kind {
            FileKind::Image => matches!(
                &block.content,
                BlockContent::Image { file_id, .. } | BlockContent::File { file_id, .. } if *file_id == id
            ),
            FileKind::Audio | FileKind::Video | FileKind::Document => {
                matches!(&block.content, BlockContent::File { file_id, .. } if *file_id == id)
            }
        };
        let in_a_line = format!("\"href\":\"{}\"", LinkHref::file(file.id).as_str());
        blocks.iter().any(is_block) || written.contains(&in_a_line)
    };
    let seen = files().into_iter().filter(is_seen);
    seen.map(|file| file.id).collect()
}

/// As the pieces of one change are.
#[test]
fn several_texts_share_the_files() {
    let texts = ["![a](file:0)", "nothing"];
    let texts = texts.map(|text| WithFiles::read(text.to_owned(), 2).unwrap());
    let [map, plan] = files();
    let filled = fill(&texts, &[map, plan.clone()]).unwrap();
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

/// Links and pictures, also with another `!` before them, inside of each other, and with their address elsewhere, among signs
/// that change what they are. What is in the brackets of one is also what another address is called, so whatever loses a sign
/// can be taken for something else.
const TEXT_WITH_FILES: &str = "(!{0,2}\\[[abpq]{0,2}\\]\\(file:[01]\\)|!?\\[!{0,2}\\[a\\]\\(file:[01]\\)\\]\\(file:[01]\\)|!{0,2}\\[[ap]\\]\\[[pq]\\]|!{0,2}\\[[pqx]\\](\\[\\])?|\n\n\\[[pqx]\\]: (file:[01]|z:z)\n\n|\n- |: |[a-c`*!\\\\\n ]|\\]|\\[|\\(){0,12}";

/// What Markdown makes of a text whose files are the ones of [`files`], or are not there yet: the same in both, but that a
/// picture of the document is a link to it. `None` if there is a link in a picture, which cannot be in a link.
fn read_as(markdown: &str) -> Option<String> {
    let mut events: Vec<_> = parser(markdown).collect();
    events.retain(|event| *event != Event::InlineHtml(SEPARATOR.into()));
    let mut pictures = 0;
    let has_link_in_picture = events.iter().any(|event| {
        pictures += i32::from(matches!(event, Event::Start(Tag::Image { .. })));
        pictures -= i32::from(*event == Event::End(TagEnd::Image));
        pictures > 0 && matches!(event, Event::Start(Tag::Link { .. }))
    });
    let said: String = events.iter().map(said_by).collect();
    let said = said.replace(&address(1), "file:0");
    (!has_link_in_picture).then(|| said.replace(&address(2), "file:1"))
}

fn said_by(event: &Event<'_>) -> String {
    if let Event::Text(text) = event {
        return text.to_string();
    }
    if let Event::Start(Tag::Image { dest_url, .. }) = event
        && ![address(2).as_str(), "file:1"].contains(&&**dest_url)
    {
        return format!("![{dest_url}|");
    }
    if let Event::Start(Tag::Image { dest_url, .. } | Tag::Link { dest_url, .. }) = event {
        return format!("[{dest_url}|");
    }
    if matches!(event, Event::End(TagEnd::Image | TagEnd::Link)) {
        return "]".to_owned();
    }
    format!("<{event:?}>")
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
        let Parsed { blocks, lost, .. } = parse(&line, &Names::default()).unwrap();
        prop_assert_eq!(lost, Losses::new());
        let [Block { content, .. }] = blocks.as_slice() else {
            panic!("{line}: {blocks:?}");
        };
        let shown = if let BlockContent::Image { file_id, .. } = content {
            (*file_id, true)
        } else if let BlockContent::File { file_id, .. } = content {
            (*file_id, false)
        } else {
            panic!("{line}: {content:?}")
        };
        prop_assert_eq!(shown, (Some(stored.id), kind == FileKind::Image));
        let written = render(&[file_block(&stored)], &Names::default()).unwrap();
        prop_assert_eq!(written.markdown.trim_end_matches('\n'), line);
    }

    /// Every file that came is seen on the page, and none is at the end that the text shows. The text around the addresses is
    /// as it was.
    #[test]
    fn no_file_is_left_out(text in TEXT_WITH_FILES) {
        let read = WithFiles::read(text.clone(), 2).unwrap();
        let Filled { texts, others } = fill(&[read], &files()).unwrap();
        let all: BTreeSet<_> = files().map(|file| file.id).into();
        prop_assert_eq!(seen_on(&texts[0], &others), all, "{}", texts[0]);
        let shown = seen_on(&texts[0], &[]);
        for block in &others {
            let at_the_end = links(std::slice::from_ref(block)).files;
            prop_assert!(shown.is_disjoint(&at_the_end), "{}", texts[0]);
        }
        let back = texts[0].replace(&address(1), "file:0").replace(&address(2), "file:1");
        let without = |text: String| [SEPARATOR, "[]", "!"].iter().fold(text, |text, sign| text.replace(sign, ""));
        prop_assert_eq!(without(back), without(text));
    }

    /// Whatever stands around a file, naming it changes nothing else: no word becomes a link, and no link a word.
    #[test]
    fn the_rest_of_the_text_says_what_it_said(text in TEXT_WITH_FILES) {
        let read = WithFiles::read(text.clone(), 2).unwrap();
        let Filled { texts, .. } = fill(&[read], &files()).unwrap();
        if let Some(before) = read_as(&text) {
            prop_assert_eq!(read_as(&texts[0]), Some(before), "{}\n---\n{}", text, texts[0]);
        }
    }
}
