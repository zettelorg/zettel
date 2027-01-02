use std::ops::Range;

use serde_json::{Value, json};
use zettel_api::{
    BlockColor, BlockId, CellKind, CellSpan, FileKind, HeadingLevel, ImageAlign, LongLines,
    PageKind, ThreadId, TodoState,
};
use zettel_doc::blocks::{comment_mark, read, seed_again};
use zettel_doc::engine::{ClientId, DocEngine, Edit, Element, Node, OctoEngine, Stored, TextRun};
use zettel_doc::schema::engine_config;
use zettel_test_support::fixtures::every_block;

use super::*;

const OWN: &str = "https://notes.example.org";

fn shown(page: PageId) -> PublicPageRef {
    PublicPageRef {
        page_id: page,
        title: "Shown".to_owned().try_into().unwrap(),
        icon: None,
        kind: PageKind::Page,
    }
}

fn stored(file: FileId) -> StoredFile {
    StoredFile {
        id: file,
        name: "a.png".to_owned().try_into().unwrap(),
        kind: FileKind::Image,
        size_bytes: 1,
    }
}

/// The mark that a link to this address leaves on a text.
fn led(known: &Known<'_>, address: &str) -> Value {
    let href = LinkHref::parse(address).unwrap();
    serde_json::to_value(known.mark(Mark::Link { href })).unwrap()
}

#[test]
fn a_link_leads_to_what_is_shown_or_out_of_here() {
    let (page, file) = (PageId::generate(), FileId::generate());
    let known = Known::new(
        OWN,
        (&[shown(page)], &[], &[stored(file)]),
        Vec::new(),
        Embeds::On,
    )
    .unwrap();
    let web = |address: &str| json!({ "type": "link", "href": address });
    let upper = |id: uuid::Uuid| id.to_string().to_uppercase();
    for (address, expected) in [
        (
            format!("zettel:page/{}", page.0),
            json!({ "type": "page", "page_id": page }),
        ),
        (
            format!("zettel:page/{}", upper(page.0)),
            json!({ "type": "page", "page_id": page }),
        ),
        (format!("zettel:page/{}", file.0), Value::Null),
        (
            format!("zettel:file/{}", upper(file.0)),
            json!({ "type": "file", "file_id": file }),
        ),
        (format!("zettel:file/{}", page.0), Value::Null),
        // Into a workspace of this server, however it is written.
        (format!("{OWN}/w/family/p/{}", page.0), Value::Null),
        (
            "HTTPS://Notes.example.org:443/w/family".to_owned(),
            Value::Null,
        ),
        (format!("{OWN}/shared/../w/family"), Value::Null),
        (OWN.to_owned(), Value::Null),
    ] {
        assert_eq!(led(&known, &address), expected, "{address}");
    }
    for elsewhere in [
        "https://example.org/w/family",
        "http://notes.example.org/w/family",
        "https://notes.example.org.example.com/",
        "https://notes.example.org/shared/ab",
        "mailto:ana@example.org",
    ] {
        assert_eq!(led(&known, elsewhere), web(elsewhere), "{elsewhere}");
    }
}

#[test]
fn a_visitor_sees_code_and_pictures_as_the_page_has_them() {
    let page = vec![
        Block::new(BlockContent::Code {
            language: None,
            long_lines: LongLines::Wrap,
            text: "a".to_owned(),
        }),
        Block::new(BlockContent::Image {
            file_id: None,
            alt: String::new(),
            width: None,
            align: ImageAlign::End,
        }),
    ];
    let known = Known::new(OWN, (&[], &[], &[]), Vec::new(), Embeds::On).unwrap();
    let after = serde_json::to_value(for_visitors(page, &known)).unwrap();
    assert_eq!(after[0]["content"]["long_lines"], "wrap");
    assert_eq!(after[1]["content"]["align"], "end");
}

