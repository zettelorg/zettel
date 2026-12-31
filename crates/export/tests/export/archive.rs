use zettel_api::{
    Block, BlockContent, CellKind, CellSpan, DisplayName, ExportFormat, FileKind, FileName,
    ImageAlign, Inline, LinkHref, Mark, TableCell, TableRow,
};
use zettel_export::{Exported, LeftFile, Manifest, PageContent, PageRecord, Why};

use crate::support::{
    Setting, Sheet, edited_by_ana, file_id, page_id, space, space_id, tag, tag_id, texts, unpacked,
    user_id, written,
};

fn text(text: &str) -> Inline {
    Inline::Text {
        text: text.to_owned(),
        marks: Vec::new(),
    }
}

fn paragraph(line: Vec<Inline>) -> Block {
    Block::new(BlockContent::Paragraph { text: line })
}

/// A workspace as one reader has it: two spaces, and a page from a space that they cannot open.
fn workspace() -> (Setting, Vec<Sheet>) {
    let link = |to: u128| Inline::PageLink {
        page_id: page_id(to),
    };
    let mut trip = Sheet::new(
        1,
        None,
        "Trip",
        vec![paragraph(vec![link(4), link(5), link(99)])],
    );
    for (id, name) in [(4, "Day 1"), (5, "Plan")] {
        trip.names
            .pages
            .insert(page_id(id), crate::support::title(name));
    }
    let route = Sheet::new(2, Some(1), "Route", Vec::new());
    let packing = Sheet::new(3, Some(1), "Packing list", Vec::new());
    let day = Sheet::new(4, Some(2), "Day 1", vec![paragraph(vec![link(1)])]);
    let mut plan = Sheet::new(5, None, "Plan", Vec::new());
    plan.space = Some(space_id(2));
    let mut shared = Sheet::new(6, None, "", Vec::new());
    shared.space = None;
    let mut setting = Setting::new(ExportFormat::Html);
    setting.spaces = vec![space(1, "General"), space(2, "Work")];
    (setting, vec![trip, route, packing, day, plan, shared])
}

#[test]
fn an_export_as_html_has_the_tree_and_links_between_its_pages() {
    let (setting, sheets) = workspace();
    let archive = texts(&written(&setting, &sheets));
    let names: Vec<&str> = archive.keys().map(String::as_str).collect();
    let expected = [
        "General/Trip.html",
        "General/Trip/Packing list.html",
        "General/Trip/Route.html",
        "General/Trip/Route/Day 1.html",
        "Shared with me/Untitled.html",
        "Work/Plan.html",
        "index.html",
        "zettel/export.json",
        "zettel/pages/00000000-0000-0000-0000-000000000001.json",
        "zettel/pages/00000000-0000-0000-0000-000000000002.json",
        "zettel/pages/00000000-0000-0000-0000-000000000003.json",
        "zettel/pages/00000000-0000-0000-0000-000000000004.json",
        "zettel/pages/00000000-0000-0000-0000-000000000005.json",
        "zettel/pages/00000000-0000-0000-0000-000000000006.json",
    ];
    assert_eq!(names, expected);

    let index = &archive["index.html"];
    let body = index.split_once("<body>").unwrap().1;
    let tree = "<h1>Family</h1>\n\
        <h2>General</h2>\n\
        <ul>\n<li><a href=\"General/Trip.html\">Trip</a><ul>\n\
        <li><a href=\"General/Trip/Route.html\">Route</a><ul>\n\
        <li><a href=\"General/Trip/Route/Day%201.html\">Day 1</a></li></ul></li>\n\
        <li><a href=\"General/Trip/Packing%20list.html\">Packing list</a></li></ul></li></ul>\n\
        <h2>Work</h2>\n\
        <ul>\n<li><a href=\"Work/Plan.html\">Plan</a></li></ul>\n\
        <h2>Shared with me</h2>\n\
        <ul>\n<li><a href=\"Shared%20with%20me/Untitled.html\">Untitled</a></li></ul>\n\
        </body></html>\n";
    assert_eq!(body, tree);

    // A page links to the tree, to the pages below it, and to the pages that it names: by their places if they
    // are in the archive, and as text if not.
    let trip = &archive["General/Trip.html"];
    let body = trip.split_once("<body>").unwrap().1;
    let page = "<nav><a href=\"../index.html\">All pages</a></nav>\n\
        <article><header><h1>Trip</h1><p class=\"meta\">\
        <time datetime=\"2026-12-27T10:00:00Z\">2026-12-27</time></p></header>\n\
        <p><a href=\"Trip/Route/Day%201.html\">Day 1</a><a href=\"../Work/Plan.html\">Plan</a>\
        <span class=\"outside\">Page</span></p>\n\
        </article>\n\
        <nav><ul><li><a href=\"Trip/Route.html\">Route</a></li>\
        <li><a href=\"Trip/Packing%20list.html\">Packing list</a></li></ul></nav>\n\
        </body></html>\n";
    assert_eq!(body, page);
    let day = &archive["General/Trip/Route/Day 1.html"];
    assert!(
        day.contains("<a href=\"../../../index.html\">All pages</a>"),
        "{day}"
    );
    assert!(
        day.contains("<p><a href=\"../../Trip.html\">Page</a></p>"),
        "{day}"
    );
    assert!(archive["Shared with me/Untitled.html"].contains("<title>Untitled</title>"));
}

