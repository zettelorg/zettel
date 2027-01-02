//! Exports of Notion that are odd or hostile.

use std::io::{Cursor, Write as _};

use anyhow::Result;
use time::OffsetDateTime;
use zettel_import::{
    Archive, Asked, Block, CellValue, ColumnKind, ImportError, Inline, Limits, Mark, NotionExport,
    NotionKind, NotionLead, NotionText, Program, Warning,
};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const A: &str = "a0000000000000000000000000000001";
const B: &str = "a0000000000000000000000000000002";
const C: &str = "a0000000000000000000000000000003";

fn zip(files: &[(&str, &[u8])], how: CompressionMethod) -> Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (path, bytes) in files {
        zip.start_file(*path, SimpleFileOptions::default().compression_method(how))?;
        zip.write_all(bytes)?;
    }
    Ok(zip.finish()?.into_inner())
}

fn plain(files: &[(&str, &str)]) -> Result<Vec<u8>> {
    let files: Vec<_> = files
        .iter()
        .map(|(path, text)| (*path, text.as_bytes()))
        .collect();
    zip(&files, CompressionMethod::Deflated)
}

fn open(zip: Vec<u8>, limits: &Limits) -> Result<NotionExport<Cursor<Vec<u8>>>, ImportError> {
    let archive = Archive::open(Cursor::new(zip), limits)?;
    assert_eq!(Program::of(&archive), Some(Program::Notion));
    let now = OffsetDateTime::UNIX_EPOCH;
    let is_over = &|| false;
    NotionExport::of(archive, limits, Asked { now, is_over })
}

/// The most memory that something has at any time.
fn most<T>(work: impl FnOnce() -> T) -> (Option<T>, u64) {
    let mut done = None;
    let info = allocation_counter::measure(|| done = Some(work()));
    (done, info.bytes_max)
}

fn titles<R>(export: &NotionExport<R>) -> Vec<&str> {
    export
        .tree()
        .notes()
        .iter()
        .map(|note| &*note.title)
        .collect()
}

/// Files in both forms, in one part or in three, packed once or twice: it is the same export.
#[test]
fn the_parts_of_an_export_are_one() -> Result<()> {
    let (one, two) = (
        format!("Export-0b1c2d3e-0000-4000-8000-000000000001/A {A}.md"),
        format!("Export-0b1c2d3e-0000-4000-8000-000000000001/A {A}/B {B}.md"),
    );
    let (list, picture) = (
        "Export-0b1c2d3e-0000-4000-8000-000000000001/index.html",
        format!("Export-0b1c2d3e-0000-4000-8000-000000000001/A {A}/x.png"),
    );
    let first = zip(&[(&one, b"# A\n\n[B](A%20a0000000000000000000000000000001/B%20a0000000000000000000000000000002.md)"), (list, b"1"), (&picture, b"png")], CompressionMethod::Deflated)?;
    let second = zip(
        &[(&two, b"# B\n\nText"), (list, b"2"), (&picture, b"png")],
        CompressionMethod::Deflated,
    )?;
    for how in [CompressionMethod::Stored, CompressionMethod::Deflated] {
        let whole = zip(
            &[
                ("Export-Part-2.zip", &second),
                ("Export-Part-1.zip", &first),
            ],
            how,
        )?;
        let mut export = open(whole, &Limits::default())?;
        assert_eq!(titles(&export), ["A", "B"]);
        assert_eq!(export.tree().notes()[0].attachments.len(), 1);
        let address = format!("A%20{A}/B%20{B}.md");
        assert_eq!(export.leads(0, &address), NotionLead::Page(1));
        for _ in 0..3 {
            let NotionText::Markdown { text, .. } = export.text(1, 1 << 20)? else {
                anyhow::bail!("it is Markdown");
            };
            assert_eq!(text.trim(), "Text");
            export.text(0, 1 << 20)?;
        }
    }
    Ok(())
}