/// Everything that a page can have, for a visitor who sees no other page, no file and nobody.
#[test]
fn no_id_of_anything_that_is_not_shown_is_left() {
    let mut page = every_block().unwrap();
    let file = Some(FileId::generate());
    page.push(Block::new(BlockContent::File {
        file_id: file,
        name: "plan.pdf".to_owned(),
    }));
    page.push(Block::new(BlockContent::Paragraph {
        text: vec![
            Inline::PageLink {
                page_id: PageId::generate(),
            },
            Inline::Mention {
                id: None,
                user_id: UserId::generate(),
            },
        ],
    }));
    let known = Known::new(OWN, (&[], &[], &[]), Vec::new(), Embeds::On).unwrap();
    let count = page.len();
    let ids = zettel_doc::blocks::links(&page);
    assert!(!ids.pages.is_empty() && !ids.files.is_empty() && !ids.people.is_empty());
    let before = serde_json::to_string(&page).unwrap();
    let after = for_visitors(page, &known);
    assert_eq!(after.len(), count);
    let after = serde_json::to_string(&after).unwrap();
    let pages = ids.pages.iter().map(|it| it.0);
    let others = ids.files.iter().map(|it| it.0);
    let people = ids.people.iter().map(|it| it.0);
    for id in pages.chain(others).chain(people) {
        assert!(before.contains(&id.to_string()));
        assert!(!after.contains(&id.to_string()), "{id} in {after}");
    }
    for word in ["thread", "comment", "user_id", "\"id\""] {
        assert!(!after.contains(word), "{word} in {after}");
    }
}

#[test]
fn who_is_mentioned_and_what_is_commented_on_is_a_name_and_plain_words() {
    let (ana, gone) = (UserId::generate(), UserId::generate());
    let name = DisplayName::try_from("Ana".to_owned()).unwrap();
    let known = Known::new(OWN, (&[], &[(ana, name)], &[]), Vec::new(), Embeds::On).unwrap();
    let mention = |user_id| Inline::Mention {
        id: Some(BlockId::generate()),
        user_id,
    };
    let thread_id = ThreadId::generate();
    let line = vec![
        mention(ana),
        mention(gone),
        Inline::Text {
            text: "words".to_owned(),
            marks: vec![Mark::Bold, Mark::Comment { thread_id }],
        },
    ];
    let line = serde_json::to_value(known.line(line)).unwrap();
    assert_eq!(
        line,
        json!([
            { "type": "mention", "person": 0 },
            { "type": "mention", "person": null },
            { "type": "text", "text": "words", "marks": [{ "type": "bold" }] },
        ])
    );
}

/// A line of `words` with each mark on its part of them, in the pieces that this makes.
fn marked(words: &str, marks: &[(Range<usize>, Mark)]) -> Vec<Inline> {
    let letters = words.char_indices().map(|(place, letter)| {
        let on = marks.iter().filter(|(part, _)| part.contains(&place));
        Inline::Text {
            text: letter.to_string(),
            marks: on.map(|(_, mark)| mark.clone()).collect(),
        }
    });
    letters.collect()
}

/// The page that is stored with these blocks.
fn stored_page(blocks: &[Block]) -> OctoEngine {
    let snapshot = seed_again(blocks).unwrap();
    let stored = Stored {
        snapshot: Some(snapshot.as_bytes()),
        log: Vec::new(),
    };
    OctoEngine::load(ClientId::random(), &stored, engine_config()).unwrap()
}

/// The blocks as they are read from a page that is stored with them.
fn stored_and_read(blocks: &[Block]) -> Vec<Block> {
    read(&stored_page(blocks).tree().unwrap())
}

/// The blocks as they are read from a page with these nodes, which a browser can write and no write through
/// blocks does.
fn read_nodes(nodes: Vec<Node>) -> Vec<Block> {
    let mut page = OctoEngine::create(ClientId::random(), engine_config()).unwrap();
    let edit = Edit::ReplaceAll { nodes };
    page.edit(page.revision(), &edit).unwrap();
    read(&page.tree().unwrap())
}

