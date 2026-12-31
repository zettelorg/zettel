//! The order of a thread, and who is told of an answer, when the clock of the server is wrong.

use std::time::{Duration, SystemTime};

use anyhow::Result;
use zettel_db::Clock;

use super::{REPLY, kinds, mentioning, thread_for, told_of};
use crate::tree::support::Stage;
use zettel_api::PartOf;

/// What a clock says that is a day ahead.
fn tomorrow() -> SystemTime {
    SystemTime::now() + Duration::from_secs(86_400)
}

/// **Within a thread a later comment has the greater id**, whatever the clock of the server says. The member
/// asks and the guest answers while the clock is a day ahead. Then it is right, which is a day behind what
/// is stored, and the admin answers. That answer is the last of its thread, and tells the two who wrote
/// before it, and not whoever made the page, as if nobody had written.
#[tokio::test]
async fn an_answer_comes_after_what_was_written_while_the_clock_was_ahead() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let ahead = db.clone().with_clock(Clock::new(tomorrow));
    let new = thread_for("Who books?", &[])?;
    let thread = ahead.create_thread(&stage.member, page, &new).await?;
    let at = (page, thread.id);
    let plain = mentioning("I do.", &[])?;
    let first = ahead.add_comment(&stage.guest, at, &plain).await?.id;
    let second = ahead.add_comment(&stage.member, at, &plain).await?.id;
    assert!(thread.first.id < first && first < second);

    let answer = db.add_comment(&stage.admin, at, &plain).await?.id;
    assert!(second < answer);
    let told = kinds([(a.member.id, REPLY), (a.guest.id, REPLY)]);
    assert_eq!(told_of(&stage, answer).await?, told);
    let again = db.add_comment(&stage.admin, at, &plain).await?.id;
    assert!(answer < again);

    let shown = db.thread(&stage.admin, at, PartOf::default()).await?;
    let ids: Vec<_> = shown.items.iter().map(|said| said.id).collect();
    assert_eq!(ids, [thread.first.id, first, second, answer, again]);
    assert_eq!(shown.thread.first.id, thread.first.id);
    assert_eq!(shown.thread.last.map(|said| said.id), Some(again));
    stage.close().await
}