/// A ZIP that somebody has put on a page is a file, and so is one in a folder of notes.
#[test]
fn a_zip_on_a_page_is_a_file() -> Result<()> {
    let inner = plain(&[("secret.md", "x")])?;
    let (page, file) = (format!("A {A}.md"), format!("A {A}/files.zip"));
    let export = open(
        zip(
            &[(&page, b"# A"), (&file, &inner)],
            CompressionMethod::Stored,
        )?,
        &Limits::default(),
    )?;
    assert_eq!(titles(&export), ["A"]);
    assert_eq!(&*export.tree().notes()[0].attachments[0].title, "files.zip");
    Ok(())
}

/// An archive in an archive in an archive is a file as well, and one that unpacks to far more than it is, is refused.
#[test]
fn a_part_cannot_hide_how_much_there_is() -> Result<()> {
    let page = format!("A {A}.md");
    let much = vec![b'a'; 40 << 20];
    let inner = zip(&[(&page, &much)], CompressionMethod::Deflated)?;
    for how in [CompressionMethod::Stored, CompressionMethod::Deflated] {
        let whole = zip(&[("Part-1.zip", &inner)], how)?;
        let opened = Archive::open(Cursor::new(whole), &Limits::default());
        // A folder that somebody has packed can have one odd file, which stays out.
        let has_it = opened.is_ok_and(|archive| archive.paths().next().is_some());
        assert!(!has_it, "{how:?}");
    }
    let limits = Limits {
        max_total_bytes: 1 << 20,
        ..Limits::default()
    };
    let inner = zip(&[("a.bin", &[7; 2 << 20])], CompressionMethod::Stored)?;
    let whole = zip(&[("Part-1.zip", &inner)], CompressionMethod::Deflated)?;
    assert!(Archive::open(Cursor::new(whole), &limits).is_err());
    let cut = zip(
        &[("Part-1.zip", b"PK, and then nothing")],
        CompressionMethod::Deflated,
    )?;
    assert!(Archive::open(Cursor::new(cut), &Limits::default()).is_err());
    Ok(())
}

/// Notion describes nowhere how it writes the comments on a page. Wherever they are and whatever they look like, their words stay.
#[test]
fn what_nobody_knows_stays_as_text() -> Result<()> {
    let html = "<html><body><article id=\"a0000000-0000-0000-0000-000000000001\" class=\"page sans\"><header>\
        <h1 class=\"page-title\">A</h1><div class=\"page-discussion\"><p>Above it</p></div></header>\
        <div class=\"page-body\"><p>Text<span class=\"discussion\"> beside it</span></p></div>\
        <section class=\"comments\"><div>Ana: below it</div></section></article>\
        <span class=\"sans\" style=\"font-size:14px\"></span></body></html>";
    let mut export = open(
        plain(&[(&format!("A {A}.html"), html)])?,
        &Limits::default(),
    )?;
    let NotionText::Html(page) = export.text(0, 1 << 24)? else {
        anyhow::bail!("it is HTML");
    };
    let text = format!("{:?}", page.document);
    for words in ["Above it", "Text", "beside it", "Ana: below it"] {
        assert!(text.contains(words), "{words}: {text}");
    }
    assert!(page.warnings.is_empty(), "{:?}", page.warnings);
    Ok(())
}

