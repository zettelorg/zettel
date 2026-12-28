use serde_json::{Value, json};
use zettel_api::{BlockId, FileKind, ThreadId};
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
    let thread_id = ThreadId::try_from("t1".to_owned()).unwrap();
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
    let known = Known::new(OWN, (&[], &[], &[])).unwrap();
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
