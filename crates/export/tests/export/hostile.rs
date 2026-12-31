use std::collections::BTreeSet;
use std::io::Cursor;

use proptest::prelude::*;
use zettel_api::{
    Block, BlockContent, CellKind, CellSpan, DisplayName, ExportFormat, ImageAlign, Indent, Inline,
    LinkHref, LongLines, Mark, TableCell, TableRow,
};
use zettel_doc::markdown::Names;
use zettel_doc::media::runs_from_disk;
use zettel_export::{Exported, MAX_PATH, PageRecord};
use zettel_text::FoldedName;

use crate::support::{
    Setting, Sheet, file_id, page_id, space, tag, tag_id, texts, unpacked, user_id, written,
};

/// What somebody could type to get out of a text, an attribute, a link or a folder.
const HOSTILE: &str = "</title></style></code><script>alert(1)</script><img src=x onerror=alert(1)>\
    \" onmouseover=\"alert(1)\" ' ](javascript:alert(1)) ../../../etc/passwd ..\\..\\win <!-- &lt; %2e%2e/";

/// The tags that an exported page is made of.
const TAGS: [&str; 39] = [
    "!doctype",
    "html",
    "head",
    "meta",
    "title",
    "style",
    "body",
    "nav",
    "a",
    "article",
    "header",
    "h1",
    "h2",
    "h3",
    "h4",
    "p",
    "time",
    "span",
    "ul",
    "ol",
    "li",
    "input",
    "details",
    "summary",
    "blockquote",
    "aside",
    "div",
    "pre",
    "code",
    "hr",
    "figure",
    "img",
    "table",
    "tr",
    "th",
    "td",
    "strong",
    "em",
    "br",
];

fn text(marks: Vec<Mark>) -> Inline {
    Inline::Text {
        text: HOSTILE.to_owned(),
        marks,
    }
}

/// A page that has the text in every place where a page has text.
fn sheets() -> Vec<Sheet> {
    let line = || vec![text(Vec::new())];
    let link = LinkHref::parse("https://example.org/\"><script>alert(1)</script>").unwrap();
    let cell = TableCell {
        kind: CellKind::Header,
        columns: CellSpan::MIN,
        rows: CellSpan::MIN,
        text: line(),
    };
    let contents = vec![
        BlockContent::Paragraph {
            text: vec![
                text(vec![Mark::Bold, Mark::Link { href: link }]),
                Inline::Mention {
                    id: None,
                    user_id: user_id(1),
                },
                Inline::PageLink {
                    page_id: page_id(2),
                },
                Inline::PageLink {
                    page_id: page_id(99),
                },
            ],
        },
        BlockContent::Callout {
            icon: None,
            color: zettel_api::BlockColor::Rose,
            text: line(),
        },
        BlockContent::Toggle { text: line() },
        BlockContent::Code {
            language: None,
            long_lines: LongLines::default(),
            text: HOSTILE.to_owned(),
        },
        BlockContent::Image {
            file_id: Some(file_id(1)),
            alt: HOSTILE.to_owned(),
            width: None,
            align: ImageAlign::default(),
        },
        BlockContent::Image {
            file_id: None,
            alt: HOSTILE.to_owned(),
            width: None,
            align: ImageAlign::default(),
        },
        BlockContent::File {
            file_id: Some(file_id(1)),
            name: HOSTILE.to_owned(),
        },
        BlockContent::PageLink {
            page_id: page_id(2),
        },
        BlockContent::Table {
            rows: vec![TableRow { cells: vec![cell] }],
        },
        BlockContent::Unsupported {
            name: HOSTILE.to_owned(),
            text: HOSTILE.to_owned(),
        },
    ];
    let mut page = Sheet::new(
        1,
        None,
        HOSTILE,
        contents.into_iter().map(Block::new).collect(),
    );
    page.other_names = vec![HOSTILE.to_owned()];
    page.tags = vec![tag_id(1)];
    page.files = vec![(file_id(1), HOSTILE.to_owned(), b"bytes".to_vec())];
    let name = DisplayName::try_from(HOSTILE.chars().take(100).collect::<String>()).unwrap();
    page.names.people.insert(user_id(1), name);
    for id in [2, 99] {
        page.names
            .pages
            .insert(page_id(id), crate::support::title(HOSTILE));
    }
    let below = Sheet::new(2, Some(1), HOSTILE, Vec::new());
    vec![page, below]
}