/// Invariant 12 of comments: what a visitor gets is the same with and without comments. The pieces of a line
/// would say where each comment begins and ends, and how many there are.
#[test]
fn a_visitor_gets_the_same_bytes_with_and_without_ten_comments_that_overlap() {
    let shown_page = PageId::generate();
    let known = Known::new(
        OWN,
        (&[shown(shown_page)], &[], &[]),
        Vec::new(),
        Embeds::On,
    )
    .unwrap();
    let link = |address: String| Mark::Link {
        href: LinkHref::parse(&address).unwrap(),
    };
    let words = "Flour, butter and two eggs, then sugar and a pinch of salt for the dough";
    let looks = vec![
        (7..30, Mark::Bold),
        // A visitor keeps the first two of these links, and loses the other two with the pieces that they make.
        (12..20, link("https://example.org/recipes".to_owned())),
        (20..28, link(format!("zettel:page/{}", shown_page.0))),
        (
            34..47,
            link(format!("zettel:page/{}", PageId::generate().0)),
        ),
        (47..60, link(format!("{OWN}/w/family"))),
    ];
    let threads = (0..10).map(|nth| {
        let thread_id = ThreadId::generate();
        (nth * 6..nth * 6 + 17, Mark::Comment { thread_id })
    });
    let commented: Vec<_> = looks.iter().cloned().chain(threads).collect();
    let page = |marks: &[(Range<usize>, Mark)]| {
        let mut text = marked(words, marks);
        text.push(Inline::Mention {
            id: None,
            user_id: UserId::generate(),
        });
        text.push(Inline::LineBreak);
        text.extend(marked("and an hour of rest", marks));
        let cell = TableCell {
            kind: CellKind::Data,
            columns: CellSpan::MIN,
            rows: CellSpan::MIN,
            text: marked(words, marks),
        };
        let table = BlockContent::Table {
            rows: vec![TableRow { cells: vec![cell] }],
        };
        let blocks = [BlockContent::Paragraph { text }, table];
        blocks.map(Block::new)
    };
    let visitor = |marks: &[(Range<usize>, Mark)]| {
        let stored = stored_and_read(&page(marks));
        let pieces = serde_json::to_string(&stored).unwrap();
        (pieces, for_visitors(stored, &known))
    };
    let (plain_pieces, plain) = visitor(&looks);
    let (commented_pieces, with_comments) = visitor(&commented);
    // The page itself is in more pieces with them, and has every thread.
    assert!(commented_pieces.matches("\"type\":\"comment\"").count() > 20);
    assert!(!plain_pieces.contains("comment"));
    // The mention has another person each time, and a visitor gets neither.
    let plain = serde_json::to_string(&plain).unwrap();
    assert_eq!(serde_json::to_string(&with_comments).unwrap(), plain);
    // A link that is left out leaves no seam either: after the bold words the rest is one piece.
    let rest = "\"text\":\"en sugar and a pinch of salt for the dough\"";
    assert!(plain.contains(rest), "{plain}");

    // A comment that ends between a carriage return and a line feed, which are one end of a line.
    let line = |runs: Vec<TextRun>| {
        let mut block = Element::new("textBlock");
        block.children = vec![Node::Text(runs)];
        let blocks = read_nodes(vec![block.into()]);
        serde_json::to_string(&for_visitors(blocks, &known)).unwrap()
    };
    let mark = comment_mark(ThreadId::generate());
    let commented = TextRun::new("one\r").with_mark(mark.name, mark.attributes);
    let plain = line(vec![TextRun::new("one\r\ntwo")]);
    assert_eq!(plain.matches("line_break").count(), 1, "{plain}");
    assert_eq!(line(vec![commented, TextRun::new("\ntwo")]), plain);
}

/// A small generator, so that a failure can be made again.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, most: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(most).unwrap()).unwrap()
    }

    /// A part of `length` letters, an empty one at times.
    fn part(&mut self, length: usize) -> Range<usize> {
        let start = self.below(length + 1);
        start..(start + self.below(length + 1)).min(length)
    }
}

/// Letters that stand for what no write through blocks leaves in a document: a carriage return, a line feed
/// and a NUL. [`with_line_ends`] puts those there.
const STAND_INS: [(char, &str); 3] = [('\u{e000}', "\r"), ('\u{e001}', "\n"), ('\u{e002}', "\0")];

