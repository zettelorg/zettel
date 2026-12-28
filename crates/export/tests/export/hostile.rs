use std::collections::BTreeSet;
use std::io::Cursor;

use proptest::prelude::*;
use zettel_api::{
    Block, BlockContent, CellKind, CellSpan, DisplayName, ExportFormat, Inline, LinkHref, Mark,
    TableCell, TableRow,
};
use zettel_export::Exported;

use crate::support::{
    Setting, Sheet, file_id, page_id, space, tag, tag_id, texts, user_id, written,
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
            text: HOSTILE.to_owned(),
        },
        BlockContent::Image {
            file_id: Some(file_id(1)),
            alt: HOSTILE.to_owned(),
            width: None,
        },
        BlockContent::Image {
            file_id: None,
            alt: HOSTILE.to_owned(),
            width: None,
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
        assert!(seen.insert(name.to_lowercase()), "{name} twice");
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
        .find(|(name, _)| name.ends_with(".md") && name.matches('/').count() == 1);
    let (_, page) = page.unwrap();
    assert!(
        page.contains("](__title___style___code__script_alert%281%29__script__img%20src%3Dx%20"),
        "{page}"
    );
    assert!(
        page.starts_with("---\ntitle: \"</title></style></code><script>alert(1)</script>"),
        "{page}"
    );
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
