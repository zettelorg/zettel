//! What somebody with a public link gets of previews: those that the settled text of the page shows as previews or as players,
//! with their pictures, and nothing of any other.

use std::collections::BTreeSet;

use zettel_api::{Block, BlockContent, Inline, Mark, PartOf};
use zettel_db::previews::StoredPreviews;
use zettel_test_support::fixtures::Bodies;

use super::*;
use crate::public::{is_no_page, publish, visitor};

const CARD: &str = "https://example.org/card";
const IN_A_LINE: &str = "https://example.org/in-a-line";
const PLAYER: &str = "https://example.org/player";
const WAITING: &str = "https://example.org/waiting";

/// The line of a link that says `words`.
fn line(words: &str, address: &str) -> Vec<Inline> {
    let href = LinkHref::parse(address).unwrap();
    vec![Inline::Text {
        text: words.to_owned(),
        marks: vec![Mark::Link { href }],
    }]
}

#[tokio::test]
async fn a_visitor_gets_what_the_text_shows_as_a_card_and_no_other() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.extended;
    let card = stage.fetched(page, CARD, "A card").await?;
    let in_a_line = stage.fetched(page, IN_A_LINE, "In a line").await?;
    let player = stage.fetched(page, PLAYER, "A player").await?;
    stage.ask(&stage.member, page, WAITING).await?;
    // The card has words of its own, in two pieces: it is found by its link, whatever its line says.
    let mut card_line = line("A card ", CARD);
    card_line.extend(line("of ours", CARD));
    if let Some(Inline::Text { marks, .. }) = card_line.last_mut() {
        marks.insert(0, Mark::Bold);
    }
    let text = [
        BlockContent::LinkPreview { text: card_line },
        BlockContent::LinkPreview {
            text: line(WAITING, WAITING),
        },
        BlockContent::Paragraph {
            text: line("there", IN_A_LINE),
        },
        BlockContent::Embed {
            text: line(PLAYER, PLAYER),
        },
    ]
    .map(Block::new);
    let bodies = Bodies::new(&stage.test_db, &stage.world.a).await?;
    bodies.write(page, &text).await?;
    let (_, secret) = publish(&stage.db, &stage.owner, page).await?;
    let visitor = visitor(&stage.db, &secret).await?.context("no link")?;

    // Of all the links of the text, those that are a card or a player and have been fetched.
    let links: BTreeSet<_> = [CARD, IN_A_LINE, PLAYER, WAITING].map(href).into();
    let found = stage.db.visited_previews(&visitor, page, &links).await?;
    assert_eq!(found, [card.clone(), player.clone()]);
    let none = BTreeSet::new();
    let nothing = stage.db.visited_previews(&visitor, page, &none);
    assert_eq!(nothing.await?, []);
    // By this page only, as the people of the workspace get it.
    let elsewhere = stage
        .db
        .visited_previews(&visitor, stage.pages.root, &links);
    assert_eq!(elsewhere.await?, []);

    // The picture of the card is given out, and no picture that the visitor's page does not draw.
    let picture = picture_of(&card);
    let file = stage.db.visited_file(&visitor, page, picture).await?;
    assert_eq!(
        (file.media.mime(), file.size),
        ("image/png", PICTURE.len() as u64)
    );
    stage
        .db
        .visited_file(&visitor, page, picture_of(&player))
        .await?;
    let refused = stage
        .db
        .visited_file(&visitor, page, picture_of(&in_a_line));
    assert!(is_no_page(refused.await));
    let refused = stage.db.visited_file(&visitor, stage.pages.root, picture);
    assert!(is_no_page(refused.await));

    // A server that shows no stored preview gives a visitor neither what was found nor its picture.
    let hidden = stage
        .db
        .clone()
        .with_stored_previews(StoredPreviews::Hidden);
    assert_eq!(hidden.visited_previews(&visitor, page, &links).await?, []);
    assert!(is_no_page(
        hidden.visited_file(&visitor, page, picture).await
    ));
    // Nor the people of the workspace, nor a program of theirs: the page has no previews then, and the picture is
    // no file of it. Nothing is removed for that: the server that shows them has all of them as before.
    let reader = stage
        .db
        .page_access(&stage.guest, page, AccessLevel::View)
        .await?;
    let stored = stage.db.page_previews(&reader, PartOf::default()).await?;
    assert_eq!(stored.items.len(), 4);
    let nothing = hidden.page_previews(&reader, PartOf::default()).await?;
    assert_eq!((nothing.items, nothing.next), (Vec::new(), None));
    assert!(is_no_page(hidden.file_on_page(&reader, picture).await));
    assert_eq!(
        stage.db.page_previews(&reader, PartOf::default()).await?,
        stored
    );
    assert_eq!(
        stage.db.file_on_page(&reader, picture).await?.size,
        file.size
    );

    // The card becomes a line again: the people of the workspace still have its preview, a visitor has not.
    let line = "UPDATE page_projection SET blocks = '[]'::jsonb WHERE page_id = $1::uuid";
    stage.test_db.run(line, &[&page.0.to_string()]).await?;
    assert_eq!(stage.db.visited_previews(&visitor, page, &links).await?, []);
    let refused = stage.db.visited_file(&visitor, page, picture);
    assert!(is_no_page(refused.await));
    assert_eq!(
        stage.db.file_on_page(&reader, picture).await?.size,
        file.size
    );
    stage.close().await
}