fn setting(format: ExportFormat) -> Setting {
    let mut setting = Setting::new(format);
    setting.workspace = HOSTILE.chars().take(100).collect();
    setting.spaces = vec![space(1, &HOSTILE.chars().take(100).collect::<String>())];
    setting.tags = vec![tag(1, &HOSTILE.chars().take(50).collect::<String>())];
    setting
}

/// Every `<` of a document begins one of our tags, or ends one.
fn only_our_tags(html: &str) {
    for (at, _) in html.match_indices('<') {
        let rest = &html[at + 1..];
        let rest = rest.strip_prefix('/').unwrap_or(rest);
        let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '!'));
        let tag = &rest[..end.unwrap_or(rest.len())];
        let around = &html[at.saturating_sub(40)..(at + 60).min(html.len())];
        assert!(TAGS.contains(&tag), "{tag:?} in {around:?}");
    }
}

#[test]
fn html_has_nothing_of_what_somebody_typed_as_html() {
    let archive = texts(&written(&setting(ExportFormat::Html), &sheets()));
    let pages: Vec<_> = archive
        .iter()
        .filter(|(name, _)| name.ends_with(".html"))
        .collect();
    assert_eq!(pages.len(), 3, "{:?}", archive.keys());
    for (name, html) in pages {
        only_our_tags(html);
        // No value ends before its end, so nothing typed is an attribute.
        assert!(!html.contains("\" onmouseover"), "{name}");
        assert_eq!(html.matches("<script").count(), 0, "{name}");
        assert_eq!(html.matches("<style>").count(), 1, "{name}");
        assert_eq!(html.matches("</style>").count(), 1, "{name}");
        assert!(
            html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"),
            "{name}"
        );
        // A link leads to the web by an address that was checked, or to a file of the archive.
        for (at, _) in html.match_indices("href=\"") {
            let address = html[at + 6..].split('"').next().unwrap();
            let inside = !address.contains(':') && !address.starts_with('/');
            assert!(
                inside || address.starts_with("https://example.org/"),
                "{name}: {address}"
            );
        }
    }
}

/// A block that shows HTML, whose source ends everything that could hold it: the fence of Markdown, with
/// runs of backticks of its own, and the code of the HTML export.
const SOURCE: &str = "<script>alert(1)</script>\n```\n````\n# no heading\n\
                      </code></pre><script>alert(2)</script><img src=x onerror=alert(3)>\n~~~";
const DIAGRAM: &str = "flowchart LR\n  A[\"</code><script>alert(4)</script>\"] --> B";

fn shown() -> Vec<Block> {
    let html = BlockContent::Html {
        height: None,
        text: SOURCE.to_owned(),
    };
    let diagram = BlockContent::Code {
        language: Some("mermaid".to_owned().try_into().unwrap()),
        long_lines: LongLines::default(),
        text: DIAGRAM.to_owned(),
    };
    let block = |content| Block {
        id: None,
        indent: Indent::MIN,
        content,
    };
    vec![block(html), block(diagram)]
}

#[test]
fn a_block_that_shows_html_or_a_diagram_is_its_source_in_an_export() {
    let sheets = vec![Sheet::new(1, None, "Shown", shown())];
    let mut setting = Setting::new(ExportFormat::Markdown);
    let markdown = &texts(&written(&setting, &sheets))["General/Shown.md"];
    let (_, text) = markdown.split_once("\n---\n\n").unwrap();
    // The fence is longer than the longest run of backticks in the source, so the source does not end it.
    let fence = "`````html preview\n";
    assert!(text.starts_with(fence), "{text}");
    let mermaid = format!("\n```mermaid\n{DIAGRAM}\n```\n");
    assert!(text.ends_with(&mermaid), "{text}");
    // Read as Markdown it is those two blocks again, with every letter, and no line of the source is a block.
    let read = zettel_doc::markdown::parse(text, &Names::default()).unwrap();
    let contents: Vec<_> = read.blocks.into_iter().map(|block| block.content).collect();
    let given: Vec<_> = shown().into_iter().map(|block| block.content).collect();
    assert_eq!(contents, given);

    setting.format = ExportFormat::Html;
    let html = &texts(&written(&setting, &sheets))["General/Shown.html"];
    only_our_tags(html);
    assert_eq!(html.matches("<script").count(), 0);
    assert_eq!(html.matches("<img").count(), 0);
    // Both are code, and each ends where we end it.
    assert_eq!(html.matches("<pre").count(), 2);
    assert_eq!(html.matches("</code></pre>").count(), 2);
    assert!(
        html.contains(
            "<pre data-language=\"html\"><code>&lt;script&gt;alert(1)&lt;/script&gt;\n```"
        )
    );
    assert!(
        html.contains(
            "&lt;/code&gt;&lt;/pre&gt;&lt;script&gt;alert(2)&lt;/script&gt;&lt;img src=x"
        )
    );
    assert!(html.contains("<pre data-language=\"mermaid\"><code>flowchart LR\n"));
    // No drawing is made of a diagram.
    assert_eq!(html.matches("<svg").count(), 0);
}