#[test]
fn a_row_is_found_by_its_page_and_has_its_values() -> Result<()> {
    let table = format!("T {A}.csv");
    let page = format!("T {A}/Tea, green {B}.md");
    let text = "# Tea, green\n\nAmount: 3\nNote: a\n\nAmount: 9 is a lot\n";
    let csv = "Name,Amount,Note\n\"Tea, green\",3,a\nSoup,4,b\nSoup,5,c\n";
    let mut export = open(plain(&[(&table, csv), (&page, text)])?, &Limits::default())?;
    assert_eq!(titles(&export), ["T", "Tea, green", "Soup", "Soup"]);
    let kinds: Vec<_> = (0..4)
        .filter_map(|at| export.sheet(at))
        .map(|sheet| sheet.kind)
        .collect();
    let rows = [0, 1, 2].map(|row| NotionKind::Row(0, row));
    assert_eq!(kinds[0], NotionKind::Database(0));
    assert_eq!(kinds[1..], rows);
    assert_eq!(export.tables()[0].columns[0].kind, ColumnKind::Number);
    assert_eq!(export.row(0, 2).values[0], (0, CellValue::Number(5.0)));
    let NotionText::Markdown { text, .. } = export.text(1, 1 << 20)? else {
        anyhow::bail!("it is Markdown");
    };
    assert_eq!(text.trim(), "Amount: 9 is a lot");
    // Two rows without a page that are called the same are two, each time.
    let ids: Vec<String> = export
        .tree()
        .notes()
        .iter()
        .map(|note| note.id.to_string())
        .collect();
    assert_eq!(ids[1], B);
    assert_ne!(ids[2], ids[3]);
    Ok(())
}

/// Two rows with one title get no values of each other, in whatever order the two files have them.
#[test]
fn rows_with_one_title_keep_their_own_values() -> Result<()> {
    let row = |id: &str, amount: &str| {
        format!("<tr id=\"{id}\"><td class=\"cell-title\">Tea</td><td>{amount}</td></tr>")
    };
    let page = |rows: &str| {
        format!(
            "<article id=\"{C}\" class=\"page\"><header><h1 class=\"page-title\">T</h1></header><table class=\"collection-content\"><thead><tr><th class=\"typesTitle\">Name</th><th class=\"typesNumber\">Amount</th></tr></thead><tbody>{rows}</tbody></table></article>"
        )
    };
    let (one, other) = (format!("T {C}.html"), format!("T {C}_all.csv"));
    let notes = |export: &NotionExport<Cursor<Vec<u8>>>| {
        let of = |row| {
            let values = export.row(0, row).values.into_iter();
            let texts = values.filter_map(|(_, value)| {
                let CellValue::Text(text) = value else {
                    return None;
                };
                Some(text.as_str().to_owned())
            });
            texts.collect::<String>()
        };
        [of(0), of(1)]
    };
    let csv = "Name,Amount,Note\nTea,2,second\nTea,1,\n";
    let export = open(
        plain(&[(&one, &page(&(row(A, "1") + &row(B, "2")))), (&other, csv)])?,
        &Limits::default(),
    )?;
    assert_eq!(titles(&export), ["T", "Tea", "Tea"]);
    assert_eq!(notes(&export), ["", "second"]);
    assert!(export.tables()[0].unclear.is_empty());
    // Nothing tells these two apart, so neither gets what the CSV has.
    let csv = "Name,Amount,Note\nTea,1,second\nTea,1,\n";
    let export = open(
        plain(&[(&one, &page(&(row(A, "1") + &row(B, "1")))), (&other, csv)])?,
        &Limits::default(),
    )?;
    assert_eq!(titles(&export), ["T", "Tea", "Tea"]);
    assert_eq!(notes(&export), ["", ""]);
    assert_eq!(export.tables()[0].unclear, [("Note".to_owned(), 1)]);
    Ok(())
}

