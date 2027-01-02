mod html;

use std::fmt::Write as _;

use zettel_api::{Icon, Mark};

use super::*;
use crate::blocks::lines;

/// A few files: `Trip.md`, which has the title "The trip", and `map.png`, `plan.pdf`.
#[derive(Default)]
struct Files {
    asked: Vec<String>,
}

const TRIP: PageId = PageId(uuid::Uuid::from_u128(1));
const MAP: FileId = FileId(uuid::Uuid::from_u128(2));
const PLAN: FileId = FileId(uuid::Uuid::from_u128(3));

impl Surroundings for Files {
    fn leads(&mut self, address: Address<'_>) -> Leads {
        let name = match address {
            Address::Relative(name) | Address::Name(name) | Address::Embedded(name) => name,
        };
        self.asked.push(format!("{address:?}"));
        match name.trim_start_matches("./") {
            "Trip.md" | "Trip" => Leads::Page {
                page: TRIP,
                title: "The trip".to_owned(),
            },
            "map.png" => Leads::Picture {
                file: MAP,
                name: "map.png".to_owned(),
            },
            "plan.pdf" => Leads::File {
                file: PLAN,
                name: "plan.pdf".to_owned(),
            },
            _ => Leads::Nowhere,
        }
    }
}

/// The page in a few letters: a line for each block, with its kind, and its marks in brackets.
fn picture(blocks: &[Block]) -> String {
    let mut all = String::new();
    for block in blocks {
        all.push_str(&"  ".repeat(block.indent.get().into()));
        let more = match &block.content {
            BlockContent::Callout { icon, color, .. } => {
                format!(" {} {color:?}", icon.as_ref().map_or("", Icon::as_str))
            }
            BlockContent::Image {
                file_id,
                alt,
                width,
                ..
            } => {
                format!(
                    " {:?} {alt:?} {:?}",
                    file_id.map(|id| id.0.as_u128()),
                    width.map(ImageWidth::get)
                )
            }
            BlockContent::File { file_id, name } => {
                format!(" {:?} {name:?}", file_id.map(|id| id.0.as_u128()))
            }
            BlockContent::Code { language, text, .. } => {
                format!(" {:?} {text:?}", language.as_ref().map(|it| it.as_str()))
            }
            BlockContent::Todo { state, .. } => format!(" {state:?}"),
            BlockContent::Heading { level, .. } => format!(" {level:?}"),
            BlockContent::Paragraph { .. }
            | BlockContent::Bulleted { .. }
            | BlockContent::Numbered { .. }
            | BlockContent::Toggle { .. }
            | BlockContent::Quote { .. }
            | BlockContent::Html { .. }
            | BlockContent::Divider
            | BlockContent::Contents
            | BlockContent::PageLink { .. }
            | BlockContent::Database { .. }
            | BlockContent::LinkPreview { .. }
            | BlockContent::Embed { .. }
            | BlockContent::Table { .. }
            | BlockContent::Unsupported { .. } => String::new(),
        };
        let kind = serde_json::to_value(&block.content).unwrap();
        write!(all, "{}{more}:", kind["type"].as_str().unwrap()).unwrap();
        for line in lines(&block.content) {
            all.push(' ');
            for inline in line {
                match inline {
                    Inline::Text { text, marks } if marks.is_empty() => all.push_str(text),
                    Inline::Text { text, marks } => write!(
                        all,
                        "[{text}|{}]",
                        marks.iter().map(mark).collect::<Vec<_>>().join(",")
                    )
                    .unwrap(),
                    Inline::LineBreak => all.push('⏎'),
                    Inline::Mention { .. } => all.push_str("<somebody>"),
                    Inline::PageLink { page_id } => {
                        write!(all, "<page {}>", page_id.0.as_u128()).unwrap()
                    }
                }
            }
        }
        all.truncate(all.trim_end().len());
        all.push('\n');
    }
    all
}