/// The names of all entries, as they are written, after a look at each: it leads nowhere but into the folder
/// that the archive is unpacked in, on every system, and no other entry has it in any case.
fn safe_names(bytes: &[u8]) -> Vec<String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut seen = BTreeSet::new();
    let mut names = Vec::new();
    for number in 0..archive.len() {
        let entry = archive.by_index(number).unwrap();
        let name = entry.name().unwrap().into_owned();
        assert!(entry.enclosed_name().is_some(), "{name}");
        assert!(
            !name.starts_with('/') && !name.contains('\\') && !name.contains(':'),
            "{name}"
        );
        for part in name.split('/') {
            assert!(!part.is_empty() && part != "." && part != "..", "{name}");
            assert!(
                !part.ends_with('.') && !part.ends_with(' ') && !part.starts_with(' '),
                "{name}"
            );
            assert!(part.len() <= 205, "{name}");
        }
        let units = name.encode_utf16().count();
        assert!(units <= MAX_PATH, "{units} units: {name}");
        // Without case as any system folds it, and without the form of the letters.
        let alike = FoldedName::of(&name.to_uppercase());
        assert!(seen.insert(alike), "{name} twice");
        names.push(name);
    }
    names
}

#[test]
fn a_name_in_the_archive_is_only_a_name() {
    for format in [ExportFormat::Markdown, ExportFormat::Html] {
        let names = safe_names(&written(&setting(format), &sheets()));
        assert!(names.len() >= 6, "{names:?}");
        assert!(
            names.iter().all(|name| !name.contains("etc/passwd")),
            "{names:?}"
        );
    }
    // The address of a file in Markdown is its name in the archive, written as an address.
    let markdown = texts(&written(&setting(ExportFormat::Markdown), &sheets()));
    let page = markdown
        .iter()
        .find(|(name, page)| name.ends_with(".md") && page.contains("]("));
    let (_, page) = page.unwrap();
    assert!(
        page.contains("](__title___style___code__script_alert%281%29__script__img%20src%3Dx%20"),
        "{page}"
    );
    // What is at the top of a page is no HTML for a program that reads it as Markdown.
    let top = "---\ntitle: \"\\u003c/title\\u003e\\u003c/style\\u003e\\u003c/code\\u003e\\u003cscript\\u003ealert(1)";
    assert!(page.starts_with(top), "{page}");
    let (front, _) = page[4..].split_once("\n---\n").unwrap();
    assert!(!front.contains(['<', '>', '&']), "{front}");
    assert!(front.contains("\ntags: [\"\\u003c/title"), "{front}");
}

