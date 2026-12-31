//! Where a long note is divided, and that nothing of it is lost there.

use proptest::prelude::*;
use zettel_api::{
    BlockId, CellKind, CellSpan, Inline, LinkHref, LongLines, Mark, TableCell, TableRow,
};

use super::*;
use crate::imports::blocks::FileContent;

const PLENTY: Space = Space {
    room: usize::MAX,
    is_all: true,
    most_of_page: usize::MAX,
};

fn block(depth: u8, content: BlockContent) -> Block {
    Block {
        id: Some(BlockId::generate()),
        indent: Indent::try_from(depth).unwrap(),
        content,
    }
}

fn line(text: &str) -> Vec<Inline> {
    let (text, marks) = (text.to_owned(), Vec::new());
    vec![Inline::Text { text, marks }]
}

fn paragraph(depth: u8, text: &str) -> Block {
    block(depth, BlockContent::Paragraph { text: line(text) })
}

fn item(depth: u8, start: Option<u32>, text: &str) -> Block {
    let text = line(text);
    block(depth, BlockContent::Numbered { start, text })
}

fn file(id: FileId) -> Block {
    let name = "plan.pdf".to_owned();
    block(
        0,
        BlockContent::File {
            file_id: Some(id),
            name,
        },
    )
}

fn divided(blocks: Vec<Block>, files: Vec<WantedFile>) -> (Vec<Part>, Tally) {
    let mut tally = Tally::default();
    let draft = Draft {
        blocks,
        files,
        ..Draft::default()
    };
    let title = PageTitle::nearest("Log");
    let parts = parts(draft, &title, &mut tally, (PLENTY, &|| false)).unwrap();
    (parts, tally)
}

fn text(block: &Block) -> String {
    let line = block.content.as_line().map_or(&[][..], |(_, line)| line);
    let texts = line.iter().map(|inline| match inline {
        Inline::Text { text, .. } => text.as_str(),
        Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => "",
    });
    texts.collect()
}

#[test]
fn a_page_has_twenty_thousand_blocks_and_the_next_one_the_rest() {
    let many = |count: usize| (0..count).map(|it| paragraph(0, &it.to_string())).collect();
    let (whole, tally) = divided(many(20_000), Vec::new());
    assert_eq!((whole.len(), whole[0].blocks.len()), (1, 20_000));
    assert_eq!(tally, Tally::default());

    let (parts, tally) = divided(many(45_000), Vec::new());
    let lengths: Vec<_> = parts.iter().map(|part| part.blocks.len()).collect();
    // The last one of each but the last says where it goes on.
    assert_eq!(lengths, [20_000, 20_000, 5_002]);
    let titles: Vec<_> = parts.iter().map(|part| part.title.as_str()).collect();
    assert_eq!(titles, ["Log", "Log (2)", "Log (3)"]);
    assert_eq!(parts[0].id, None);
    for (part, next) in parts.iter().zip(&parts[1..]) {
        let last = part.blocks.last().unwrap();
        let named = links(std::slice::from_ref(last)).pages;
        assert_eq!(named.into_iter().collect::<Vec<_>>(), [next.id.unwrap()]);
        assert_eq!(text(last), "Goes on in ");
    }
    let mut expected = Tally::default();
    expected.add(ImportWarning::ContinuedOnSubpages, 2);
    assert_eq!(tally, expected);
}

/// 19 blocks on a page.
fn small() -> Weight {
    Weight::PAGE.divided(1_000)
}

#[test]
fn what_belongs_together_stays_so() {
    let mut blocks = vec![paragraph(0, "first")];
    for part in 0..4 {
        blocks.push(paragraph(0, &format!("head {part}")));
        blocks.extend((0..9).map(|_| paragraph(1, "below")));
    }
    let parts = cut(&blocks, &small()).unwrap();
    let starts: Vec<_> = parts.iter().map(|part| text(&part[0])).collect();
    assert_eq!(starts, ["first", "head 1", "head 2"]);
}

#[test]
fn without_a_place_on_the_first_level_the_rest_moves_up() {
    let mut blocks = vec![item(0, None, "one"), item(0, None, "two")];
    blocks.extend((0..30).map(|number| item(1, None, &format!("below {number}"))));
    blocks.push(paragraph(2, "deep"));
    blocks.push(item(0, None, "three"));
    let parts = cut(&blocks, &small()).unwrap();
    let [first, middle, second] = &parts[..] else {
        panic!("{parts:?}");
    };
    // Before the last place on the first level, and then where there is none.
    assert_eq!((first.len(), middle.len()), (1, 19));
    let rest: Vec<_> = second
        .iter()
        .map(|block| {
            let BlockContent::Numbered { start, .. } = block.content else {
                return (block.indent.get(), None, text(block));
            };
            (block.indent.get(), start, text(block))
        })
        .collect();
    assert_eq!(rest[0], (0, Some(19), "below 18".to_owned()));
    assert_eq!(rest[1], (0, None, "below 19".to_owned()));
    assert_eq!(rest[12], (1, None, "deep".to_owned()));
    // It is in the list above now, but has the number that it had.
    assert_eq!(rest[13], (0, Some(3), "three".to_owned()));
}