fn mark(mark: &Mark) -> String {
    match mark {
        Mark::Link { href } => match href.target() {
            zettel_api::LinkTarget::Page(id) => format!("page {}", id.0.as_u128()),
            zettel_api::LinkTarget::File(id) => format!("file {}", id.0.as_u128()),
            zettel_api::LinkTarget::Web(web) => web.to_owned(),
        },
        Mark::Color { .. } => "lit".to_owned(),
        other @ (Mark::Bold
        | Mark::Italic
        | Mark::Underline
        | Mark::Strike
        | Mark::Code
        | Mark::Math
        | Mark::Comment { .. }) => format!("{other:?}").to_lowercase(),
    }
}

fn read(markdown: &str, dialect: Dialect) -> (String, Vec<(Changed, usize)>) {
    let read = read_foreign(markdown, dialect, &mut Files::default(), 1_000).unwrap();
    (picture(&read.blocks), read.changed.counts().collect())
}

#[track_caller]
fn is(markdown: &str, dialect: Dialect, expected: &str, changed: &[(Changed, usize)]) {
    let (found, counted) = read(markdown, dialect);
    assert_eq!(
        (found.trim_end(), &counted[..]),
        (expected, changed),
        "{markdown}"
    );
}

#[test]
fn links_between_files_lead_to_pages_and_files() {
    use Changed as C;
    let is = |text: &str, expected: &str, changed: &[(C, usize)]| {
        is(text, Dialect::Markdown, expected, changed)
    };
    is(
        "a [day](Trip.md) and [The trip](./Trip.md)",
        "paragraph: a [day|page 1] and <page 1>",
        &[],
    );
    is(
        "[there](Trip.md#day-2)",
        "paragraph: [there|page 1]",
        &[(C::Anchor, 1)],
    );
    is("[the plan](plan.pdf)", "file Some(3) \"the plan\":", &[]);
    is("[gone](gone.md) x", "paragraph: gone (gone.md) x", &[]);
    is(
        "[top](#top) [w](https://example.org/a#b)",
        "paragraph: top [w|https://example.org/a#b]",
        &[(C::Anchor, 1)],
    );
    is(
        "[x](javascript:alert) y",
        "paragraph: x (javascript:alert) y",
        &[(C::AddressAsText, 1)],
    );
    // Nothing in a file has an id of ours.
    let ours = format!(
        "[x](zettel:page/{}) [@Ana](zettel:user/{}) y",
        TRIP.0, TRIP.0
    );
    let (found, _) = read(&ours, Dialect::Markdown);
    assert!(
        found.starts_with("paragraph: x (zettel:page/") && !found.contains('<'),
        "{found}"
    );
    let ours = format!(
        "| a |\n|---|\n| b | [x](zettel:page/{0}) [c](ZETTEL:user/{0}) |\n\n<details><summary>[y](zettel:page/{0})</summary>\n\n</details>",
        TRIP.0
    );
    let (found, _) = read(&ours, Dialect::Markdown);
    assert_eq!(found, "table: a b x c\ntoggle: y\n");
}