/// A head that takes more work than it may ends nothing, and nothing of it is gone: it stays on the page, and that is told.
#[test]
fn a_head_that_nobody_reads_stays_on_the_page() -> Result<()> {
    let (begin, end) = (
        "<table class=\"properties\"><tr><th>name</th><td>",
        "</td></tr></table>",
    );
    let head = format!(
        "{}{}{}",
        begin.repeat(30),
        "inner words ".repeat(150_000),
        end.repeat(30)
    );
    let html = format!(
        "<article id=\"{A}\"><header><h1 class=\"page-title\">Whole title</h1>{head}</header><div class=\"page-body\">{}</div></article>",
        "<p>body words</p>".repeat(20)
    );
    let mut export = open(
        plain(&[
            (&format!("Short {A}.html"), &html),
            (&format!("B {B}.html"), "<p>b</p>"),
        ])?,
        &Limits {
            max_expansion_ratio: 10_000,
            ..Limits::default()
        },
    )?;
    assert_eq!(titles(&export), ["Short", "B"]);
    assert!(export.sheet(0).is_some_and(|sheet| sheet.is_unread));
    let NotionText::Html(page) = export.text(0, 1 << 28)? else {
        anyhow::bail!("it is HTML");
    };
    let text = page.document.plain_text();
    for words in ["Whole title", "name", "inner words", "body words"] {
        assert!(text.contains(words), "{words}: {text:.200}");
    }
    assert!(!page.warnings.is_empty());
    Ok(())
}

/// The id of a page can be in the files twice, and none is as good as one that is odd.
#[test]
fn no_two_pages_have_one_id() -> Result<()> {
    let (one, two, three) = (
        format!("A {A}.md"),
        format!("B {A}.md"),
        format!("Folder/C {C}.md"),
    );
    let export = open(
        plain(&[(&one, "a"), (&two, "b"), (&three, "c"), ("No id.md", "d")])?,
        &Limits::default(),
    )?;
    let ids: std::collections::HashSet<_> = export
        .tree()
        .notes()
        .iter()
        .map(|note| note.id.clone())
        .collect();
    assert_eq!((ids.len(), export.tree().notes().len()), (5, 5));
    Ok(())
}

/// A small file can say that it has a million columns, or that every row has others.
#[test]
fn hostile_tables_take_no_more_than_their_share() -> Result<()> {
    let limits = Limits {
        max_held_bytes: 32 << 20,
        ..Limits::default()
    };
    let name = format!("T {A}.csv");
    let wide = ",".repeat(4 << 20);
    let long = format!("Name{}\n{}", ",a".repeat(900), "x\n".repeat(200_000));
    let noisy: String = (0..3_000).map(|at| at.to_string() + ",").collect();
    for (what, csv) in [("wide", wide), ("long", long), ("noisy", noisy)] {
        // Nobody can hide how well it packs, so that is not what is looked at here.
        let zip = zip(&[(&name, csv.as_bytes())], CompressionMethod::Stored)?;
        let (opened, bytes) = most(|| open(zip.clone(), &limits));
        assert!(bytes < 96 << 20, "{what}: {bytes}");
        drop(opened);
    }
    let pages: Vec<(String, String)> = (0..3_000)
        .map(|at| {
            let property = format!("<tr class=\"property-row property-row-text\"><th>p{at}</th><td>x</td></tr>");
            (format!("T {A}/r {at:032x}.html"), format!("<article><header><table class=\"properties\">{property}</table></header><div class=\"page-body\"></div></article>"))
        })
        .collect();
    let mut files: Vec<(&str, &str)> = pages
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    files.push((&name, "Name\n"));
    let zip = plain(&files)?;
    let (opened, bytes) = most(|| open(zip.clone(), &limits));
    assert!(bytes < 96 << 20, "{bytes}");
    assert!(
        matches!(opened, Some(Err(ImportError::Meta(_)))),
        "{opened:?}"
    );
    // With room for it there are as many columns as a table can have, and the other values are counted.
    let export = open(zip, &Limits::default())?;
    assert_eq!(export.tables()[0].left_out, 2_000);
    Ok(())
}

