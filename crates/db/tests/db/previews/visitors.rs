//! What somebody with a public link gets of previews: those that the settled text of the page shows as previews,
//! with their pictures, and nothing of any other.

use std::collections::BTreeSet;

use zettel_api::{Block, BlockContent, Inline, Mark};
use zettel_test_support::fixtures::Bodies;

use super::*;
use crate::public::{is_no_page, publish, visitor};

const CARD: &str = "https://example.org/card";
const IN_A_LINE: &str = "https://example.org/in-a-line";
const PLAYER: &str = "https://example.org/player";
const WAITING: &str = "https://example.org/waiting";

fn shown_as(content: BlockContent) -> Block {
    Block::new(content)
}

#[tokio::test]
async fn a_visitor_gets_what_the_text_shows_as_a_preview_and_no_other() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.extended;
    let card = stage.fetched(page, CARD, "A card").await?;
    let in_a_line = stage.fetched(page, IN_A_LINE, "In a line").await?;
    let player = stage.fetched(page, PLAYER, "A player").await?;
    stage.ask(&stage.member, page, WAITING).await?;
    let word = Inline::Text {
        text: "there".to_owned(),
        marks: vec![Mark::Link {
            href: LinkHref::parse(IN_A_LINE).unwrap(),
        }],
    };
    let text = [
        shown_as(BlockContent::LinkPreview { href: href(CARD) }),
        shown_as(BlockContent::LinkPreview {
            href: href(WAITING),
        }),
        shown_as(BlockContent::Paragraph { text: vec![word] }),
        shown_as(BlockContent::Embed { href: href(PLAYER) }),
    ];
    let bodies = Bodies::new(&stage.test_db, &stage.world.a).await?;
    bodies.write(page, &text).await?;
    let (_, secret) = publish(&stage.db, &stage.owner, page).await?;
    let visitor = visitor(&stage.db, &secret).await?.context("no link")?;

    // Of all the links of the text, the one that is a card and has been fetched.
    let links: BTreeSet<_> = [CARD, IN_A_LINE, PLAYER, WAITING].map(href).into();
    let found = stage.db.visited_previews(&visitor, page, &links).await?;
    assert_eq!(found, std::slice::from_ref(&card));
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
    for other in [&in_a_line, &player] {
        let refused = stage.db.visited_file(&visitor, page, picture_of(other));
        assert!(is_no_page(refused.await));
    }
    let refused = stage.db.visited_file(&visitor, stage.pages.root, picture);
    assert!(is_no_page(refused.await));

    // The card becomes a line again: the people of the workspace still have its preview, a visitor has not.
    let line = "UPDATE page_projection SET blocks = '[]'::jsonb WHERE page_id = $1::uuid";
    stage.test_db.run(line, &[&page.0.to_string()]).await?;
    assert_eq!(stage.db.visited_previews(&visitor, page, &links).await?, []);
    let refused = stage.db.visited_file(&visitor, page, picture);
    assert!(is_no_page(refused.await));
    let reader = stage
        .db
        .page_access(&stage.guest, page, AccessLevel::View)
        .await?;
    assert_eq!(
        stage.db.file_on_page(&reader, picture).await?.size,
        file.size
    );
    stage.close().await
}