#[test]
fn pictures_have_a_block_wherever_they_stand() {
    use Changed as C;
    let is = |text: &str, expected: &str, changed: &[(C, usize)]| {
        is(text, Dialect::Markdown, expected, changed)
    };
    let map = "image Some(2) \"\" None:";
    is("![](map.png)", map, &[]);
    is(
        "one\n![](map.png)\ntwo ![m|360](map.png) three",
        &format!(
            "paragraph: one\n{map}\nparagraph: two\nimage Some(2) \"m\" Some(50):\nparagraph: three"
        ),
        &[],
    );
    is("- a\n  ![](map.png)", &format!("bulleted: a\n  {map}"), &[]);
    is(
        "# A ![](map.png)",
        &format!("heading One: A\n{map}"),
        &[(C::PictureMoved, 1)],
    );
    is(
        "**![m](map.png)**",
        "paragraph: [m|bold,file 2]",
        &[(C::PictureAsLink, 1)],
    );
    is(
        "![m](https://example.org/a.png) x",
        "paragraph: [m|https://example.org/a.png] x",
        &[(C::RemotePictureAsLink, 1)],
    );
    is(
        "[![m](map.png)](https://example.org)",
        "paragraph: [m|https://example.org]\nimage Some(2) \"m\" None:",
        &[],
    );
    is(
        "[![b](https://b.org)](https://a.org)",
        "paragraph: [b|https://a.org] [b|https://b.org]",
        &[(C::RemotePictureAsLink, 1)],
    );
    is(
        "<p align=\"center\">\n<img src=\"map.png\" width='720px' alt=a>\n</p>",
        "image Some(2) \"a\" Some(100):",
        &[],
    );
    is(
        "<p align=\"center\"><a href=\"https://example.org?a=1&amp;b\"><img src=\"map.png\" alt=m></a> <img src=map.png></p>",
        "paragraph: [m|https://example.org?a=1&b]\nimage Some(2) \"m\" None:\nimage Some(2) \"\" None:",
        &[],
    );
    is(
        "<p><a href='https://example.org'><img src=map.png></a></p>",
        "paragraph: [https://example.org|https://example.org]\nimage Some(2) \"\" None:",
        &[],
    );
    is(
        "[![](map.png)](https://example.org)",
        "paragraph: [https://example.org|https://example.org]\nimage Some(2) \"\" None:",
        &[],
    );
    is(
        "a <!-- secret --> <kbd>b</kbd>\n\n<!--\n\nx\n-->",
        "paragraph: a  <kbd>b</kbd>",
        &[(C::CommentRemoved, 2), (C::HtmlAsText, 1)],
    );
}

#[test]
fn obsidian_says_more() {
    use Changed as C;
    let is = |text: &str, expected: &str, changed: &[(C, usize)]| {
        is(text, Dialect::Obsidian, expected, changed)
    };
    is(
        "[[Trip]] and [[Trip|day]], [[Trip#Two#Three]], [[Nowhere]] [[Nowhere|x]]",
        "paragraph: <page 1> and [day|page 1], [Trip > Two > Three|page 1], Nowhere x (Nowhere)",
        &[(C::Anchor, 1)],
    );
    is(
        "[[#Below]] [[Trip#^abc|q]]",
        "paragraph: Below [q|page 1]",
        &[(C::Anchor, 2)],
    );
    is("![[Trip]]", "page_link:", &[(C::EmbedAsLink, 1)]);
    is(
        "a\n![[map.png|360x200]]\n![[plan.pdf]]",
        "paragraph: a\nimage Some(2) \"map.png\" Some(50):\nfile Some(3) \"plan.pdf\":",
        &[],
    );
    is(
        "`[[Trip]] ==a== %%b%%` ==c **d**== a == b",
        "paragraph: [[[Trip]] ==a== %%b%%|code] [c |lit][d|bold,lit] a == b",
        &[],
    );
    is(
        "a %%not\nthis%% b\nc ^name",
        "paragraph: a  b⏎c",
        &[(C::Anchor, 1), (C::CommentRemoved, 1)],
    );
    is(
        "- [ ] a\n- [x] b\n- [/] c\n- [?] d",
        "todo Open: a\ntodo Done: b\ntodo Open: c\ntodo Open: d",
        &[(C::TaskState, 2)],
    );
    is(
        "> [!tip] A *title*\n> text\n> - item",
        "callout 💡 Green: A [title|italic]\n  paragraph: text\n  bulleted: item",
        &[],
    );
    is(
        "> [!FAQ]- Why?\n> Because.",
        "toggle: ❓ Why?\n  paragraph: Because.",
        &[(C::FoldedCallout, 1)],
    );
    is("> [!info]\n> text", "callout ℹ️ Blue: text", &[]);
    is(
        "> [!recipe]+\n> Soup",
        "callout ℹ️ Blue: Recipe\n  paragraph: Soup",
        &[(C::UnknownCallout, 1)],
    );
    is(
        "> [!note]\n> > [!bug] In\n> > x",
        "callout ℹ️ Blue:\n  callout 🐛 Rose: In\n    paragraph: x",
        &[],
    );
    is(
        "| a | b |\n|---|---|\n| [[Trip\\|x]] | ![[map.png]] |",
        "table: a b [x|page 1]\nimage Some(2) \"map.png\" None:",
        &[(C::PictureMoved, 1)],
    );
    is(
        "$$\nx^2\n$$\nand $a_b_c$",
        "code Some(\"math\") \"x^2\":\nparagraph: and [a_b_c|math]",
        &[],
    );
    is(
        "a[^1]\n\n[^1]: Smith",
        "paragraph: a[^1]\nparagraph: [^1]: Smith",
        &[(C::FootnoteAsText, 1)],
    );
}

