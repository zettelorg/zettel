use std::collections::BTreeSet;

use serde_json::Value;
use utoipa::PartialSchema as _;
use zettel_api::{Block, BlockContent, DisplayName, ExportFormat, HeadingLevel, Inline, Mark};
use zettel_export::{Manifest, PageContent, PageRecord};

use crate::support::{Setting, Sheet, file_id, page_id, texts, title, user_id, written};

/// One block of every kind, as the API publishes them.
const GOLDEN: &str = include_str!("../../../api/src/blocks_golden.json");

const PAGE: u128 = 0x0190_b2f0_7c3a_7e4b_9a51_0242_ac12_0002;
const FILE: u128 = 0x0190_b2f0_7c3a_7e4b_9a51_0242_ac12_0003;
const USER: u128 = 0x0190_b2f0_7c3a_7e4b_9a51_0242_ac12_0001;

/// The kinds of block that there are, by the schema that the API publishes: not by a list of this test.
fn kinds() -> BTreeSet<String> {
    let schema = serde_json::to_value(BlockContent::schema()).unwrap();
    let kind = |of: &Value| {
        of["properties"]["type"]["enum"][0]
            .as_str()
            .map(str::to_owned)
    };
    let kinds: BTreeSet<String> = schema["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(kind)
        .collect();
    assert!(kinds.len() >= 15, "{schema}");
    kinds
}

/// What a block of each kind is in Markdown and in HTML. A new kind has to get its answer here, or
/// `every_kind_of_block_is_exported_and_read_back` fails: decide what it is outside of Zettel, and whether it may be
/// shown at all.
fn answer(kind: &str) -> Option<(&'static str, &'static str)> {
    let answer = match kind {
        "heading" => ("# Trip\n", "<h2 id=\"heading-1\">Trip</h2>"),
        "paragraph" => (
            "[**_<u>~~`all`~~</u>_**](https://example.org)\\\n\
             [@Ana](zettel:user/0190b2f0-7c3a-7e4b-9a51-0242ac120001)[Other](Other.md)$`x^2`$\n",
            "<p><strong><em><u><s><code><a href=\"https://example.org\" rel=\"noopener noreferrer\">\
             <span class=\"c-rose\">all</span></a></code></s></u></em></strong><br>\
             <span class=\"mention\">@Ana</span><a href=\"Other.html\">Other</a>\
             <code class=\"math\">x^2</code></p>",
        ),
        "bulleted" => ("\n- <br>\n", "<ul><li>"),
        "numbered" => ("  4. <br>\n\n  5. <br>\n", "<ol><li value=\"4\">"),
        "todo" => (
            "- [x] <br>\n",
            "<ul class=\"todo\"><li><input type=\"checkbox\" disabled=\"\" checked=\"\"> ",
        ),
        "toggle" => (
            "<details><summary></summary>\n",
            "<details open=\"\"><summary></summary>",
        ),
        "quote" => ("\n> <br>\n", "<blockquote><p></p>"),
        "callout" => (
            "> [!WARNING]\n> 💡<!-- icon -->\n",
            "<aside class=\"c-amber\"><span>💡</span><div><p></p></div></aside>",
        ),
        "code" => (
            "```c++\nint a;\n",
            "<pre data-language=\"c++\" class=\"wrap\"><code>int a;\n</code></pre>",
        ),
        // Its source in both, never markup. `html preview` is how Zettel knows the block again; every other
        // program reads a fence of code in the language `html`.
        "html" => (
            "```html preview\n<h1>Trip</h1>\n```\n",
            "<pre data-language=\"html\"><code>&lt;h1&gt;Trip&lt;/h1&gt;</code></pre>",
        ),
        "divider" => ("\n\n---\n\n[TOC]", "<hr>"),
        // The name of a block that many programs list the headings for. In HTML they are listed here.
        "contents" => (
            "\n[TOC]\n",
            "<nav class=\"contents\"><ul><li class=\"l1\"><a href=\"#heading-1\">Trip</a></li></ul></nav>",
        ),
        "image" => (
            "![A lighthouse](Trip/_files/map.png)",
            "<figure class=\"center\"><img src=\"Trip/_files/map.png\" alt=\"A lighthouse\" style=\"width: 50%\">\
             </figure>",
        ),
        "file" => (
            "\n[report.pdf]()\n",
            "<p class=\"file\"><span class=\"outside\">report.pdf</span></p>",
        ),
        "page_link" => (
            "\n[Other](Other.md)\n",
            "<p class=\"page\"><a href=\"Other.html\">Other</a></p>",
        ),
        // A link to its page in both: the rows are pages of the export, each with its values. The word behind the address
        // is how Zettel knows the block again.
        "database" => (
            "\n[Other](Other.md \"database 0190b2f0-7c3a-7e4b-9a51-0242ac120004\")\n",
            "<p class=\"database\"><a href=\"Other.html\">Other</a></p>",
        ),
        // The link with its words in both, and nothing that the other site has: no picture of it and no frame. The
        // word behind the address is how Zettel knows the block again; every other program reads a link.
        "link_preview" => (
            "\n[Our plan for June](https://example.org/trip \"preview\")\n",
            "<p class=\"link\"><a href=\"https://example.org/trip\" rel=\"noopener noreferrer\">\
             Our plan for June</a></p>",
        ),
        "embed" => (
            "\n[https://vimeo.com/76979871](https://vimeo.com/76979871 \"embed\")\n",
            "<p class=\"link\"><a href=\"https://vimeo.com/76979871\" rel=\"noopener noreferrer\">\
             https://vimeo.com/76979871</a></p>",
        ),
        "table" => (
            "| | |\n| --- | --- |\n",
            "<table><tr><th colspan=\"2\"></th></tr></table>",
        ),
        "unsupported" => ("\nPlan\n", "<p>Plan</p>"),
        _ => return None,
    };
    Some(answer)
}

fn sheets() -> Vec<Sheet> {
    let blocks: Vec<Block> = serde_json::from_str(GOLDEN).unwrap();
    let mut trip = Sheet::new(1, None, "Trip", blocks);
    trip.files = vec![(file_id(FILE), "map.png".to_owned(), b"png".to_vec())];
    trip.names.pages.insert(page_id(PAGE), title("Other"));
    let ana = DisplayName::try_from("Ana".to_owned()).unwrap();
    trip.names.people.insert(user_id(USER), ana);
    let mut other = Sheet::new(PAGE, None, "Other", Vec::new());
    other.space = trip.space;
    vec![trip, other]
}

#[test]
fn every_kind_of_block_is_exported_and_read_back() {
    let golden: Vec<Block> = serde_json::from_str(GOLDEN).unwrap();
    let kind_of = |block: &Block| {
        let json = serde_json::to_value(&block.content).unwrap();
        json["type"].as_str().unwrap().to_owned()
    };
    let examples: BTreeSet<String> = golden.iter().map(kind_of).collect();
    let mut setting = Setting::new(ExportFormat::Markdown);
    setting.exported = zettel_export::Exported::Space {
        space_id: crate::support::space_id(1),
    };
    let markdown = texts(&written(&setting, &sheets()));
    setting.format = ExportFormat::Html;
    let html = texts(&written(&setting, &sheets()));
    let (markdown_page, html_page) = (&markdown["Trip.md"], &html["Trip.html"]);
    for kind in kinds() {
        assert!(
            examples.contains(&kind),
            "no example of a block of the kind {kind}"
        );
        let (in_markdown, in_html) = answer(&kind)
            .unwrap_or_else(|| panic!("the export has no answer for a block of the kind {kind}"));
        assert!(
            markdown_page.contains(in_markdown),
            "{kind}: {in_markdown:?} is not in\n{markdown_page}"
        );
        assert!(
            html_page.contains(in_html),
            "{kind}: {in_html:?} is not in\n{html_page}"
        );
    }

    // Nothing of another site is shown or loaded by a page of the archive: the one picture is the page's own.
    assert!(!html_page.contains("<iframe"), "{html_page}");
    assert_eq!(html_page.matches("<img").count(), 1, "{html_page}");

    // The file for Zettel has the blocks themselves, whatever the pages are written as: ids, colours, the width
    // of the picture, where the comment is, the merged cell, the unknown block.
    for archive in [&markdown, &html] {
        let record = &archive[&format!("zettel/pages/{}.json", page_id(1).0)];
        let record = serde_json::from_slice::<PageRecord>(record.as_bytes()).unwrap();
        assert_eq!(
            record.content,
            PageContent::Whole {
                blocks: golden.clone()
            }
        );
        assert_eq!(record.title, title("Trip"));
        let manifest =
            serde_json::from_slice::<Manifest>(archive["zettel/export.json"].as_bytes()).unwrap();
        assert_eq!(manifest.counts.pages, 2);
        assert_eq!(
            manifest.doc_schema_version,
            zettel_doc::schema::DOC_SCHEMA_VERSION
        );
    }
}

#[test]
fn the_list_of_headings_has_the_names_in_them_and_a_formula_is_written_as_one() {
    let text = |text: &str, marks: &[Mark]| Inline::Text {
        text: text.to_owned(),
        marks: marks.to_vec(),
    };
    let heading = |text: Vec<Inline>| BlockContent::Heading {
        level: HeadingLevel::One,
        text,
    };
    let link = Inline::PageLink {
        page_id: page_id(2),
    };
    let ana = Inline::Mention {
        id: None,
        user_id: user_id(1),
    };
    let blocks = [
        BlockContent::Contents,
        heading(vec![link]),
        heading(vec![text("With ", &[]), ana]),
        BlockContent::Paragraph {
            text: vec![
                text("\\frac{", &[Mark::Math]),
                text("a", &[Mark::Bold, Mark::Math]),
                text("}{b}", &[Mark::Math]),
            ],
        },
    ];
    let mut trip = Sheet::new(1, None, "Trip", blocks.map(Block::new).to_vec());
    trip.names.pages.insert(page_id(2), title("Other"));
    let ana = DisplayName::try_from("Ana".to_owned()).unwrap();
    trip.names.people.insert(user_id(1), ana);
    let other = Sheet::new(2, None, "Other", Vec::new());
    let setting = Setting::new(ExportFormat::Html);
    let page = &texts(&written(&setting, &[trip, other]))["General/Trip.html"];
    for part in [
        "<li class=\"l1\"><a href=\"#heading-1\">Other</a></li>",
        "<li class=\"l1\"><a href=\"#heading-2\">With @Ana</a></li>",
        "<code class=\"math\">\\frac{a}{b}</code>",
    ] {
        assert!(page.contains(part), "{part:?} is not in\n{page}");
    }
}