fn with_line_ends(nodes: &mut [Node]) {
    for node in nodes {
        match node {
            Node::Element(element) => with_line_ends(&mut element.children),
            Node::Text(runs) => {
                for (letter, meant) in STAND_INS {
                    for run in runs.iter_mut() {
                        run.text = run.text.replace(letter, meant);
                    }
                }
            }
            Node::Foreign => {}
        }
    }
}

/// Looks of every kind, each on a part of the letters: links that a visitor keeps, and ones that are left out.
fn looks(random: &mut Random, length: usize, shown_page: PageId) -> Vec<Marked> {
    let link = |address: String| Mark::Link {
        href: LinkHref::parse(&address).unwrap(),
    };
    let all = [
        Mark::Bold,
        Mark::Italic,
        Mark::Underline,
        Mark::Strike,
        Mark::Code,
        Mark::Color {
            text: Some(BlockColor::Rose),
            background: None,
        },
        Mark::Color {
            text: None,
            background: Some(BlockColor::Blue),
        },
        link("https://example.org/recipes".to_owned()),
        link("https://example.org/other".to_owned()),
        link(format!("zettel:page/{}", shown_page.0)),
        link(format!("zettel:page/{}", PageId::generate().0)),
        link(format!("zettel:file/{}", FileId::generate().0)),
        link(format!("{OWN}/w/family/p/1")),
        link(format!("{OWN}/shared/abc")),
    ];
    let count = random.below(6);
    let look = |random: &mut Random| all[random.below(all.len())].clone();
    (0..count)
        .map(|_| (random.part(length), look(random)))
        .collect()
}

/// A mark on a part of the letters of a line.
type Marked = (Range<usize>, Mark);

/// The same line twice, without the threads and with them: a piece for each letter, and now and then
/// something between two letters that is no text.
fn two_lines(
    random: &mut Random,
    letters: &[char],
    (looks, threads): (&[Marked], &[Marked]),
    shown_page: PageId,
) -> [Vec<Inline>; 2] {
    let on = |marks: &[Marked], place: usize| {
        let there = marks.iter().filter(|(part, _)| part.contains(&place));
        there.map(|(_, mark)| mark.clone()).collect::<Vec<_>>()
    };
    let [mut plain, mut commented] = [Vec::new(), Vec::new()];
    for (place, letter) in letters.iter().enumerate() {
        let text = letter.to_string();
        let marks = on(looks, place);
        plain.push(Inline::Text {
            text: text.clone(),
            marks: marks.clone(),
        });
        let marks = marks.into_iter().chain(on(threads, place)).collect();
        commented.push(Inline::Text { text, marks });
        let between = match random.below(14) {
            0 => Inline::LineBreak,
            1 => Inline::Mention {
                id: None,
                user_id: UserId::generate(),
            },
            2 => Inline::PageLink {
                page_id: shown_page,
            },
            3 => Inline::PageLink {
                page_id: PageId::generate(),
            },
            _ => continue,
        };
        plain.push(between.clone());
        commented.push(between);
    }
    [plain, commented]
}

/// The line in each kind of block that has one.
fn in_every_block(text: &[Inline]) -> Vec<Block> {
    let text = || text.to_vec();
    let cell = |kind| TableCell {
        kind,
        columns: CellSpan::MIN,
        rows: CellSpan::MIN,
        text: text(),
    };
    let cells = vec![cell(CellKind::Header), cell(CellKind::Data)];
    let contents = vec![
        BlockContent::Paragraph { text: text() },
        BlockContent::Heading {
            level: HeadingLevel::Two,
            text: text(),
        },
        BlockContent::Bulleted { text: text() },
        BlockContent::Numbered {
            start: Some(3),
            text: text(),
        },
        BlockContent::Todo {
            state: TodoState::Done,
            text: text(),
        },
        BlockContent::Toggle { text: text() },
        BlockContent::Quote { text: text() },
        BlockContent::Callout {
            icon: None,
            color: BlockColor::Grey,
            text: text(),
        },
        BlockContent::Table {
            rows: vec![TableRow { cells }],
        },
    ];
    contents.into_iter().map(Block::new).collect()
}