/// Whoever may edit one page can put files on it. None of them is in the archive as something that a browser
/// runs, or where a page of the archive would be.
#[test]
fn a_file_of_a_page_is_never_a_page_that_a_browser_runs() {
    let script = b"<html><script>document.title = 'ran'</script></html>".to_vec();
    let drawing =
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>".to_vec();
    let picture = |file: u128| BlockContent::Image {
        file_id: Some(file_id(file)),
        alt: "A drawing".to_owned(),
        width: None,
        align: ImageAlign::default(),
    };
    let linked = BlockContent::File {
        file_id: Some(file_id(1)),
        name: "x.html".to_owned(),
    };
    let blocks = [picture(4), picture(5), linked].map(Block::new).to_vec();
    let mut host = Sheet::new(1, None, "Host", blocks);
    host.files = vec![
        (file_id(1), "x.html".to_owned(), script.clone()),
        (file_id(2), "Kid.html".to_owned(), script.clone()),
        (file_id(3), "index.HTM".to_owned(), script.clone()),
        (file_id(4), "drawing.svg".to_owned(), drawing.clone()),
        (file_id(5), "photo.png".to_owned(), b"png".to_vec()),
        (file_id(6), "page.xhtml.".to_owned(), script.clone()),
    ];
    let kid = Sheet::new(2, Some(1), "Kid", Vec::new());
    let sheets = [host, kid];
    for format in [ExportFormat::Html, ExportFormat::Markdown] {
        let mut setting = Setting::new(format);
        setting.exported = Exported::Space {
            space_id: crate::support::space_id(1),
        };
        let bytes = written(&setting, &sheets);
        let names = safe_names(&bytes);
        let files: Vec<&str> = names
            .iter()
            .filter_map(|name| name.strip_prefix("Host/_files/"))
            .collect();
        let expected = [
            "x.html.txt",
            "Kid.html.txt",
            "index.HTM.txt",
            "drawing.svg.txt",
            "photo.png",
            "page.xhtml.txt",
        ];
        assert_eq!(files, expected);
        // What a browser runs from a disk is what the export wrote itself: its pages, and their tree.
        let ours: &[&str] = match format {
            ExportFormat::Html => &["Host.html", "Host/Kid.html", "index.html"],
            ExportFormat::Markdown => &[],
        };
        let runs: Vec<&str> = names
            .iter()
            .filter(|name| runs_from_disk(name))
            .map(String::as_str)
            .collect();
        assert_eq!(runs, ours);
        // Byte for byte as it was uploaded, and its own name and kind are in the file for Zettel.
        let entries = unpacked(&bytes);
        let entry = |name: &str| &entries.iter().find(|(entry, _)| entry == name).unwrap().1;
        assert_eq!(*entry("Host/_files/x.html.txt"), script);
        assert_eq!(*entry("Host/_files/drawing.svg.txt"), drawing);
        let record = format!("zettel/pages/{}.json", page_id(1).0);
        let record = PageRecord::read(entry(&record)).unwrap();
        let kept: Vec<_> = record
            .files
            .iter()
            .map(|file| (file.file.name.as_str(), file.path.as_str()))
            .collect();
        assert_eq!(kept[0], ("x.html", "Host/_files/x.html.txt"));
        assert_eq!(kept[3], ("drawing.svg", "Host/_files/drawing.svg.txt"));
        assert_eq!(kept[5], ("page.xhtml.", "Host/_files/page.xhtml.txt"));
    }
    // The page links to such a file, and shows it neither as a picture nor in a frame.
    let mut setting = Setting::new(ExportFormat::Html);
    setting.exported = Exported::Space {
        space_id: crate::support::space_id(1),
    };
    let html = texts(&written(&setting, &sheets));
    let host = &html["Host.html"];
    let link =
        "<p class=\"file\"><a href=\"Host/_files/drawing.svg.txt\" download=\"\">A drawing</a></p>";
    assert!(host.contains(link), "{host}");
    assert!(
        host.contains("<figure><img src=\"Host/_files/photo.png\" alt=\"A drawing\"></figure>"),
        "{host}"
    );
    assert!(
        host.contains("<a href=\"Host/_files/x.html.txt\" download=\"\">x.html</a>"),
        "{host}"
    );
    assert_eq!(host.matches("<img").count(), 1, "{host}");
    for tag in ["<iframe", "<object", "<embed", "<frame"] {
        assert!(!host.contains(tag), "{host}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Whatever pages and files are called, and wherever they are.
    #[test]
    fn every_entry_has_a_safe_name_of_its_own(
        pages in prop::collection::vec(("\\PC{0,40}|[aA. /]{0,4}|zettel|index|Left out", 0..6_u128, "\\PC{1,30}|[aA.]{1,3}\\.md"), 1..24),
        format in prop::sample::select(vec![ExportFormat::Markdown, ExportFormat::Html]),
        exported in prop::sample::select(vec![Exported::Workspace, Exported::Space { space_id: crate::support::space_id(1) }]),
    ) {
        let mut sheets = Vec::new();
        for (number, (title, above, file)) in (1_u128..).zip(&pages) {
            let title: String = title.chars().filter(|c| !zettel_api::is_forbidden(*c)).collect();
            let above = Some(*above).filter(|above| *above > 0 && *above < number);
            let mut sheet = Sheet::new(number, above, title.trim(), Vec::new());
            if zettel_api::FileName::try_from(file.clone()).is_ok() {
                sheet.files = vec![(file_id(number), file.clone(), Vec::new()), (file_id(100 + number), file.clone(), Vec::new())];
            }
            sheets.push(sheet);
        }
        let mut setting = Setting::new(format);
        setting.exported = exported;
        let names = safe_names(&written(&setting, &sheets));
        prop_assert!(names.len() > pages.len());
    }
}