#[test]
fn a_file_on_two_pages_is_two_files() {
    let (twice, once) = (FileId::generate(), FileId::generate());
    let wanted = [twice, once].map(|id| WantedFile {
        id,
        name: "plan.pdf".to_owned(),
        content: FileContent::Embedded(vec![1]),
    });
    let mut blocks = vec![file(twice), file(once)];
    blocks.extend((0..20_000).map(|_| paragraph(0, "x")));
    blocks.push(file(twice));
    let (parts, _) = divided(blocks, wanted.into());
    let ids = |part: &Part| -> Vec<FileId> { part.files.iter().map(|file| file.id).collect() };
    let named = |part: &Part| -> Vec<FileId> { links(&part.blocks).files.into_iter().collect() };
    let (first, second) = (&parts[0], &parts[1]);
    assert_eq!((ids(first).len(), ids(second).len()), (2, 1));
    assert_eq!((ids(first), ids(second)), (named(first), named(second)));
    assert!(!ids(first).contains(&ids(second)[0]));
}

#[test]
fn more_files_than_a_page_can_have_are_on_several() {
    let ids: Vec<_> = (0..2_500).map(|_| FileId::generate()).collect();
    let wanted = ids.iter().map(|id| WantedFile {
        id: *id,
        name: "p.png".to_owned(),
        content: FileContent::Embedded(vec![1]),
    });
    let blocks = ids.iter().map(|id| file(*id)).collect();
    let (parts, _) = divided(blocks, wanted.collect());
    let counts: Vec<_> = parts.iter().map(|part| part.files.len()).collect();
    assert_eq!(counts, [2_000, 500]);
}

/// A server with little memory makes more pages of it, and not none.
#[test]
fn pages_are_as_small_as_the_memory_for_them() {
    let of = |room: usize, is_all: bool| {
        let draft = Draft {
            blocks: (0..5_000).map(|_| paragraph(0, "x")).collect(),
            ..Draft::default()
        };
        let space = Space {
            room,
            is_all,
            most_of_page: usize::MAX,
        };
        let title = PageTitle::nearest("Log");
        let parts = parts(draft, &title, &mut Tally::default(), (space, &|| false));
        parts.map(|parts| parts.len())
    };
    assert_eq!(of(100 << 20, true), Ok(1));
    // As long as there may be more, it is asked for.
    assert_eq!(of(10 << 20, false), Err(Unfit::NoRoom));
    let few = of(10 << 20, true).unwrap();
    assert!((2..=8).contains(&few), "{few}");
}

/// Nobody can divide it, and its document is as large as one may be.
#[test]
fn one_block_that_no_page_can_hold_is_too_much() {
    let text = "x".repeat(16 << 20);
    let code = block(
        0,
        BlockContent::Code {
            language: None,
            long_lines: LongLines::default(),
            text,
        },
    );
    let draft = Draft {
        blocks: vec![paragraph(0, "a"), code],
        ..Draft::default()
    };
    let title = PageTitle::nearest("");
    let refused = parts(draft, &title, &mut Tally::default(), (PLENTY, &|| false));
    assert_eq!(refused.err(), Some(Unfit::TooLarge));
}

fn table(rows: usize, cell: impl Fn(usize) -> Vec<Inline>) -> Block {
    let row = |row: usize| TableRow {
        cells: (0..3)
            .map(|column| TableCell {
                kind: CellKind::Data,
                columns: CellSpan::MIN,
                rows: CellSpan::MIN,
                text: cell(row * 3 + column),
            })
            .collect(),
    };
    let rows = (0..rows).map(row).collect();
    block(0, BlockContent::Table { rows })
}

/// Its document would be small, and an open page with it large.
#[test]
fn a_table_with_more_cells_than_a_page_can_have_is_too_much() {
    let title = PageTitle::nearest("");
    let of = |rows: usize| {
        let blocks = vec![table(rows, |_| Vec::new())];
        let draft = Draft {
            blocks,
            ..Draft::default()
        };
        parts(draft, &title, &mut Tally::default(), (PLENTY, &|| false)).err()
    };
    assert_eq!((of(16_000), of(17_000)), (None, Some(Unfit::TooLarge)));
}

