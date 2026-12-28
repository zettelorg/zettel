use zettel_api::{Block, BlockContent, CommentNames, Inline, LinkHref, Mark, PageId, UserId};
use zettel_doc::blocks::links;

use super::*;

fn text(text: &str, marks: Vec<Mark>) -> Inline {
    Inline::Text {
        text: text.to_owned(),
        marks,
    }
}

fn link_to(page: PageId) -> Result<Mark, Box<dyn std::error::Error>> {
    let href = LinkHref::try_from(format!("zettel:page/{}", page.0))?;
    Ok(Mark::Link { href })
}

/// What a comment names is counted where its body is read, and what a page names where its text is stored.
/// The two are the same rule about a line, and this holds them together.
#[test]
fn a_comment_names_what_the_same_line_names_on_a_page() -> Result<(), Box<dyn std::error::Error>> {
    let (ana, ben) = (UserId::generate(), UserId::generate());
    let (plan, budget) = (PageId::generate(), PageId::generate());
    let mention = |user_id| Inline::Mention { id: None, user_id };
    let line = vec![
        text("Ask ", vec![Mark::Bold]),
        mention(ana),
        Inline::LineBreak,
        mention(ben),
        mention(ana),
        Inline::PageLink { page_id: plan },
        text("the budget", vec![link_to(budget)?]),
        text("the plan", vec![link_to(plan)?, Mark::Italic]),
        text(
            "elsewhere",
            vec![Mark::Link {
                href: LinkHref::try_from("https://example.org/".to_owned())?,
            }],
        ),
    ];
    let body = CommentBody::try_from(line.clone())?;
    let CommentNames { people, pages } = body.named();
    let on_a_page = links(&[Block::new(BlockContent::Paragraph { text: line })]);
    assert_eq!((&people, &pages), (&on_a_page.people, &on_a_page.pages));
    assert_eq!((people.len(), pages.len()), (2, 2));
    Ok(())
}

/// Whatever pieces somebody sends, the same words are stored in the same way, and read as they were stored.
#[test]
fn a_body_is_stored_in_its_one_form() -> Result<(), Box<dyn std::error::Error>> {
    let bold = || vec![Mark::Italic, Mark::Bold];
    let pieces = vec![
        text("Bring ", bold()),
        text("boots", vec![Mark::Bold, Mark::Italic]),
        text(".", Vec::new()),
    ];
    let (stored, json) = to_store(&CommentBody::try_from(pieces)?)?;
    let [
        Inline::Text { text: joined, .. },
        Inline::Text { text: rest, .. },
    ] = stored.as_slice()
    else {
        return Err(format!("{stored:?}").into());
    };
    assert_eq!((joined.as_str(), rest.as_str()), ("Bring boots", "."));
    assert_eq!(read_body(&json)?, stored);
    let (again, same) = to_store(&stored)?;
    assert_eq!((again, same), (stored, json));
    Ok(())
}

#[test]
fn a_count_has_room_below_its_limit_only() {
    let full = Refusal::new(ApiErrorCode::Conflict, "full");
    assert!(room(0, 2, full).is_ok());
    assert!(room(1, 2, full).is_ok());
    for count in [2, 3, i64::MAX, -1] {
        assert!(room(count, 2, full).is_err(), "{count}");
    }
}