#[test]
fn the_same_as_markdown_has_no_tree_and_the_same_files_for_zettel() {
    let (mut setting, sheets) = workspace();
    let html = texts(&written(&setting, &sheets));
    setting.format = ExportFormat::Markdown;
    let markdown = texts(&written(&setting, &sheets));
    assert!(!markdown.contains_key("index.html"));
    let trip = "---\ntitle: \"Trip\"\ncreated: \"2026-12-27T10:00:00.000000Z\"\n\
        updated: \"2026-12-27T10:00:00.000000Z\"\n---\n\n\
        [Day 1](Trip/Route/Day%201.md)[Plan](../Work/Plan.md)[Page](zettel:page/00000000-0000-0000-0000-000000000063)\n";
    assert_eq!(markdown["General/Trip.md"], trip);
    for number in 1..=6 {
        let name = format!("zettel/pages/{}.json", page_id(number).0);
        let read = |archive: &std::collections::BTreeMap<String, String>| {
            let mut record =
                serde_json::from_slice::<PageRecord>(archive[&name].as_bytes()).unwrap();
            record.path = record.path.rsplit_once('.').unwrap().0.to_owned();
            record
        };
        assert_eq!(read(&markdown), read(&html), "{name}");
    }
    let record = serde_json::from_slice::<PageRecord>(
        markdown["zettel/pages/00000000-0000-0000-0000-000000000004.json"].as_bytes(),
    );
    let record = record.unwrap();
    assert_eq!(record.path, "General/Trip/Route/Day 1.md");
    assert_eq!(record.parent_id, Some(page_id(2)));
    assert_eq!(record.created_by, Some(user_id(9)));
    assert_eq!(record.edited_by, Some(edited_by_ana()));
}