/// Nothing can divide a table, so those beyond the 2,000 are only named.
#[test]
fn a_table_with_more_files_than_a_page_can_have_keeps_the_first() {
    let ids: Vec<_> = (0..2_100).map(|_| FileId::generate()).collect();
    let wanted = ids.iter().map(|id| WantedFile {
        id: *id,
        name: "plan.pdf".to_owned(),
        content: FileContent::Embedded(vec![1]),
    });
    let link = |number: usize| {
        let href = LinkHref::file(ids[number]);
        let (text, marks) = ("plan".to_owned(), vec![Mark::Link { href }]);
        vec![Inline::Text { text, marks }]
    };
    let (parts, tally) = divided(vec![table(700, link)], wanted.collect());
    assert_eq!((parts.len(), parts[0].files.len()), (1, 2_000));
    let named: Vec<_> = links(&parts[0].blocks).files.into_iter().collect();
    let kept: Vec<_> = parts[0].files.iter().map(|file| file.id).collect();
    assert_eq!(named, kept);
    let mut expected = Tally::default();
    expected.add(ImportWarning::FilesLeftOut, 100);
    assert_eq!(tally, expected);
}

/// Making its documents would take a while.
#[test]
fn a_long_note_is_given_up_with_its_import() {
    let blocks = (0..10_000).map(|_| paragraph(0, "x")).collect();
    let draft = Draft {
        blocks,
        ..Draft::default()
    };
    let title = PageTitle::nearest("");
    let given_up = parts(draft, &title, &mut Tally::default(), (PLENTY, &|| true));
    assert_eq!(given_up.err(), Some(Unfit::TooLarge));
}

/// 12 MiB of text and 8 more are not on one page, whatever the number of blocks.
#[test]
fn long_texts_are_divided_as_well() {
    let long = |size: usize| {
        let text = "x".repeat(size);
        block(
            0,
            BlockContent::Code {
                language: None,
                long_lines: LongLines::default(),
                text,
            },
        )
    };
    let (parts, _) = divided(
        vec![long(12 << 20), long(4 << 20), long(4 << 20)],
        Vec::new(),
    );
    let lengths: Vec<_> = parts.iter().map(|part| part.blocks.len()).collect();
    assert_eq!(lengths, [2, 2]);
}

fn blocks() -> impl Strategy<Value = Vec<Block>> {
    let block = (0..4_u8, 0..4_u8, prop::option::weighted(0.1, 1..9_u32));
    prop::collection::vec(block, 0..120).prop_map(|blocks| {
        let blocks = blocks.into_iter().enumerate();
        let blocks: Vec<Block> = blocks
            .map(|(index, (depth, kind, start))| match kind {
                0 => paragraph(depth, &index.to_string()),
                _ => item(depth, start, &index.to_string()),
            })
            .collect();
        // As a page has them: at most one level deeper than the one before.
        let mut most = 0;
        let mut sound = Vec::new();
        for mut block in blocks {
            let depth = block.indent.get().min(most);
            block.indent = Indent::try_from(depth).unwrap();
            most = depth + 1;
            sound.push(block);
        }
        sound
    })
}

fn numbers(blocks: &[Block]) -> Vec<Option<u32>> {
    let mut numbers = ListNumbers::default();
    let shown = blocks.iter().map(|block| {
        let number = numbers.next(block.indent, &block.content);
        number.map(|it| it.number)
    });
    shown.collect()
}

proptest! {
    #[test]
    fn every_block_is_there_in_order_with_its_number(blocks in blocks()) {
        let parts = cut(&blocks, &small()).unwrap();
        for part in &parts {
            prop_assert!(part.len() <= 20);
            prop_assert!(part.first().is_none_or(|first| first.indent == Indent::MIN));
        }
        let all: Vec<Block> = parts.concat();
        let ids = |blocks: &[Block]| blocks.iter().map(|it| it.id.clone()).collect::<Vec<_>>();
        prop_assert_eq!(ids(&all), ids(&blocks));
        let shown: Vec<_> = parts.iter().flat_map(|part| numbers(part)).collect();
        prop_assert_eq!(shown, numbers(&blocks));
    }
}

/// A page of Zettel has no more files than any other, and none of them is lost for that.
#[test]
fn a_page_with_too_many_files_goes_on_also_if_it_was_one() {
    let most = Weight::PAGE.files;
    let ids: Vec<FileId> = (0..most + 5).map(|_| FileId::generate()).collect();
    let files = ids.iter().map(|id| WantedFile {
        id: *id,
        name: "plan.pdf".to_owned(),
        content: FileContent::Embedded(vec![1]),
    });
    let draft = Draft {
        blocks: ids.iter().map(|id| file(*id)).collect(),
        files: files.collect(),
        was_a_page: true,
        ..Draft::default()
    };
    let mut tally = Tally::default();
    let title = PageTitle::nearest("Log");
    let parts = parts(draft, &title, &mut tally, (PLENTY, &|| false)).unwrap();
    let kept: usize = parts.iter().map(|part| part.files.len()).sum();
    assert_eq!((parts.len(), kept), (2, most + 5));
    let mut expected = Tally::default();
    expected.add(ImportWarning::ContinuedOnSubpages, 1);
    assert_eq!(tally, expected);
}
