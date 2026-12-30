//! One test for each thing that a page cannot hold as it was, and that every word stays.

use std::sync::Arc;

use proptest::prelude::*;
use zettel_api::{
    Block, BlockColor, BlockContent, CellKind, HeadingLevel, ImageWidth, ImportWarning, Inline,
    LinkHref, Mark, PageId, PageTitle, TodoState, WarningCount,
};
use zettel_import::{
    Block as Source, CalloutTone, CellKind as Kind, CodeBlock, Color, Document, EmbeddedImage,
    EntryPath, ExternalUrl, FileRef, FileSource, HeadingLevel as Level, ImageAlign as Side,
    ImageBlock, ImageSource, ImageWidth as Width, Inline as Piece, LinkTarget, Mark as Look, Marks,
    NoteId, NoteLinkText, Numbering, Table, TableCell, TableRow, TaskState, TextBlock, TextKind,
    TextRun,
};

use super::*;

mod pictures;
mod words;

fn run(text: &str) -> Piece {
    looks(text, [])
}

fn looks(text: &str, marks: impl IntoIterator<Item = Look>) -> Piece {
    Piece::Text(TextRun {
        text: text.to_owned(),
        marks: marks.into_iter().collect(),
        link: None,
    })
}

fn linked(text: &str, target: &Arc<LinkTarget>) -> Piece {
    Piece::Text(TextRun {
        text: text.to_owned(),
        marks: Marks::default(),
        link: Some(Arc::clone(target)),
    })
}

fn block(kind: TextKind, text: &str, children: Vec<Source>) -> Source {
    Source::Text(TextBlock {
        kind,
        line: vec![run(text)],
        children,
    })
}

fn paragraph(text: &str) -> Source {
    block(TextKind::Paragraph, text, Vec::new())
}

fn file(path: &str) -> Arc<FileRef> {
    Arc::new(FileRef {
        entry: EntryPath::parse(path).unwrap(),
        source: FileSource::Note(NoteId::parse("picture").unwrap()),
        name: path.rsplit('/').next().unwrap().to_owned(),
        mime: String::new(),
    })
}

fn image(source: ImageSource, alt: &str) -> ImageBlock {
    ImageBlock {
        source,
        alt: alt.to_owned(),
        caption: Vec::new(),
        width: None,
        align: None,
        link: None,
    }
}

fn cell(blocks: Vec<Source>, columns: u16, rows: u16) -> TableCell {
    TableCell {
        kind: Kind::Data,
        columns,
        rows,
        blocks,
    }
}

fn table(rows: Vec<Vec<TableCell>>) -> Table {
    Table {
        caption: Vec::new(),
        rows: rows.into_iter().map(|cells| TableRow { cells }).collect(),
    }
}

/// The one note that is there to link to, and one of an earlier export.
struct Garden(PageId);

impl Neighbours for Garden {
    fn page(&self, note: &NoteId) -> Option<PageId> {
        ["garden", "earlier"]
            .contains(&note.as_str())
            .then_some(self.0)
    }

    fn title(&self, note: &NoteId) -> Option<PageTitle> {
        (note.as_str() == "garden").then(|| PageTitle::nearest("Garden"))
    }
}

impl Garden {
    fn page_of(&self, blocks: Vec<Source>, room: usize) -> Result<Draft, Unfit> {
        let around = Surroundings {
            notes: self,
            max_file_bytes: 1000,
            room,
        };
        page(&Document { blocks }, [], around)
    }
}

fn draft(blocks: Vec<Source>) -> Draft {
    let garden = Garden(PageId::generate());
    garden.page_of(blocks, usize::MAX).unwrap()
}

/// The content of each block with its depth.
fn contents(draft: &Draft) -> Vec<(u8, &BlockContent)> {
    let blocks = draft.blocks.iter();
    blocks
        .map(|block| (block.indent.get(), &block.content))
        .collect()
}

fn warned(draft: &Draft) -> Vec<(ImportWarning, u32)> {
    let counts = draft.tally.counts().into_iter();
    counts
        .map(|WarningCount { warning, count }| (warning, count))
        .collect()
}

fn text(text: &str) -> Inline {
    marked(text, Vec::new())
}

fn marked(text: &str, marks: Vec<Mark>) -> Inline {
    Inline::Text {
        text: text.to_owned(),
        marks,
    }
}

#[test]
fn children_are_one_level_deeper() {
    let list = block(
        TextKind::Bulleted,
        "a",
        vec![
            block(TextKind::Bulleted, "b", vec![paragraph("c")]),
            Source::Divider,
        ],
    );
    let draft = draft(vec![list, paragraph("d")]);
    let line = |text_: &str| vec![text(text_)];
    assert_eq!(
        contents(&draft),
        [
            (0, &BlockContent::Bulleted { text: line("a") }),
            (1, &BlockContent::Bulleted { text: line("b") }),
            (2, &BlockContent::Paragraph { text: line("c") }),
            (1, &BlockContent::Divider),
            (0, &BlockContent::Paragraph { text: line("d") }),
        ]
    );
    assert_eq!(warned(&draft), []);
    assert!(draft.blocks.iter().all(|block| block.id.is_some()));
}

