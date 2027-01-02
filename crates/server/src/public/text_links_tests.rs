//! A link that a page shows as a preview or as a player, for a visitor.

use serde_json::{Value, json};
use zettel_api::{FileId, LinkPreviewId, LinkPreviewState, PreviewHost, PreviewTitle};
use zettel_doc::blocks::ShownAs;

use super::*;

const OWN: &str = "https://notes.example.org";
const TRIP: &str = "https://example.org/trip";

const WORDS: &str = "Our plan for June";

fn web(address: &str) -> WebLink {
    WebLink::try_from(address.to_owned()).unwrap()
}

/// The line of a link that says `words`, as a block shows it that shows the link as something else.
fn shown(shown: ShownAs, words: &str, address: &str) -> BlockContent {
    let link = Mark::Link {
        href: LinkHref::parse(address).unwrap(),
    };
    let content = shown.around(vec![Inline::Text {
        text: words.to_owned(),
        marks: vec![link],
    }]);
    assert!(OneLink::shown(&content).is_some(), "{content:?}");
    content
}

/// The same line as a visitor gets it where nothing is shown of its link: the words, and where they lead.
fn line(words: &str, address: Option<&str>) -> Value {
    let marks: Vec<Value> = address
        .into_iter()
        .map(|address| json!({ "type": "link", "href": address }))
        .collect();
    json!({
        "type": "paragraph",
        "text": [{ "type": "text", "text": words, "marks": marks }],
    })
}

/// What the server has of a link: `found` is the title and the picture of what was behind it.
fn preview(address: &str, found: Option<(&str, FileId)>) -> LinkPreview {
    let shown = found.map(|(title, picture)| LinkPreviewContent {
        title: PreviewTitle::of(title),
        description: None,
        host: PreviewHost::of("www.example.org").unwrap(),
        picture: Some(picture),
        fetched_at: time::OffsetDateTime::UNIX_EPOCH.into(),
    });
    LinkPreview {
        id: LinkPreviewId::generate(),
        href: web(address),
        state: match shown {
            Some(_) => LinkPreviewState::Ready,
            None => LinkPreviewState::Failed,
        },
        shown,
    }
}

fn for_a_visitor(known: &Known<'_>, content: BlockContent) -> Value {
    let blocks = for_visitors(vec![Block::new(content)], known);
    serde_json::to_value(&blocks[0].content).unwrap()
}

#[test]
fn a_preview_is_what_was_found_and_never_when_or_by_which_row() {
    let picture = FileId::generate();
    let failed = "https://example.org/failed";
    let previews = vec![
        preview(TRIP, Some(("A trip", picture))),
        preview(failed, None),
    ];
    let id = previews[0].id;
    let known = Known::new(OWN, (&[], &[], &[]), previews, Embeds::On).unwrap();
    let card = for_a_visitor(&known, shown(ShownAs::Preview, WORDS, TRIP));
    let found = json!({
        "title": "A trip", "description": null, "host": "www.example.org", "picture": picture,
    });
    assert_eq!(
        card,
        json!({ "type": "link_preview", "href": TRIP, "shown": found })
    );
    assert!(!card.to_string().contains(&id.0.to_string()));
    // Where nothing was found, or nobody has asked, there is the line with its words.
    for href in [failed, "https://example.org/never-asked"] {
        let content = shown(ShownAs::Preview, WORDS, href);
        assert_eq!(for_a_visitor(&known, content), line(WORDS, Some(href)));
    }
}

/// A server that shows no previews gives none to what makes the text, whatever is stored.
#[test]
fn without_anything_to_show_a_preview_is_its_line() {
    let known = Known::new(OWN, (&[], &[], &[]), Vec::new(), Embeds::On).unwrap();
    let content = shown(ShownAs::Preview, WORDS, TRIP);
    assert_eq!(for_a_visitor(&known, content), line(WORDS, Some(TRIP)));
}

const VIDEO: &str = "https://vimeo.com/76979871";

/// The link, and the picture that this server has. What is behind it a visitor's browser asks for, and only if they want it.
#[test]
fn a_player_is_its_link_and_a_picture_where_the_server_shows_players() {
    let picture = FileId::generate();
    let previews = || vec![preview(VIDEO, Some(("A film", picture)))];
    let known = |previews, embeds| Known::new(OWN, (&[], &[], &[]), previews, embeds).unwrap();
    let content = || shown(ShownAs::Embed, WORDS, VIDEO);
    let card =
        |picture: Option<FileId>| json!({ "type": "embed", "href": VIDEO, "picture": picture });
    let on = known(previews(), Embeds::On);
    assert_eq!(for_a_visitor(&on, content()), card(Some(picture)));
    let nothing_found = known(Vec::new(), Embeds::On);
    assert_eq!(for_a_visitor(&nothing_found, content()), card(None));
    // A link that no site is known for, and a server that shows none: the line with its words.
    let other = shown(ShownAs::Embed, WORDS, TRIP);
    assert_eq!(for_a_visitor(&on, other), line(WORDS, Some(TRIP)));
    let off = known(previews(), Embeds::Off);
    assert_eq!(for_a_visitor(&off, content()), line(WORDS, Some(VIDEO)));
}

/// As a link in a line that leads there: it could say what a workspace is called.
#[test]
fn an_address_inside_this_server_is_text_and_no_link() {
    let inside = format!("{OWN}/w/family/p/plans");
    let previews = vec![preview(&inside, Some(("Family", FileId::generate())))];
    let known = Known::new(OWN, (&[], &[], &[]), previews, Embeds::On).unwrap();
    for as_what in ShownAs::ALL {
        let content = shown(as_what, WORDS, &inside);
        assert_eq!(for_a_visitor(&known, content), line(WORDS, None));
    }
    // A public link of this server is an address like any other.
    let shared = format!("{OWN}/shared/abc");
    let content = shown(ShownAs::Embed, WORDS, &shared);
    assert_eq!(for_a_visitor(&known, content), line(WORDS, Some(&shared)));
}

/// A comment on some of the words changes nothing of what a visitor gets: not the card, and not where
/// the comment begins and ends.
#[test]
fn a_comment_on_the_words_of_the_link_leaves_no_trace() {
    let link = Mark::Link {
        href: LinkHref::parse(TRIP).unwrap(),
    };
    let comment = Mark::Comment {
        thread_id: zettel_api::ThreadId::generate(),
    };
    let piece = |text: &str, marks: Vec<Mark>| Inline::Text {
        text: text.to_owned(),
        marks,
    };
    let (before, after) = WORDS.split_at(4);
    let commented = vec![
        piece(before, vec![link.clone()]),
        piece(after, vec![link, comment]),
    ];
    let found = vec![preview(TRIP, Some(("A trip", FileId::generate())))];
    for previews in [found, Vec::new()] {
        let known = Known::new(OWN, (&[], &[], &[]), previews, Embeds::On).unwrap();
        for as_what in ShownAs::ALL {
            let content = as_what.around(commented.clone());
            assert!(OneLink::shown(&content).is_some(), "{content:?}");
            let plain = for_a_visitor(&known, shown(as_what, WORDS, TRIP));
            assert_eq!(for_a_visitor(&known, content), plain);
        }
    }
}