/// Two signs that nobody has meant as a comment take nothing away.
#[test]
fn a_comment_ends_where_somebody_can_have_meant_it() {
    use Changed as C;
    let is = |text: &str, expected: &str, changed: &[(C, usize)]| {
        is(text, Dialect::Obsidian, expected, changed)
    };
    is(
        "Sales grew 100%% here\n\n## Why\n\n```\nx\n```\n\nCosts fell 50%% too",
        "paragraph: Sales grew 100%% here\nheading Two: Why\ncode None \"x\":\nparagraph: Costs fell 50%% too",
        &[],
    );
    is("- a 1%%\n- b 2%%", "bulleted: a 1%%\nbulleted: b 2%%", &[]);
    is(
        "| a 1%% | b 2%% |\n|---|---|\n| c | d |",
        "table: a 1%% b 2%% c d",
        &[],
    );
    is(
        "$$\na %% one\n$$\n\nkept\n\n$$\nb %% two\n$$",
        "code Some(\"math\") \"a %% one\":\nparagraph: kept\ncode Some(\"math\") \"b %% two\":",
        &[],
    );
    // A sign that ends nothing does not take the next one along.
    is(
        "1%%\n\na %%b%% c",
        "paragraph: 1%%\nparagraph: a  c",
        &[(C::CommentRemoved, 1)],
    );
    is(
        "a\n\n%%\nb\n\nc %%\n\nd",
        "paragraph: a\nparagraph: d",
        &[(C::CommentRemoved, 1)],
    );
    // What closes a comment opens no other one.
    is(
        "Text %% a remark that\n\ngoes on\n%%\n# Plan\nImportant words.\n%% later %%",
        "paragraph: Text\nheading One: Plan\nparagraph: Important words.",
        &[(C::CommentRemoved, 2)],
    );
    is(
        "%% todo\n\nImportant\n\nIt grew 100%% so\n\nand 50 %%",
        "paragraph: %% todo\nparagraph: Important\nparagraph: It grew 100%% so\nparagraph: and 50 %%",
        &[(C::CommentUnclear, 1)],
    );
    // One of three has no partner, and it can be any.
    is(
        "%% todo\n\nImportant\n\n%%\n\nb\n\n%%\n\na %%c%% d",
        "paragraph: %% todo\nparagraph: Important\nparagraph: %%\nparagraph: b\nparagraph: %%\nparagraph: a  d",
        &[(C::CommentRemoved, 1), (C::CommentUnclear, 3)],
    );
    // In quotes and lists, and over what begins in it.
    is(
        "> a\n>\n> %%\n> b\n>\n> c\n> %%\n>\n> d",
        "quote: a\n  paragraph: d",
        &[(C::CommentRemoved, 1)],
    );
    is(
        "1. %%\n   a\n\n   b\n   %%\n2. c",
        "numbered:\nnumbered: c",
        &[(C::CommentRemoved, 1)],
    );
    is(
        "Text\n%% note:\n- a\n- b\n%%\n\nc",
        "paragraph: Text\nparagraph: c",
        &[(C::CommentRemoved, 1)],
    );
    is(
        "%%price $5%% and 6$",
        "paragraph: and 6$",
        &[(C::CommentRemoved, 1)],
    );
    is(
        "%%\n```\na\n%%\n\nb %%c%% d",
        "paragraph: b  d",
        &[(C::CommentRemoved, 2)],
    );
}