/// Where a page shows the rows of a database, that one stands. Nobody guesses which one it is.
#[test]
fn a_database_stands_where_a_page_shows_it() -> Result<()> {
    let page = |id: &str, title: &str, body: &str| {
        format!(
            "<article id=\"{id}\" class=\"page\"><header><h1 class=\"page-title\">{title}</h1></header>{body}</article>"
        )
    };
    let table = |title: &str, rows: &str| {
        format!(
            "<div class=\"collection-content\"><h4 class=\"collection-title\">{title}</h4><table class=\"collection-content\"><tbody>{rows}</tbody></table></div>"
        )
    };
    let row = |title: &str, link: &str| {
        format!("<tr><td class=\"cell-title\"><a href=\"{link}\">{title}</a></td></tr>")
    };
    let body = [
        "<p>one</p>".to_owned(),
        table("Tea", &row("x", "https://www.notion.so/nowhere")),
        "<p>two</p>".to_owned(),
        table(
            "Elsewhere",
            &row("Green", &format!("T%20{C}/Green%20{B}.html")),
        ),
        "<p>three</p>".to_owned(),
        table("Gone", &row("Kept", "")),
    ]
    .concat();
    let all = "<table class=\"collection-content\"><tbody></tbody></table>";
    let (tea, green) = ("a0000000000000000000000000000004", B);
    let files = [
        (
            format!("A {A}.html"),
            page(A, "A", &format!("<div class=\"page-body\">{body}</div>")),
        ),
        (format!("A {A}/Tea {tea}.html"), page(tea, "Tea", all)),
        (format!("T {C}.html"), page(C, "T", all)),
        (
            format!("T {C}/Green {green}.html"),
            page(green, "Green", "<div class=\"page-body\"></div>"),
        ),
    ];
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (&**path, &**text))
        .collect();
    let mut export = open(plain(&files)?, &Limits::default())?;
    let NotionText::Html(page) = export.text(0, 1 << 24)? else {
        anyhow::bail!("it is HTML");
    };
    let shown = page.document.blocks.iter().map(|block| match block {
        Block::Database { note, title } => format!("{note} {title}"),
        Block::Table(table) => format!("{} rows", table.rows.len()),
        Block::Text(_) | Block::Code(_) | Block::Divider | Block::Image(_) | Block::File(_) => {
            String::new()
        }
    });
    let shown: Vec<String> = shown.collect();
    assert_eq!(
        shown,
        [
            "",
            &format!("{tea} Tea"),
            "",
            // What that view is called, which is another name than that of the database.
            "",
            &format!("{C} T"),
            "",
            "",
            "1 rows"
        ]
    );
    // That it was only a view of it is told of the one that is not below the page.
    let told: Vec<_> = page
        .warnings
        .iter()
        .filter(|it| matches!(it.warning, Warning::LayoutLost { .. }))
        .collect();
    assert_eq!(told.len(), 1, "{:?}", page.warnings);
    Ok(())
}

/// A page can be in an export twice. Which one is found again must not depend on where the two are in the archive, or on what else
/// is there by then.
#[test]
fn the_ids_are_the_same_wherever_the_pages_are_in_the_archive() -> Result<()> {
    let table = "Name\nRow\nRow\n";
    let files = [
        (format!("A {A}.md"), "one"),
        (format!("Folder/A {A}.md"), "two"),
        (format!("Folder/Other/A {A}.md"), "three"),
        (format!("T {B}.csv"), table),
        (format!("Folder/T {B}.csv"), table),
        ("No id.md".to_owned(), "four"),
    ];
    let ids = |files: &[(String, &str)]| -> Result<Vec<(String, String)>> {
        let files: Vec<(&str, &str)> = files.iter().map(|(path, text)| (&**path, *text)).collect();
        let export = open(plain(&files)?, &Limits::default())?;
        let notes = export.tree().notes().iter();
        let mut ids: Vec<_> = notes
            .map(|note| {
                let file = note.data_file.as_ref().map(ToString::to_string);
                (
                    note.id.to_string(),
                    file.unwrap_or_else(|| note.title.to_string()),
                )
            })
            .collect();
        ids.sort();
        Ok(ids)
    };
    let first = ids(&files)?;
    assert_eq!(first.len(), 12, "six files, two folders and four rows");
    let mut later: Vec<_> = files.iter().cloned().rev().collect();
    assert_eq!(ids(&later)?, first);
    later.insert(0, (format!("New {C}.md"), "five"));
    let found = ids(&later)?;
    assert_eq!(found.len(), 13);
    assert!(
        first.iter().all(|id| found.contains(id)),
        "{first:?} {found:?}"
    );
    Ok(())
}

