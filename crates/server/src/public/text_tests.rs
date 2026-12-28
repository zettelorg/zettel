use std::ops::Range;

use serde_json::{Value, json};
use zettel_api::{BlockId, CellKind, CellSpan, FileKind, ThreadId};
use zettel_doc::blocks::{read, seed_again};
use zettel_doc::engine::{ClientId, DocEngine, OctoEngine, Stored};
use zettel_doc::schema::engine_config;
use zettel_test_support::fixtures::every_block;

use super::*;

const OWN: &str = "https://notes.example.org";

fn shown(page: PageId) -> PublicPageRef {
    PublicPageRef {
        page_id: page,
        title: "Shown".to_owned().try_into().unwrap(),
        icon: None,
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
    let known = Known::new(OWN, (&[shown(page)], &[], &[stored(file)])).unwrap();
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
    let known = Known::new(OWN, (&[], &[], &[])).unwrap();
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
    let known = Known::new(OWN, (&[], &[(ana, name)], &[])).unwrap();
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

/// The blocks as they are read from a page that is stored with them.
fn stored_and_read(blocks: &[Block]) -> Vec<Block> {
    let snapshot = seed_again(blocks).unwrap();
    let stored = Stored {
        snapshot: Some(snapshot.as_bytes()),
        log: Vec::new(),
    };
    let page = OctoEngine::load(ClientId::random(), &stored, engine_config()).unwrap();
    read(&page.tree().unwrap())
}

/// Invariant 12 of comments: what a visitor gets is the same with and without comments. The pieces of a line
/// would say where each comment begins and ends, and how many there are.
#[test]
fn a_visitor_gets_the_same_bytes_with_and_without_ten_comments_that_overlap() {
    let shown_page = PageId::generate();
    let known = Known::new(OWN, (&[shown(shown_page)], &[], &[])).unwrap();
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
}