/// Whoever reads that something was left out can see what it was.
#[test]
fn a_change_says_what_it_is_about() {
    let many: String = (0..30).map(|at| format!("%%note {at}%% ")).collect();
    let text = format!(
        "a <!-- one --> %%two%%\n\n<p>\n<!-- three\n-->\n</p>\n\n[x](odd:y) [z](odd:y) {many}"
    );
    let read = read_foreign(&text, Dialect::Obsidian, &mut Files::default(), 100).unwrap();
    let told = |what: Changed| {
        let told = read
            .changed
            .told()
            .iter()
            .filter(move |told| told.what == what);
        told.map(|told| (&*told.text, told.times))
            .collect::<Vec<_>>()
    };
    assert_eq!(told(Changed::AddressAsText), [("odd:y", 2)]);
    let comments = told(Changed::CommentRemoved);
    assert_eq!(comments.len(), 20);
    assert_eq!(comments[..2], [("two", 1), ("note 0", 1)]);
    assert!(
        read.changed
            .counts()
            .any(|it| it == (Changed::CommentRemoved, 33))
    );
    let long = format!("%%{}%%", "é".repeat(5_000));
    let read = read_foreign(&long, Dialect::Obsidian, &mut Files::default(), 100).unwrap();
    assert_eq!(read.changed.told()[0].text.chars().count(), 200);
}

#[test]
fn a_line_has_a_link_to_what_it_shows() {
    let read = |line: &str| {
        let (text, _) = read_foreign_line(line, Dialect::Obsidian, &mut Files::default());
        picture(&[Block::new(BlockContent::Paragraph { text })])
    };
    assert_eq!(read("[[map.png]]"), "paragraph: [map.png|file 2]\n");
    assert_eq!(read("![[map.png]]"), "paragraph: [map.png|file 2]\n");
    assert_eq!(read("![[plan.pdf]]"), "paragraph: [plan.pdf|file 3]\n");
    assert_eq!(
        read("see ![[map.png]] and [[Trip]]"),
        "paragraph: see [map.png|file 2] and <page 1>\n"
    );
}

#[test]
fn an_address_without_brackets_is_a_link() {
    let is = |text: &str, expected: &str| is(text, Dialect::Obsidian, expected, &[]);
    is(
        "see https://example.org/a_b?c=1. And (http://b.org/x_(y)), `https://c.org`",
        "paragraph: see [https://example.org/a_b?c=1|https://example.org/a_b?c=1]. And ([http://b.org/x_(y)|http://b.org/x_(y)]), [https://c.org|code]",
    );
    is("- https://a.org", "bulleted: [https://a.org|https://a.org]");
    is(
        "==https://a.org== xhttps://b.org https:// [w https://c.org](https://a.org)",
        "paragraph: [https://a.org|https://a.org,lit] xhttps://b.org https:// [w https://c.org|https://a.org]",
    );
    is(
        "> [!tip] At https://a.org\n> x",
        "callout 💡 Green: At [https://a.org|https://a.org]\n  paragraph: x",
    );
    is(
        "(https://a.org/x… https://b.org—and （https://c.org）と",
        "paragraph: ([https://a.org/x|https://a.org/x]… [https://b.org|https://b.org]—and （[https://c.org|https://c.org]）と",
    );
    is(
        "# https://a.org",
        "heading One: [https://a.org|https://a.org]",
    );
}

#[test]
fn only_a_heading_at_the_top_is_a_title() {
    let heading = |text: &str| glance(text).heading;
    assert_eq!(heading("\n# *One*\n\n# Two").as_deref(), Some("One"));
    let hidden = "<!-- for\n\nus -->\n# One";
    assert_eq!(heading(hidden).as_deref(), Some("One"));
    for text in [
        "words\n\n# One",
        "## Zero\n\n# One",
        "- # One",
        "***\n# One",
        "<p>\n\n# One",
    ] {
        assert_eq!(heading(text), None, "{text}");
    }
}

#[test]
fn a_glance_says_what_a_text_names() {
    let text = "# The *trip*\n\n#travel and (#no) #2026 #a/b/ `#code` [[#x]] [#y](z.md)\n\n[[Trip#a|b]] ![[map.png]] [w](https://x.org)\n```\n#c\n```\n%%#d%% #é🍲, #e.";
    let found = glance(text);
    assert_eq!(found.heading.as_deref(), Some("The trip"));
    assert_eq!(found.tags, ["travel", "a/b", "é🍲", "e"]);
    let named: Vec<_> = found.addresses().collect();
    assert_eq!(
        named,
        [
            Address::Relative("z.md"),
            Address::Name("Trip"),
            Address::Name("map.png")
        ]
    );
}