/// Invariant 12 of comments again, for pages that nobody thought of: random letters, ends of lines in every
/// spelling among them, with random looks and up to 200 threads on random parts, in a block of any kind that
/// has a line.
#[test]
fn random_pages_are_the_same_bytes_for_a_visitor_with_and_without_comments() {
    let shown_page = PageId::generate();
    let known = Known::new(
        OWN,
        (&[shown(shown_page)], &[], &[]),
        Vec::new(),
        Embeds::On,
    )
    .unwrap();
    let alphabet: Vec<char> = "ab c  \u{e9}\u{1f525}\t-*_[]`".chars().collect();
    let alphabet: Vec<char> = alphabet
        .into_iter()
        .chain(STAND_INS.map(|(letter, _)| letter))
        .chain(STAND_INS.map(|(letter, _)| letter))
        .collect();
    let visitor = |text: &[Inline], kind: usize| {
        let block = in_every_block(text).swap_remove(kind);
        let mut nodes = stored_page(&[block]).tree().unwrap().children;
        with_line_ends(&mut nodes);
        let blocks = read_nodes(nodes);
        let has_comments = serde_json::to_string(&blocks)
            .unwrap()
            .contains("\"comment\"");
        let shown = for_visitors(blocks, &known);
        (has_comments, serde_json::to_string(&shown).unwrap())
    };
    let mut with_comments = 0;
    for seed in 1..=PAGES {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let length = 1 + random.below(40);
        let letters: Vec<char> = (0..length)
            .map(|_| alphabet[random.below(alphabet.len())])
            .collect();
        let looks = looks(&mut random, length, shown_page);
        let count = [0, 1, 2, 5, 30, 200][random.below(6)];
        let threads: Vec<_> = (0..count)
            .map(|_| {
                let thread_id = ThreadId::generate();
                (random.part(length), Mark::Comment { thread_id })
            })
            .collect();
        let [plain, commented] = two_lines(&mut random, &letters, (&looks, &threads), shown_page);
        let kind = random.below(KINDS);
        let (_, plain) = visitor(&plain, kind);
        let (has_comments, commented) = visitor(&commented, kind);
        with_comments += usize::from(has_comments);
        assert_eq!(commented, plain, "seed {seed}");
    }
    // Most of them had a comment to hide.
    assert!(
        with_comments > usize::try_from(PAGES).unwrap() / 2,
        "{with_comments}"
    );
    assert_eq!(in_every_block(&[]).len(), KINDS);
}

const PAGES: u64 = 500;
/// The kinds of block with a line: [`in_every_block`] has one of each.
const KINDS: usize = 9;

/// One address and whether it leads into the app of this server, for a server at `origin`.
#[derive(serde::Deserialize)]
struct InsideCase {
    address: String,
    inside: bool,
}

#[derive(serde::Deserialize)]
struct InsideCases {
    origin: String,
    cases: Vec<InsideCase>,
}

/// The page of a visitor refuses to draw such a link too, should one ever get there. Its rule is tested with the same
/// file (`web/src/features/visitor/leaving.test.tsx`), so the two cannot come apart without one of the tests failing.
#[test]
fn the_browser_knows_the_same_addresses_as_leading_inside() {
    let cases = include_str!("../../../../web/src/features/visitor/leads-inside.json");
    let InsideCases { origin, cases } = serde_json::from_str(cases).unwrap();
    assert_eq!(origin, OWN);
    let known = Known::new(OWN, (&[], &[], &[]), Vec::new(), Embeds::On).unwrap();
    assert!(cases.len() > 40, "{} cases", cases.len());
    let ours: Vec<_> = cases
        .iter()
        .map(|case| (case.address.as_str(), known.leads_inside(&case.address)))
        .collect();
    let theirs: Vec<_> = cases
        .iter()
        .map(|case| (case.address.as_str(), case.inside))
        .collect();
    assert_eq!(ours, theirs);
}
