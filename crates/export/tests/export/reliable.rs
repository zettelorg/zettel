//! **Every export that Zettel writes is one that Zettel reads**, whatever is in it: somebody moves everything they have to
//! another server with it. Here the reader opens what the writer has written, with the limits that it has.

use std::collections::BTreeMap;
use std::io::{Cursor, Write as _};

use proptest::prelude::*;
use zettel_api::{Block, BlockContent, ExportFormat, Inline, LongLines, WIRE_LIMITS};
use zettel_export::{MOST_RATIO, Metered, PageContent, PageNotRead, PageRecord};
use zettel_import::{
    Archive, ArchiveError, IgnoredReason, ImportError, Limits, PageRoom, Program, ZettelExport,
};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::support::{Setting, Sheet, file_id, page_id, tag, thread, unpacked, written};

const PLENTY: PageRoom = PageRoom {
    kept: 512 << 20,
    all: 512 << 20,
    is_last: false,
};

fn open(zip: Vec<u8>, limits: &Limits) -> Result<ZettelExport<Cursor<Vec<u8>>>, ImportError> {
    let archive = Archive::open(Cursor::new(zip), limits)?;
    assert_eq!(Program::of(&archive), Some(Program::Zettel));
    ZettelExport::of(archive, limits)
}

fn code(text: String) -> Block {
    Block::new(BlockContent::Code {
        language: None,
        long_lines: LongLines::default(),
        text,
    })
}

fn paragraph(text: &str) -> Block {
    let text = Inline::Text {
        text: text.to_owned(),
        marks: Vec::new(),
    };
    Block::new(BlockContent::Paragraph { text: vec![text] })
}

/// Everything that the pages have is read again, and nothing in the archive is left over.
fn is_read(zip: Vec<u8>, sheets: &[Sheet]) {
    let mut export = open(zip, &Limits::default()).unwrap();
    assert!(export.archive().ignored().is_empty());
    assert!(export.missing().is_empty(), "{:?}", export.missing());
    assert_eq!(export.unknown_files(), 0);
    let mut found = BTreeMap::new();
    for place in 0..export.sheets().len() {
        let sheet = export.sheets()[place].clone();
        assert_eq!(sheet.moved, None);
        for file in export.files_of(&sheet).to_vec() {
            let mut bytes = Vec::new();
            export.copy_file(&file.entry, &mut bytes).unwrap();
            let of_it = sheets.iter().flat_map(|sheet| &sheet.files);
            let of_it = of_it.filter(|(id, ..)| file.id.says(id));
            assert_eq!(of_it.map(|(.., bytes)| bytes).next(), Some(&bytes));
        }
        if let Some(pieces) = export.page(place, PLENTY).unwrap() {
            let files = export.files_of(&sheet).len();
            let blocks = pieces.blocks.unwrap().to_translate();
            let threads = pieces.threads.to_translate();
            assert_eq!((pieces.comments_left_out, pieces.is_damaged), (0, false));
            found.insert(sheet.title.as_str().to_owned(), (blocks, threads, files));
        }
    }
    for sheet in sheets {
        let PageContent::Whole { blocks } = &sheet.content else {
            panic!("a page of these tests is whole");
        };
        let title = zettel_api::PageTitle::try_from(sheet.title.clone()).unwrap();
        let (found, threads, files) = &found[title.as_str()];
        assert_eq!(found.len(), blocks.len());
        assert!(found == blocks, "the blocks are others");
        assert_eq!(threads.len(), sheet.threads.len());
        assert_eq!(*files, sheet.files.len());
    }
}