/// A film that two pages show can be in two parts, and larger than a file may be. It stays out, and the pages are there.
#[test]
fn a_file_that_is_too_large_can_be_in_two_parts() -> Result<()> {
    let limits = Limits {
        max_entry_bytes: 1_000,
        ..Limits::default()
    };
    let (film, other) = (vec![7; 2_000], vec![7; 3_000]);
    let (one, two) = (format!("A {A}.md"), format!("B {B}.md"));
    let of = |second: &[u8]| -> Result<Vec<u8>> {
        let first = zip(
            &[(&one, b"# A"), ("film.mp4", &film)],
            CompressionMethod::Stored,
        )?;
        let second = zip(
            &[(&two, b"# B"), ("film.mp4", second)],
            CompressionMethod::Stored,
        )?;
        // The parts as somebody packs them who has got them one by one: in a folder.
        let mut whole = ZipWriter::new(Cursor::new(Vec::new()));
        whole.add_directory("parts/", SimpleFileOptions::default())?;
        for (name, bytes) in [("parts/Part-1.zip", first), ("parts/Part-2.zip", second)] {
            whole.start_file(name, SimpleFileOptions::default())?;
            whole.write_all(&bytes)?;
        }
        Ok(whole.finish()?.into_inner())
    };
    let export = open(of(&film)?, &limits)?;
    assert_eq!(titles(&export), ["A", "B"]);
    assert_eq!(export.unusable().count(), 1);
    // Two that are not the same are two, and then nobody knows which one is meant.
    assert!(Archive::open(Cursor::new(of(&other)?), &limits).is_err());
    Ok(())
}

#[test]
fn every_item_of_a_list_keeps_its_color() -> Result<()> {
    let item = |class: &str, number: usize, text: &str| {
        format!(
            "<ol type=\"1\" class=\"{class} numbered-list\" start=\"{number}\"><li>{text}</li></ol>"
        )
    };
    let todo = "<ul class=\"block-color-red to-do-list\"><li><div class=\"checkbox checkbox-on\"></div> <span>four</span></li></ul>";
    let body = [
        item("block-color-red", 1, "one"),
        item("", 2, "two"),
        item("block-color-blue_background", 3, "three"),
        todo.to_owned(),
    ]
    .concat();
    let html = format!(
        "<article id=\"{A}\"><header></header><div class=\"page-body\">{body}</div></article>"
    );
    let mut export = open(
        plain(&[(&format!("A {A}.html"), &html)])?,
        &Limits::default(),
    )?;
    let NotionText::Html(page) = export.text(0, 1 << 24)? else {
        anyhow::bail!("it is HTML");
    };
    let colors = page.document.blocks.iter().map(|block| {
        let Block::Text(text) = block else {
            return None;
        };
        text.line.iter().find_map(|piece| match piece {
            Inline::Text(run) => run.marks.iter().next(),
            Inline::HardBreak => None,
        })
    });
    let colors: Vec<_> = colors.collect();
    assert_eq!(colors.len(), 4, "{:?}", page.document);
    assert!(matches!(colors[0], Some(Mark::Color(_))), "{colors:?}");
    assert!(colors[1].is_none(), "{colors:?}");
    assert!(matches!(colors[2], Some(Mark::Background(_))), "{colors:?}");
    assert!(matches!(colors[3], Some(Mark::Color(_))), "{colors:?}");
    let done = format!("{:?}", page.document.blocks[3]);
    assert!(done.contains("ToDo(Done)"), "{done}");
    Ok(())
}