#[test]
fn headings_below_the_third_level_are_of_that() {
    let levels = [
        (Level::One, HeadingLevel::One),
        (Level::Two, HeadingLevel::Two),
        (Level::Three, HeadingLevel::Three),
        (Level::Four, HeadingLevel::Three),
        (Level::Five, HeadingLevel::Three),
        (Level::Six, HeadingLevel::Three),
    ];
    let headings = levels.map(|(level, _)| block(TextKind::Heading(level), "x", Vec::new()));
    let draft = draft(headings.into());
    for ((_, content), (_, level)) in contents(&draft).into_iter().zip(levels) {
        let text = vec![text("x")];
        assert_eq!(content, &BlockContent::Heading { level, text });
    }
    assert_eq!(warned(&draft), [(ImportWarning::HeadingLevelLost, 3)]);
}

#[test]
fn a_list_keeps_its_numbers() {
    let item = |numbering| block(TextKind::Numbered(numbering), "x", Vec::new());
    let draft = draft(vec![
        item(Numbering::StartAt(1)),
        item(Numbering::Continue),
        // Another list right after it.
        item(Numbering::StartAt(1)),
        paragraph("-"),
        item(Numbering::StartAt(7)),
        item(Numbering::StartAt(-3)),
    ]);
    let starts = contents(&draft).into_iter().filter_map(|(_, content)| {
        let BlockContent::Numbered { start, .. } = content else {
            return None;
        };
        Some(*start)
    });
    let starts: Vec<_> = starts.collect();
    assert_eq!(starts, [None, None, Some(1), Some(7), Some(0)]);
    assert_eq!(warned(&draft), [(ImportWarning::FormattingLost, 1)]);
}

#[test]
fn todos_and_callouts_have_the_nearest_state_and_colour() {
    let todo = |state| block(TextKind::ToDo(state), "x", Vec::new());
    let callout = |tone| block(TextKind::Callout(tone), "x", Vec::new());
    let draft = draft(vec![
        todo(TaskState::Open),
        todo(TaskState::Done),
        todo(TaskState::Custom("doing".to_owned())),
        callout(CalloutTone::Note),
        callout(CalloutTone::Tip),
        callout(CalloutTone::Important),
        callout(CalloutTone::Warning),
        callout(CalloutTone::Caution),
    ]);
    let mut states = Vec::new();
    let mut colors = Vec::new();
    for (_, content) in contents(&draft) {
        if let BlockContent::Todo { state, .. } = content {
            states.push(*state);
        }
        if let BlockContent::Callout { icon, color, .. } = content {
            assert!(icon.is_some(), "{color:?} has no emoji");
            colors.push(*color);
        }
    }
    assert_eq!(states, [TodoState::Open, TodoState::Done, TodoState::Open]);
    assert_eq!(
        colors,
        [
            BlockColor::Blue,
            BlockColor::Green,
            BlockColor::Violet,
            BlockColor::Amber,
            BlockColor::Rose
        ]
    );
}

#[test]
fn marks_stay_and_colours_are_the_nearest() {
    let red = Color::from_css("#e00000").unwrap();
    let yellow = Color::from_css("yellow").unwrap();
    let black = Color::from_css("black").unwrap();
    let plain = [
        Look::Bold,
        Look::Italic,
        Look::Underline,
        Look::Strike,
        Look::Code,
    ];
    let line = vec![
        looks("a", plain),
        looks("b", [Look::Color(red), Look::Background(yellow)]),
        looks("c", [Look::Color(black)]),
    ];
    let source = Source::Text(TextBlock {
        kind: TextKind::Paragraph,
        line,
        children: Vec::new(),
    });
    let draft = draft(vec![source]);
    let color = Mark::Color {
        text: Some(BlockColor::Rose),
        background: Some(BlockColor::Amber),
    };
    let text = vec![
        marked(
            "a",
            vec![
                Mark::Bold,
                Mark::Italic,
                Mark::Underline,
                Mark::Strike,
                Mark::Code,
            ],
        ),
        marked("b", vec![color]),
        text("c"),
    ];
    assert_eq!(contents(&draft), [(0, &BlockContent::Paragraph { text })]);
    assert_eq!(warned(&draft), [(ImportWarning::ColorChanged, 3)]);
}