/// The same archive as a release before this wrote it: each text as small as it gets.
fn packed_tightly(zip: &[u8]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in unpacked(zip) {
        let method = match name.contains("_files/") {
            true => CompressionMethod::Stored,
            false => CompressionMethod::Deflated,
        };
        let options = SimpleFileOptions::default().compression_method(method);
        writer.start_file(name, options).unwrap();
        writer.write_all(&bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

/// How often what an entry takes is in what it unpacks to, at most, and the same for all of them together.
fn ratio(zip: &[u8]) -> u64 {
    let mut archive = zip::ZipArchive::new(Cursor::new(zip)).unwrap();
    let mut all = 0;
    let each = (0..archive.len()).map(|number| {
        let entry = archive.by_index_raw(number).unwrap();
        all += entry.size();
        entry.size() / entry.compressed_size().max(1)
    });
    let most = each.max().unwrap_or_default();
    most.max(all / zip.len() as u64)
}

/// Text that says the same again and again, some of it far more often than any packer needs room for.
fn repetitive() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        Just("x".to_owned()),
        Just("\u{0}\n".replace('\u{0}', "\u{1}")),
        Just("\\\"".to_owned()),
        "[a-c🍲<&]{1,40}",
    ];
    (piece, 0..2_500_000_usize).prop_map(|(piece, bytes)| piece.repeat(bytes / piece.len()))
}

fn sheets() -> impl Strategy<Value = Vec<Sheet>> {
    let title = prop_oneof![
        Just("../../etc/passwd".to_owned()),
        Just("C:\\con".to_owned()),
        Just("zettel".to_owned()),
        Just("!!!meta.json".to_owned()),
        Just("🍲".repeat(250)),
        "[a./ ~_]{0,40}",
    ];
    let page = (title, repetitive(), 1..200_usize, 0..3_u128, any::<bool>());
    prop::collection::vec(page, 1..5).prop_map(|pages| {
        let pages = (1_u128..).zip(pages);
        let page =
            |(number, (title, text, short, threads, below)): (u128, (String, _, _, _, bool))| {
                let mut blocks = vec![paragraph("again"); short];
                blocks.push(code(text));
                // The number keeps two of them apart.
                let title = format!("{number}{title}");
                let above = (below && number > 1).then(|| number - 1);
                let mut sheet = Sheet::new(number, above, &title, blocks);
                sheet.threads = (0..threads)
                    .map(|nth| thread(number * 1_000 + nth, "Yes. "))
                    .collect();
                sheet.files = vec![(
                    file_id(number),
                    format!("{title}.svg"),
                    vec![0; short * 10_000],
                )];
                sheet
            };
        pages.map(page).collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 10, ..ProptestConfig::default() })]

    #[test]
    fn whatever_is_on_the_pages_they_are_read_again(sheets in sheets(), as_html in any::<bool>()) {
        let format = if as_html { ExportFormat::Html } else { ExportFormat::Markdown };
        let zip = written(&Setting::new(format), &sheets);
        prop_assert!(ratio(&zip) <= MOST_RATIO, "{} times", ratio(&zip));
        is_read(packed_tightly(&zip), &sheets);
        is_read(zip, &sheets);
    }
}

/// None of them is much by itself, and all of them together are.
#[test]
fn many_pages_that_say_the_same_are_read_again() {
    let page = |number| {
        Sheet::new(
            number,
            None,
            &format!("Page {number}"),
            vec![code("x".repeat(500_000))],
        )
    };
    let sheets: Vec<Sheet> = (1..60).map(page).collect();
    let zip = written(&Setting::new(ExportFormat::Markdown), &sheets);
    assert!(ratio(&zip) <= MOST_RATIO);
    let tightly = packed_tightly(&zip);
    assert!(ratio(&tightly) > 200, "it is no test of that");
    is_read(tightly, &sheets);
    is_read(zip, &sheets);
}

/// As much as a page can have, and as many as can be in each other.
#[test]
fn the_largest_pages_are_read_again() {
    let mut full = Sheet::new(1, None, &"\"".repeat(500), Vec::new());
    full.other_names = (0..10)
        .map(|number| format!("{number}{}", "\"".repeat(199)))
        .collect();
    // Four bytes each, or two with a backslash in front.
    let name = |number: u128| {
        format!(
            "{number:04}{}.html",
            if number.is_multiple_of(2) {
                "🍲"
            } else {
                "\""
            }
            .repeat(240)
        )
    };
    full.files = (0..2_000)
        .map(|number| (file_id(number), name(number), vec![7]))
        .collect();
    full.content = PageContent::Whole {
        blocks: vec![paragraph("x"); WIRE_LIMITS.page_blocks],
    };
    let setting = Setting::new(ExportFormat::Markdown);
    full.tags = (0..100)
        .map(|number| tag(number, &format!("Tag {number}")))
        .collect();
    let sheets = [full];
    is_read(written(&setting, &sheets), &sheets);

    let deep = (1..=300).map(|number| {
        Sheet::new(
            number,
            (number > 1).then(|| number - 1),
            &format!("{number}{}", "long ".repeat(80)),
            Vec::new(),
        )
    });
    let deep: Vec<Sheet> = deep.collect();
    is_read(written(&setting, &deep), &deep);
}