#[test]
fn the_manifest_is_last_and_says_what_is_in_the_archive() {
    let mention = Inline::Mention {
        id: None,
        user_id: user_id(3),
    };
    let mut trip = Sheet::new(
        1,
        None,
        "Trip",
        vec![paragraph(vec![mention, text("hello")])],
    );
    let ben = DisplayName::try_from("Ben".to_owned()).unwrap();
    trip.names.people.insert(user_id(3), ben);
    trip.tags = vec![tag(2, "travel")];
    let picture: Vec<u8> = (0..=255).cycle().take(5000).collect();
    trip.files = vec![
        (file_id(1), "map.png".to_owned(), picture.clone()),
        (file_id(2), "MAP.png".to_owned(), b"second".to_vec()),
        (file_id(3), "Route.md".to_owned(), Vec::new()),
    ];
    let route = Sheet::new(2, Some(1), "Route", Vec::new());
    let mut setting = Setting::new(ExportFormat::Markdown);
    setting.exported = Exported::Page {
        page_id: page_id(1),
    };
    let entries = unpacked(&written(&setting, &[trip, route]));
    let names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
    let expected = [
        "Trip.md",
        "zettel/pages/00000000-0000-0000-0000-000000000001.json",
        "Trip/_files/map.png",
        "Trip/_files/MAP 2.png",
        "Trip/_files/Route.md",
        "Trip/Route.md",
        "zettel/pages/00000000-0000-0000-0000-000000000002.json",
        "zettel/export.json",
    ];
    assert_eq!(names, expected);
    // Byte for byte.
    assert!(entries[2].1 == picture);
    assert_eq!(entries[3].1, b"second");
    let page = String::from_utf8(entries[0].1.clone()).unwrap();
    assert!(page.contains("\ntags: [\"travel\"]\n"), "{page}");

    let record = serde_json::from_slice::<PageRecord>(&entries[1].1).unwrap();
    let files: Vec<_> = record
        .files
        .iter()
        .map(|file| (file.path.as_str(), file.file.size_bytes))
        .collect();
    assert_eq!(
        files,
        [
            ("Trip/_files/map.png", 5000),
            ("Trip/_files/MAP 2.png", 6),
            ("Trip/_files/Route.md", 0)
        ]
    );
    assert_eq!(record.files[0].file.kind, FileKind::Image);
    assert_eq!(record.tags, [tag_id(2)]);

    let manifest = serde_json::from_slice::<Manifest>(&entries[7].1).unwrap();
    assert_eq!(
        manifest.exported,
        Exported::Page {
            page_id: page_id(1)
        }
    );
    assert_eq!(manifest.content, ExportFormat::Markdown);
    assert_eq!(manifest.app_version, "1.2.3");
    assert_eq!(manifest.workspace.name.as_str(), "Family");
    assert_eq!(
        (
            manifest.counts.pages,
            manifest.counts.files,
            manifest.counts.file_bytes
        ),
        (2, 3, 5006)
    );
    let tags: Vec<_> = manifest.tags.iter().map(|tag| tag.name.as_str()).collect();
    assert_eq!(tags, ["travel"]);
    let people: Vec<_> = manifest
        .people
        .iter()
        .map(|it| it.display_name.as_str())
        .collect();
    assert_eq!(people, ["Ben", "Ana"]);
    // Only an export of a workspace has folders for spaces.
    assert_eq!(manifest.spaces.len(), 1);
    assert_eq!(manifest.spaces[0].folder, None);
    assert!(manifest.left_out.is_empty());
}

/// More places in merged cells than Markdown has room for.
fn too_large() -> Block {
    let cell = TableCell {
        kind: CellKind::Data,
        columns: CellSpan::MAX,
        rows: CellSpan::MIN,
        text: Vec::new(),
    };
    let rows = vec![TableRow {
        cells: vec![cell; 1100],
    }];
    Block::new(BlockContent::Table { rows })
}