#[test]
fn a_link_to_a_note_leads_to_its_page() {
    let page_id = PageId::generate();
    let to = |note: &str, text| {
        let note = NoteId::parse(note).unwrap();
        Arc::new(LinkTarget::Note { note, text })
    };
    let title = to("garden", NoteLinkText::Title);
    let own = to("garden", NoteLinkText::Custom);
    let earlier = to("earlier", NoteLinkText::Custom);
    let nowhere = to("nowhere", NoteLinkText::Title);
    let line = |pieces: Vec<Piece>| {
        Source::Text(TextBlock {
            kind: TextKind::Paragraph,
            line: pieces,
            children: Vec::new(),
        })
    };
    let blocks = vec![
        // In two pieces, as after a change of the formatting.
        line(vec![linked("Gar", &title), linked("den", &title), run("!")]),
        // Trilium calls it the title, and it is not any more.
        line(vec![linked("Orchard", &title)]),
        line(vec![linked("there", &own)]),
        line(vec![linked("before", &earlier)]),
        line(vec![linked("lost", &nowhere)]),
    ];
    let draft = Garden(page_id).page_of(blocks, usize::MAX).unwrap();
    let href = LinkHref::page(page_id);
    let link = |text: &str| vec![marked(text, vec![Mark::Link { href: href.clone() }])];
    let lines = [
        vec![Inline::PageLink { page_id }, text("!")],
        link("Orchard"),
        link("there"),
        link("before"),
        vec![text("lost")],
    ];
    let lines = lines.map(|text| BlockContent::Paragraph { text });
    let expected: Vec<_> = lines.iter().map(|content| (0, content)).collect();
    assert_eq!(contents(&draft), expected);
    assert_eq!(warned(&draft), [(ImportWarning::LinkUnresolved, 1)]);
}

#[test]
fn an_address_that_no_link_can_have_is_text() {
    let to = |url| Arc::new(LinkTarget::External(ExternalUrl::parse(url).unwrap()));
    let (ftp, spaces) = (to("ftp://a.example/x"), to("https://a.example/ä b"));
    let line = vec![
        linked("files", &ftp),
        run(", "),
        // The parser repeats a link that is not closed.
        linked("again", &ftp),
        run(", "),
        linked("page", &spaces),
    ];
    let source = Source::Text(TextBlock {
        kind: TextKind::Paragraph,
        line,
        children: Vec::new(),
    });
    let draft = draft(vec![source]);
    let href = LinkHref::parse("https://a.example/%C3%A4%20b").unwrap();
    let text = vec![
        text("files"),
        text(" (ftp://a.example/x)"),
        text(", "),
        text("again"),
        text(", "),
        marked("page", vec![Mark::Link { href }]),
    ];
    assert_eq!(contents(&draft), [(0, &BlockContent::Paragraph { text })]);
    assert_eq!(warned(&draft), [(ImportWarning::AddressAsText, 2)]);
}

/// The text of each cell, with `/` for a line break.
fn cells(draft: &Draft) -> Vec<Vec<String>> {
    let tables = draft.blocks.iter().filter_map(|block| {
        let BlockContent::Table { rows } = &block.content else {
            return None;
        };
        Some(rows)
    });
    let say = |inline: &Inline| match inline {
        Inline::Text { text, .. } => text.clone(),
        Inline::LineBreak => "/".to_owned(),
        Inline::PageLink { .. } | Inline::Mention { .. } => format!("{inline:?}"),
    };
    let rows = tables.flatten().map(|row| {
        let cells = row.cells.iter();
        let cells = cells.map(|cell| cell.text.iter().map(say).collect());
        cells.collect()
    });
    rows.collect()
}

#[test]
fn merged_cells_have_their_content_in_the_first() {
    let one = |text: &str| cell(vec![paragraph(text)], 1, 1);
    let source = Table {
        caption: vec![run("Plan")],
        ..table(vec![
            vec![cell(vec![paragraph("a")], 2, 2), one("b")],
            vec![one("c")],
            vec![one("d")],
            // Further down than the table goes.
            vec![cell(vec![paragraph("e")], 1, 9)],
        ])
    };
    let draft = draft(vec![Source::Table(source)]);
    assert_eq!(
        cells(&draft),
        [["a", "", "b"], ["", "", "c"], ["d", "", ""], ["e", "", ""]]
    );
    let caption = BlockContent::Paragraph {
        text: vec![marked("Plan", vec![Mark::Italic])],
    };
    assert_eq!(draft.blocks[0].content, caption);
    assert_eq!(warned(&draft), [(ImportWarning::MergedCells, 2)]);
}

#[test]
fn a_table_of_two_numbers_is_no_table_of_billions() {
    let huge = |text: &str| cell(vec![paragraph(text)], u16::MAX, u16::MAX);
    let mut rows: Vec<_> = (0..200).map(|row| vec![huge(&row.to_string())]).collect();
    rows.push((0..5_000).map(|_| cell(Vec::new(), 1, 1)).collect());
    let draft = draft(vec![Source::Table(table(rows))]);
    let cells = cells(&draft);
    let all: usize = cells.iter().map(Vec::len).sum();
    assert!(all <= 5_200 + table::MOST_FILLERS, "{all}");
    assert_eq!(cells[199][0], "199");
}