/// Two texts of seven megabytes and more, each longer than all that a request may bring, and a thread about the page. That
/// one is written behind them, into a file whose length nobody knew when it was begun.
#[test]
fn a_page_of_the_largest_size_is_read_again() {
    let mut long = Sheet::new(
        1,
        None,
        "Long",
        vec![code("ab\u{1}\"".repeat(2 << 20)), code("y".repeat(7 << 20))],
    );
    long.threads = vec![thread(1, "Yes. ")];
    let sheets = [long];
    let zip = written(&Setting::new(ExportFormat::Html), &sheets);
    is_read(zip, &sheets);
}

/// What is a bomb stays one, whatever it is called: a file that somebody has put on a page is never packed by Zettel, and the
/// texts of all pages unpack to so much and no more.
#[test]
fn a_bomb_is_still_refused() {
    let sheets = [Sheet::new(1, None, "Trip", vec![code("x".repeat(3 << 20))])];
    let good = packed_tightly(&written(&Setting::new(ExportFormat::Markdown), &sheets));
    let is_bomb = |zip: Vec<u8>, limits: &Limits| {
        let refused = Archive::open(Cursor::new(zip), limits).err();
        matches!(refused, Some(ArchiveError::ExpansionTooHigh { .. }))
    };
    let usual = Limits::default();
    assert!(!is_bomb(good.clone(), &usual));
    let less = Limits {
        max_repetitive_bytes: 4 << 20,
        ..usual
    };
    // The text is in there twice.
    assert!(is_bomb(good.clone(), &less));

    let with = |name: &str, without: &str| {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let entries = unpacked(&good)
            .into_iter()
            .filter(|(name, _)| name != without);
        for (name, bytes) in entries.chain([(name.to_owned(), vec![0; 40 << 20])]) {
            writer
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(&bytes).unwrap();
        }
        writer.finish().unwrap().into_inner()
    };
    for (name, without) in [
        ("General/Trip/_files/film.mp4", ""),
        ("bomb", ""),
        // Of another program.
        ("!!!meta.json", ""),
    ] {
        assert!(is_bomb(with(name, without), &usual), "{name}");
    }
    // Of nobody: that file stays out.
    let folder =
        Archive::open(Cursor::new(with("Trip.html", "zettel/export.json")), &usual).unwrap();
    assert!(left_out(&folder).contains(&"Trip.html"));
    // One that says it is a page is no page, and takes no more memory than any other.
    let id = page_id(9).0;
    let export = open(with(&format!("zettel/pages/{id}.json"), ""), &usual).unwrap();
    assert_eq!((export.sheets().len(), export.missing().len()), (2, 1));
    let room = PageRoom {
        is_last: true,
        ..PageRoom::of(1 << 20)
    };
    let read = PageRecord::read_pieces(Metered::new(&mut &*vec![b' '; 40 << 20], room));
    assert!(matches!(read, Err(PageNotRead::NoRoom)), "{read:?}");
}

/// The releases up to 0.3.0 packed whatever a page said. Where a server takes only small files, the text for people is left
/// out, and it is not what a page is made of.
#[test]
fn a_text_that_nobody_reads_refuses_no_export() {
    let sheets = [Sheet::new(1, None, "Trip", vec![code("x".repeat(3 << 20))])];
    let zip = packed_tightly(&written(&Setting::new(ExportFormat::Markdown), &sheets));
    let small = Limits {
        max_entry_bytes: 1 << 20,
        ..Limits::default()
    };
    let mut export = open(zip.clone(), &small).unwrap();
    let has_record = |sheet: &zettel_import::Sheet| sheet.record.is_some();
    let place = export.sheets().iter().position(has_record).unwrap();
    let read = export.page(place, PLENTY).unwrap().unwrap();
    assert_eq!(read.blocks.unwrap().to_translate(), {
        let PageContent::Whole { blocks } = &sheets[0].content else {
            panic!("it is whole");
        };
        blocks.clone()
    });
    assert_eq!(export.archive().ignored().len(), 1);
    // Without the sign of Zettel it is a folder of notes, where such a file stays out.
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, bytes) in unpacked(&zip) {
        if name != "zettel/export.json" {
            writer.start_file(name, options).unwrap();
            writer.write_all(&bytes).unwrap();
        }
    }
    let other = writer.finish().unwrap().into_inner();
    let folder = Archive::open(Cursor::new(other), &small).unwrap();
    assert!(!left_out(&folder).is_empty());
}

/// What unpacks to too much, of an archive that is read all the same.
fn left_out<R>(archive: &Archive<R>) -> Vec<&str> {
    let ignored = archive.ignored().iter();
    ignored
        .filter(|entry| entry.reason == IgnoredReason::ExpansionTooHigh)
        .map(|entry| &*entry.name)
        .collect()
}