#[test]
fn what_is_missing_is_named_in_the_archive() {
    let lost = LinkHref::file(file_id(8));
    let linked = Inline::Text {
        text: "the scan".to_owned(),
        marks: vec![Mark::Link { href: lost }],
    };
    let picture = Block::new(BlockContent::Image {
        file_id: Some(file_id(7)),
        alt: "A map".to_owned(),
        width: None,
        align: ImageAlign::default(),
    });
    let mut trip = Sheet::new(1, None, "Trip", vec![picture, paragraph(vec![linked])]);
    trip.files = vec![
        (file_id(9), "scan.pdf".to_owned(), b"pdf".to_vec()),
        (file_id(10), "kept.pdf".to_owned(), b"pdf".to_vec()),
    ];
    trip.lost = vec![file_id(9)];
    let mut gone = Sheet::new(2, Some(1), "Gone", Vec::new());
    gone.gone = true;
    let below_gone = Sheet::new(3, Some(2), "Still here", Vec::new());
    let mut damaged = Sheet::new(4, None, "Damaged", Vec::new());
    damaged.content = PageContent::Damaged;
    let large = Sheet::new(5, None, "Large", vec![too_large()]);
    let sheets = [trip, gone, below_gone, damaged, large];
    let mut setting = Setting::new(ExportFormat::Markdown);
    setting.exported = Exported::Space {
        space_id: space_id(1),
    };
    let markdown = texts(&written(&setting, &sheets));

    let left = "These were to be in this export and are not.\n\n\
        Trip.md (Trip): the file scan.pdf is missing\n\
        Trip/Gone.md (Gone): the page was deleted or closed to you while the export ran\n\
        Damaged.md (Damaged): its content could not be read\n\
        Large.md (Large): too large for Markdown; its content is in the folder zettel\n";
    assert_eq!(markdown["Left out.txt"], left);
    assert!(!markdown.contains_key("Trip/Gone.md"));
    assert!(!markdown.contains_key("Trip/_files/scan.pdf"));
    assert!(markdown.contains_key("Trip/_files/kept.pdf"));
    assert!(!markdown.contains_key("zettel/pages/00000000-0000-0000-0000-000000000002.json"));
    assert!(markdown.contains_key("Trip/Gone/Still here.md"));
    // What is not there keeps the address that Zettel has for it. A file of another page is no file that is
    // missing here: nothing says that it was to be in this export.
    let trip = &markdown["Trip.md"];
    assert!(
        trip.contains("![A map](zettel:file/00000000-0000-0000-0000-000000000007)"),
        "{trip}"
    );
    assert!(
        trip.contains("[the scan](zettel:file/00000000-0000-0000-0000-000000000008)"),
        "{trip}"
    );
    let damaged = &markdown["Damaged.md"];
    assert!(
        damaged
            .ends_with("---\n\nThe content of this page could not be read when it was exported.\n")
    );
    let large = &markdown["Large.md"];
    let note = "This page is not here as Markdown: the tables have more than 100000 places that are merged into \
        a cell or have none. Its content is in `zettel/pages/00000000-0000-0000-0000-000000000005.json`.\n";
    assert!(large.ends_with(note), "{large}");
    let record = serde_json::from_slice::<PageRecord>(
        markdown["zettel/pages/00000000-0000-0000-0000-000000000005.json"].as_bytes(),
    );
    assert_eq!(
        record.unwrap().content,
        PageContent::Whole {
            blocks: vec![too_large()]
        }
    );
    let record = serde_json::from_slice::<PageRecord>(
        markdown["zettel/pages/00000000-0000-0000-0000-000000000004.json"].as_bytes(),
    );
    assert_eq!(record.unwrap().content, PageContent::Damaged);

    let manifest =
        serde_json::from_slice::<Manifest>(markdown["zettel/export.json"].as_bytes()).unwrap();
    let whys: Vec<_> = manifest
        .left_out
        .iter()
        .map(|left| (left.why, left.page_id))
        .collect();
    let expected = [
        (Why::FileLost, page_id(1)),
        (Why::Gone, page_id(2)),
        (Why::Damaged, page_id(4)),
        (Why::TooLarge, page_id(5)),
    ];
    assert_eq!(whys, expected);
    let file = Some(LeftFile {
        id: file_id(9),
        name: FileName::try_from("scan.pdf".to_owned()).unwrap(),
    });
    assert_eq!(manifest.left_out[0].file, file);
    assert_eq!(manifest.counts.pages, 4);
    assert_eq!(manifest.counts.files, 1);

    // As HTML nothing is too large, and a picture that is not there is its description.
    setting.format = ExportFormat::Html;
    let html = texts(&written(&setting, &sheets));
    assert!(!html["Left out.txt"].contains("Large"));
    assert!(html["Trip.html"].contains("<p class=\"missing\">A map</p>"));
    assert!(html["Trip.html"].contains("<p><span class=\"outside\">the scan</span></p>"));
    assert!(
        html["Damaged.html"]
            .contains("<p class=\"missing\">The content of this page could not be read")
    );
    assert!(html["index.html"].contains("<a href=\"Trip/Gone.html\">Gone</a>"));
}

#[test]
fn an_archive_with_nothing_in_it_is_an_archive() {
    let mut setting = Setting::new(ExportFormat::Html);
    setting.exported = Exported::Page {
        page_id: page_id(99),
    };
    let archive = texts(&written(&setting, &[]));
    let names: Vec<&str> = archive.keys().map(String::as_str).collect();
    assert_eq!(names, ["index.html", "zettel/export.json"]);
    assert!(archive["index.html"].ends_with("<h1>Family</h1>\n</body></html>\n"));
    let manifest =
        serde_json::from_slice::<Manifest>(archive["zettel/export.json"].as_bytes()).unwrap();
    assert_eq!(manifest.counts.pages, 0);
}
