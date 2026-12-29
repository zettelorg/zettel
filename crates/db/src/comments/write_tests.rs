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
    let stored = CommentBody::try_from(pieces)?;
    let [
        Inline::Text { text: joined, .. },
        Inline::Text { text: rest, .. },
    ] = stored.as_slice()
    else {
        return Err(format!("{stored:?}").into());
    };
    assert_eq!((joined.as_str(), rest.as_str()), ("Bring boots", "."));
    let json = to_store(&stored)?;
    assert_eq!(read_body(&json), Some(stored));
    Ok(())
}

/// A count has room below its limit only, and whoever is refused is told the limit as it is, not as somebody
/// wrote it down once more.
#[test]
fn a_count_has_room_below_its_limit_only() {
    let full = &TOO_MANY_THREADS;
    assert!(room(0, 2, full).is_ok());
    assert!(room(1, 2, full).is_ok());
    for count in [2, 3, i64::MAX, -1] {
        assert!(room(count, 2, full).is_err(), "{count}");
    }
    let Err(DbError::Refused(refusal)) = room(2, 2, full) else {
        panic!("no refusal");
    };
    assert_eq!(refusal.code, ApiErrorCode::Conflict);
    let limit = WIRE_LIMITS.page_threads.to_string();
    assert!(refusal.message.contains(&limit), "{}", refusal.message);
    let limit = WIRE_LIMITS.thread_comments.to_string();
    assert!(TOO_MANY_COMMENTS.contains(&limit));
}
