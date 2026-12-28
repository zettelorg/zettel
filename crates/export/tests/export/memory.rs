use zettel_api::{Block, BlockContent, ExportFormat, Inline};

use crate::support::{Setting, Sheet, drive, file_id, thread};

/// A page with about 2,000 bytes of text.
fn sheet(number: u128, above: Option<u128>) -> Sheet {
    let line = Inline::Text {
        text: "Notes of a day on the road. ".repeat(10),
        marks: Vec::new(),
    };
    let blocks = (0..7).map(|_| {
        Block::new(BlockContent::Paragraph {
            text: vec![line.clone()],
        })
    });
    Sheet::new(number, above, "A page of notes", blocks.collect())
}

/// The most bytes that making the archive holds at one time, and how many it makes.
fn peak(format: ExportFormat, sheets: &[Sheet]) -> (u64, u64) {
    let mut made = 0;
    let taken = allocation_counter::measure(|| {
        let archive = Setting::new(format).archive(sheets);
        drive(archive, sheets, |piece| made += piece.len() as u64);
    });
    (taken.bytes_max, made)
}

/// What grows with the workspace is the plan, which is there before the first page, and the directory of the
/// archive, which is written at the end. Everything else is one page at a time. `docs/limits.md` has these
/// numbers: pages with a title of 15 letters, three folders deep.
#[test]
fn memory_grows_by_the_directory_and_not_by_the_pages() {
    let pages = |count: u128| -> Vec<Sheet> {
        (1..=count)
            .map(|number| sheet(number, Some(number / 10).filter(|above| *above > 0)))
            .collect()
    };
    for format in [ExportFormat::Markdown, ExportFormat::Html] {
        let (few, _) = peak(format, &pages(300));
        let (many, made) = peak(format, &pages(3300));
        let each = (many.saturating_sub(few)) / 3000;
        assert!(made > 3300 * 600, "{made}");
        assert!(
            each < 450,
            "{format:?}: {each} bytes for each page, {few} for 300 and {many} for 3300"
        );
    }
}

/// A file goes through in the pieces that it comes in.
#[test]
fn a_large_file_is_never_whole_in_memory() {
    let mut page = sheet(1, None);
    let noise: Vec<u8> = (0..8_000_000_u32)
        .map(|number| number.to_le_bytes()[number as usize % 3])
        .collect();
    page.files = vec![(file_id(1), "film.mp4".to_owned(), noise)];
    let (most, made) = peak(ExportFormat::Markdown, &[page]);
    assert!(made > 8_000_000, "{made}");
    assert!(most < 1_000_000, "{most}");
}

/// The threads of a page go through one at a time: a page with ten times as many holds no more.
#[test]
fn a_page_with_many_threads_is_never_whole_in_memory() {
    let words = "Is the cabin booked for all of us? ".repeat(30);
    let with = |threads: u128| {
        let mut page = sheet(1, None);
        page.threads = (1..=threads).map(|number| thread(number, &words)).collect();
        peak(ExportFormat::Markdown, &[page])
    };
    let (few, _) = with(200);
    let (many, _) = with(2000);
    // 1,800 threads more are about six million bytes of comments.
    assert!(
        many.saturating_sub(few) < 200_000,
        "{few} for 200 and {many} for 2,000"
    );
    assert!(many < 1_000_000, "{many}");
}
