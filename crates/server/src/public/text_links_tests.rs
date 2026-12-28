//! A link that a page shows as a preview or as a player, for a visitor.

use serde_json::{Value, json};
use zettel_api::{FileId, LinkPreviewId, LinkPreviewState, PreviewHost, PreviewTitle};

use super::*;

const OWN: &str = "https://notes.example.org";
const TRIP: &str = "https://example.org/trip";

fn web(address: &str) -> WebLink {
    WebLink::try_from(address.to_owned()).unwrap()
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
    let known = Known::new(OWN, (&[], &[], &[]), previews).unwrap();
    let card = for_a_visitor(&known, BlockContent::LinkPreview { href: web(TRIP) });
    let found = json!({
        "title": "A trip", "description": null, "host": "www.example.org", "picture": picture,
    });
    assert_eq!(
        card,
        json!({ "type": "link_preview", "href": TRIP, "shown": found })
    );
    assert!(!card.to_string().contains(&id.0.to_string()));
    // Where nothing was found, or nobody has asked, there is the link.
    for href in [failed, "https://example.org/never-asked"] {
        let content = BlockContent::LinkPreview { href: web(href) };
        assert_eq!(
            for_a_visitor(&known, content),
            json!({ "type": "link_preview", "href": href, "shown": null })
        );
    }
}

#[test]
fn a_player_is_its_link_whatever_was_found() {
    let previews = vec![preview(TRIP, Some(("A trip", FileId::generate())))];
    let known = Known::new(OWN, (&[], &[], &[]), previews).unwrap();
    assert_eq!(
        for_a_visitor(&known, BlockContent::Embed { href: web(TRIP) }),
        json!({ "type": "embed", "href": TRIP })
    );
}

/// As a link in a line that leads there: it could say what a workspace is called.
#[test]
fn an_address_inside_this_server_is_text_and_no_link() {
    let inside = format!("{OWN}/w/family/p/plans");
    let previews = vec![preview(&inside, Some(("Family", FileId::generate())))];
    let known = Known::new(OWN, (&[], &[], &[]), previews).unwrap();
    let line = json!({
        "type": "paragraph",
        "text": [{ "type": "text", "text": inside, "marks": [] }],
    });
    for content in [
        BlockContent::LinkPreview { href: web(&inside) },
        BlockContent::Embed { href: web(&inside) },
    ] {
        assert_eq!(for_a_visitor(&known, content), line);
    }
    // A public link of this server is an address like any other.
    let shared = format!("{OWN}/shared/abc");
    assert_eq!(
        for_a_visitor(&known, BlockContent::Embed { href: web(&shared) }),
        json!({ "type": "embed", "href": shared })
    );
}