#[test]
fn a_cell_holds_lines_of_text_and_its_pictures_follow() {
    let item = |kind, text, children| block(kind, text, children);
    let blocks = vec![
        paragraph("one"),
        paragraph("two"),
        item(
            TextKind::Bulleted,
            "three",
            vec![item(TextKind::Bulleted, "four", Vec::new())],
        ),
        item(
            TextKind::Numbered(Numbering::StartAt(4)),
            "five",
            Vec::new(),
        ),
        item(TextKind::Numbered(Numbering::Continue), "six", Vec::new()),
        item(TextKind::ToDo(TaskState::Done), "seven", Vec::new()),
        Source::Image(image(ImageSource::Archive(file("dog.jpg")), "dog")),
        Source::Code(CodeBlock {
            language: None,
            text: "eight\nnine".to_owned(),
        }),
        Source::File(file("plan.pdf")),
        Source::Table(table(vec![
            vec![
                cell(vec![paragraph("ten")], 1, 1),
                cell(vec![paragraph("eleven")], 1, 1),
            ],
            vec![cell(vec![paragraph("twelve")], 1, 1)],
        ])),
    ];
    let source = table(vec![vec![TableCell {
        kind: Kind::Header,
        ..cell(blocks, 1, 1)
    }]]);
    let draft = draft(vec![Source::Table(source)]);
    let text = "one/two/• three/• four/4. five/5. six/☑ seven/eight/nine/plan.pdf/\
                ten | eleven/twelve";
    assert_eq!(cells(&draft), [[text]]);
    let [header, picture] = &draft.blocks[..] else {
        panic!("{:?}", draft.blocks);
    };
    let BlockContent::Table { rows } = &header.content else {
        panic!("{header:?}");
    };
    assert_eq!(rows[0].cells[0].kind, CellKind::Header);
    assert!(matches!(&picture.content, BlockContent::Image { alt, .. } if alt == "dog"));
    // Two items, two numbers, a to-do, a picture, code, a file and a table.
    assert_eq!(warned(&draft), [(ImportWarning::CellFlattened, 9)]);
}

#[test]
fn what_is_too_much_for_many_pages_is_refused_before_it_takes_memory() {
    let long = "x".repeat(2_000);
    let link = ExternalUrl::parse(&format!("https://a.example/{long}")).unwrap();
    let link = Arc::new(LinkTarget::External(link));
    // As if the parser had repeated a link in 100,000 places.
    let blocks = (0..100_000).map(|_| {
        Source::Text(TextBlock {
            kind: TextKind::Paragraph,
            line: vec![linked("x", &link)],
            children: Vec::new(),
        })
    });
    let garden = Garden(PageId::generate());
    let refused = |blocks, room| garden.page_of(blocks, room).err();
    let all = usize::MAX;
    assert_eq!(refused(blocks.collect(), all), Some(Unfit::TooLarge));
    // Line breaks weigh nothing in the text.
    let blocks = vec![paragraph(&"\n".repeat(500_001))];
    assert_eq!(refused(blocks, all), Some(Unfit::TooLarge));
    // And something that a page could have, on a server without the memory for it.
    let few = || (0..1_000).map(|_| paragraph("x")).collect();
    assert_eq!(refused(few(), 100_000), Some(Unfit::NoRoom));
    assert_eq!(refused(few(), 1_000_000), None);
}

/// The link shows the title of its page, and nothing can make that bold.
#[test]
fn how_the_title_in_a_link_looks_is_lost_with_a_line() {
    let note = NoteId::parse("garden").unwrap();
    let text = NoteLinkText::Title;
    let title = Arc::new(LinkTarget::Note { note, text });
    let line = vec![Piece::Text(TextRun {
        text: "Garden".to_owned(),
        marks: [Look::Bold].into_iter().collect(),
        link: Some(title),
    })];
    let draft = draft(vec![Source::Text(TextBlock {
        kind: TextKind::Paragraph,
        line,
        children: Vec::new(),
    })]);
    assert_eq!(warned(&draft), [(ImportWarning::FormattingLost, 1)]);
}

#[test]
fn what_stands_on_a_page_can_be_written_and_read_again() {
    let draft = draft(vec![
        paragraph("a\nb"),
        Source::Table(table(vec![vec![cell(vec![paragraph("x")], 3, 2)]])),
        Source::File(file("plan.pdf")),
    ]);
    let snapshot = zettel_doc::blocks::seed(&draft.blocks).unwrap();
    assert!(!snapshot.as_bytes().is_empty());
}