/// Words that somebody has made up to keep this busy: each is as long as a note can be, and is looked at a few times.
#[test]
fn no_word_is_counted_again_for_each_of_its_letters() {
    const LONG: usize = 4 << 20;
    let nested = LONG / 20;
    for text in [
        format!("http://a.b{} ", ")".repeat(16_000)).repeat(LONG / 16_000),
        format!("http://a.b/{}", ")]}".repeat(LONG / 3)),
        "==http://a.b".repeat(LONG / 12),
        "xhttp://a.b".repeat(LONG / 11),
        format!(
            "{}{}{}",
            "![".repeat(nested),
            "word ".repeat(LONG / 5),
            "](a.png)".repeat(nested)
        ),
        "<!-- ".repeat(LONG / 5),
        "#a/".repeat(LONG / 3),
        "a %% ".repeat(LONG / 5),
        "x==".repeat(LONG / 3),
    ] {
        let begun = std::time::Instant::now();
        let read = read_foreign(&text, Dialect::Obsidian, &mut Files::default(), 2_000_000);
        assert!(read.is_ok());
        let _glance = glance(&text);
        let took = begun.elapsed();
        assert!(took.as_secs() < 30, "{}: {took:?}", &text[..20]);
    }
}

/// A piece of a note: what is written, and whether its word `w` is in a comment.
const PIECES: [(&str, bool); 14] = [
    ("w", false),
    ("# w", false),
    ("- w\n- x", false),
    ("Grew 100%% w", false),
    ("w fell 50 %%", false),
    ("a %%w%% b", true),
    ("%% w %%", true),
    ("%%\nw\n\nx\n%%", true),
    ("> %%\n> w\n>\n> x\n> %%", true),
    ("a %% w\n\nx\n%%", true),
    ("%% w", false),
    ("a %% w", false),
    ("`%% w`", false),
    ("```\n%%\nw\n%%\n```", false),
];

proptest::proptest! {
    /// Every word outside of a well-formed comment is on the page.
    #[test]
    fn no_visible_word_is_lost(pieces in proptest::collection::vec(proptest::sample::select(PIECES.to_vec()), 1..9)) {
        let word = |at: usize| format!("word{}end", char::from(b'a' + u8::try_from(at).unwrap()));
        let text: Vec<_> = pieces.iter().enumerate().map(|(at, (piece, _))| piece.replace('w', &word(at))).collect();
        let text = text.join("\n\n");
        let page = read(&text, Dialect::Obsidian).0;
        for (at, (_, is_comment)) in pieces.iter().enumerate() {
            proptest::prop_assert!(*is_comment || page.contains(&word(at)), "{} is lost: {text:?}", word(at));
        }
    }

    /// Whatever a text is, it gives blocks, and names nothing by an id that nobody has given.
    #[test]
    fn any_text_is_read(
        pieces in proptest::collection::vec(proptest::sample::select(vec![
            "[[", "]]", "![[", "Trip", "map.png", "|", "#", "^a", "%%", "==", "\n", "\n\n", "> ", "[!tip]", "-", " ", "- [/] ", "**", "`", "```\n",
            "$", "$$", "[^1]", "[^1]: ", "](", ")", "[", "<img src=map.png>", "<!--", "-->", "<details><summary>", "</summary>", "</details>", "| a |\n|---|\n", "word", "é", "# ", "  ",
        ]), 0..40),
    ) {
        let text = pieces.concat();
        for dialect in [Dialect::Markdown, Dialect::Obsidian] {
            let read = read_foreign(&text, dialect, &mut Files::default(), 1_000).unwrap();
            for page in crate::blocks::links(&read.blocks).pages {
                proptest::prop_assert_eq!(page, TRIP);
            }
        }
        let _glance = glance(&text);
    }
}
