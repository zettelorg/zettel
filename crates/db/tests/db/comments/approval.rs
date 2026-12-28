//! What a person reads before a program changes comments, as facts.

use std::sync::Arc;

use anyhow::{Context as _, Result};
use zettel_api::ThreadState;
use zettel_db::approval::{CommentDeed, Deed, NewComment, Readers, Whose};
use zettel_db::{Refusal, Scope};

use super::{body, commented, new};
use crate::approver::Always;
use crate::tenancy::tenant_rows;
use crate::tree::support::refusal;

fn asking(who: &Scope) -> (Scope, Arc<Always>) {
    let approver = Always::new(false);
    (who.clone().asking(approver.clone()), approver)
}

/// What the last change was said to do, with the titles down to the page.
fn deed(approver: &Always) -> Result<(Vec<String>, CommentDeed, Readers)> {
    let asked = approver.asked().pop().context("nobody was asked")?;
    let Deed::Comments { on, what, readers } = asked else {
        anyhow::bail!("{asked:?}");
    };
    let titles = on.titles.iter();
    let titles = titles.map(|title| title.name.as_str().to_owned());
    Ok((titles.collect(), what, readers))
}

/// Somebody who does not agree is asked about each change, and nothing has happened then.
#[tokio::test]
async fn every_change_of_comments_says_what_it_does() -> Result<()> {
    let (stage, comments) = commented().await?;
    let (db, page) = (&stage.db, stage.pages.extended);
    let before = tenant_rows(&stage.test_db, stage.world.a.id).await?;
    let (owner, by_owner) = asking(&stage.owner);
    let (member, by_member) = asking(&stage.member);
    let not = Some(Refusal::NOT_APPROVED);
    let at = (page, comments.open);
    // Everybody but the guests may edit what is in the space, and the guest was let at this page.
    let on = (
        vec!["Plan".to_owned(), "Notes for Gus".to_owned()],
        Readers {
            people: 5,
            guests: 1,
            is_public: false,
        },
    );
    let said = |what| (on.0.clone(), what, on.1);
    let words = body("And the keys?")?;

    let made = db
        .create_thread(&member, page, &new("And the keys?")?)
        .await;
    assert_eq!(refusal(made), not);
    // The owner made the page and is told of a thread on it, and the guest wrote in the thread that is answered.
    let (new, told) = (NewComment::Thread, 1);
    assert_eq!(deed(&by_member)?, said(CommentDeed::Write { new, told }));

    assert_eq!(refusal(db.add_comment(&member, at, &words).await), not);
    let new = NewComment::Answer;
    assert_eq!(deed(&by_member)?, said(CommentDeed::Write { new, told }));

    let question = (page, comments.open, comments.question);
    let changed = db.change_comment(&member, question, &words).await;
    assert_eq!(refusal(changed), not);
    assert_eq!(deed(&by_member)?, said(CommentDeed::Change { told: 0 }));

    for (thread, to) in [
        (comments.open, ThreadState::Resolved),
        (comments.resolved, ThreadState::Open),
    ] {
        let set = db.set_thread_state(&member, (page, thread), to).await;
        assert_eq!(refusal(set), not);
        assert_eq!(deed(&by_member)?, said(CommentDeed::SetThread(to)));
    }

    assert_eq!(refusal(db.delete_comment(&member, question).await), not);
    let own = CommentDeed::DeleteComment(Whose::Own);
    assert_eq!(deed(&by_member)?, said(own));
    assert_eq!(refusal(db.delete_comment(&owner, question).await), not);
    // Whose it is, and not who that is.
    let another = CommentDeed::DeleteComment(Whose::Another);
    assert_eq!(deed(&by_owner)?, said(another));

    assert_eq!(refusal(db.delete_thread(&owner, at).await), not);
    let thread = CommentDeed::DeleteThread { comments: 2 };
    assert_eq!(deed(&by_owner)?, said(thread));

    // What changes nothing needs nobody to agree.
    let same = db.set_thread_state(&member, at, ThreadState::Open).await?;
    assert_eq!(same.id, comments.open);
    assert_eq!(by_member.asked().len(), 6);
    let after = tenant_rows(&stage.test_db, stage.world.a.id).await?;
    assert_eq!(after, before);
    stage.close().await
}
