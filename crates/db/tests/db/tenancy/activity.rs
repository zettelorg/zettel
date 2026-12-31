//! What is written down about programs, below what a client sees of it.

use std::slice;

use anyhow::{Context as _, Result};
use uuid::Uuid;
use zettel_api::{
    ApiErrorCode, NewTag, PageId, PartOf, SeveralPages, TagName, TokenActivityId, TokenScope,
};
use zettel_db::NewReads;
use zettel_test_support::{Seen, until_seen};

use crate::support::{refused_as, scope, token_scope, world};

const LINES: &str = "SELECT via || ' ' || operation || ' ' || coalesce(outcome, 'open')
                       FROM token_activity ORDER BY id";

/// The line of something that nobody has tried before.
fn new_line() -> TokenActivityId {
    TokenActivityId::generate()
}

#[tokio::test]
async fn a_token_that_has_ended_begins_nothing() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let program = token_scope(&test_db, &db, a, &a.member, TokenScope::Write).await?;
    let begun = db
        .begin_activity(program.clone(), new_line(), "create_page", None)
        .await?;
    assert!(begun.activity().is_some());
    test_db.run("DELETE FROM api_tokens", &[]).await?;
    let late = db
        .begin_activity(program, new_line(), "trash_page", None)
        .await;
    assert_eq!(refused_as(late), Some(ApiErrorCode::Unauthenticated));

    let person = scope(&db, &a.member, a.id).await?;
    let person = db
        .begin_activity(person, new_line(), "create_page", None)
        .await?;
    assert!(person.activity().is_none(), "nobody's program");
    // The line about what it began is still there, though the token is not.
    let lines = test_db.texts(LINES, &[]).await?;
    assert_eq!(lines, [Some("rest create_page open".to_owned())]);
    test_db.close().await
}

/// What became of a change is stored with it, and once: what the answer says later changes no line that has said it.
/// Every other line gets it.
/// `xmin` names the transaction that wrote a row last.
#[tokio::test]
async fn a_line_that_says_what_became_of_a_change_is_not_written_again() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let program = token_scope(&test_db, &db, a, &a.member, TokenScope::Write).await?;
    let begin = async || {
        let begun = db.begin_activity(program.clone(), new_line(), "create_tag", None);
        begun.await
    };
    let told_done = begin().await?;
    let told_refused = begin().await?;
    let never_made = begin().await?;
    for (scope, name) in [(&told_done, "One"), (&told_refused, "Two")] {
        let new = NewTag {
            name: TagName::try_from(name.to_owned())?,
            color: None,
        };
        db.create_tag(scope, &new).await?;
    }
    const WRITTEN: &str = "SELECT outcome || ' ' || xmin FROM token_activity ORDER BY id";
    let before = test_db.texts(WRITTEN, &[]).await?;

    // Through a handle of its own, which has written all that it writes after an answer when it is closed.
    let other = zettel_db::connect_to_change(&test_db.url()).await?;
    let conflict = Err(ApiErrorCode::Conflict);
    for (scope, outcome) in [
        (&told_done, Ok(())),
        (&told_refused, conflict),
        (&never_made, conflict),
    ] {
        other.end_activity(scope.activity().context("no line")?, outcome);
    }
    other.close().await;
    let after = test_db.texts(WRITTEN, &[]).await?;
    assert_eq!(before[..2], after[..2]);
    let lines = test_db.texts(LINES, &[]).await?;
    let line = |outcome: &str| Some(format!("rest create_tag {outcome}"));
    let [done, conflict] = ["done", "conflict"].map(line);
    assert_eq!(lines, [done.clone(), done, conflict]);
    // Whoever made the token sees all of them.
    let member = scope(&db, &a.member, a.id).await?;
    assert_eq!(
        db.token_activity(&member, PartOf::default())
            .await?
            .items
            .len(),
        3
    );
    test_db.close().await
}

/// What is written after the answers comes in no order. So it must not matter that a try which failed is noted after the
/// one that made the change, or that the last one hears that it was made before.
#[tokio::test]
async fn the_tries_of_one_call_are_one_line_which_says_that_it_was_made() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let program = token_scope(&test_db, &db, a, &a.member, TokenScope::Write).await?;
    let try_it = async |line, operation: &'static str| {
        let begun = db.begin_activity(program.clone(), line, operation, None);
        let begun = begun.await?;
        let line = begun.activity().context("no line")?;
        anyhow::Ok((begun, line))
    };
    let lines = async |handle: zettel_db::Db| {
        // It has written all that it writes after an answer when it is closed.
        handle.close().await;
        test_db.texts(LINES, &[]).await
    };
    let another = async || zettel_db::connect_to_change(&test_db.url()).await;

    let tag = new_line();
    let (_, first) = try_it(tag, "create_tag").await?;
    let (second, same) = try_it(tag, "create_tag").await?;
    assert_eq!(first, same);
    let after = another().await?;
    after.end_activity(first, Err(ApiErrorCode::Unavailable));
    let unavailable = "rest create_tag unavailable".to_owned();
    assert_eq!(lines(after).await?, [Some(unavailable)]);
    let name = "Soup".to_owned().try_into()?;
    let soup = NewTag { name, color: None };
    db.create_tag(&second, &soup).await?;
    let done = Some("rest create_tag done".to_owned());
    let after = another().await?;
    after.end_activity(first, Err(ApiErrorCode::Unavailable));
    after.forget_activity(same);
    assert_eq!(lines(after).await?, slice::from_ref(&done));

    // Another call, which hears that this one has made it, was nothing.
    let (_, other) = try_it(new_line(), "create_tag").await?;
    let after = another().await?;
    after.end_activity(other, Err(ApiErrorCode::Unavailable));
    after.close().await;
    let after = another().await?;
    after.forget_activity(other);
    assert_eq!(lines(after).await?, [done]);

    // Nobody goes on with the line of a token that has ended.
    test_db.run("DELETE FROM api_tokens", &[]).await?;
    let late = db.begin_activity(program.clone(), tag, "create_tag", None);
    let late = refused_as(late.await);
    assert_eq!(late, Some(ApiErrorCode::Unauthenticated));
    test_db.close().await
}

/// A change of several pages says what it is about before it begins. So a line that stays open says it as well, and
/// another try of the same call neither changes that nor makes a line that is done another one.
#[tokio::test]
async fn an_open_line_says_which_pages_it_is_about() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let program = token_scope(&test_db, &db, a, &a.member, TokenScope::Write).await?;
    let about: &str = "SELECT coalesce(outcome, 'open') || ' ' || coalesce(subject_id::text, 'none') || ' '
                              || coalesce(page_count::text, 'none') FROM token_activity ORDER BY id";
    let [soup, stew] = [1, 2].map(|it| PageId(Uuid::from_u128(it)));
    let one = SeveralPages::try_from(vec![soup, soup])?;
    let two = SeveralPages::try_from(vec![soup, stew])?;
    let (first, second) = (new_line(), new_line());
    for (line, pages) in [(first, &one), (second, &two)] {
        let begun = db.begin_activity(program.clone(), line, "trash_pages", None);
        db.name_activity(&begun.await?, pages).await?;
    }
    let of_one = format!("{} none", soup.0);
    let lines = test_db.texts(about, &[]).await?;
    let open = [format!("open {of_one}"), "open none 2".to_owned()];
    assert_eq!(lines, open.map(Some));

    test_db
        .run("UPDATE token_activity SET outcome = 'done'", &[])
        .await?;
    for (line, pages) in [(first, &two), (second, &one)] {
        let again = db.begin_activity(program.clone(), line, "trash_pages", None);
        db.name_activity(&again.await?, pages).await?;
    }
    let lines = test_db.texts(about, &[]).await?;
    let done = [format!("done {of_one}"), "done none 2".to_owned()];
    assert_eq!(lines, done.map(Some));

    // Somebody at a browser has no line.
    let person = scope(&db, &a.member, a.id).await?;
    db.name_activity(&person, &one).await?;
    assert_eq!(test_db.texts(about, &[]).await?.len(), 2);
    test_db.close().await
}

/// A program that tries the same thing again and again adds to a number, and fills nothing.
#[tokio::test]
async fn refusals_that_are_alike_are_one_line_that_counts_them() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let program = token_scope(&test_db, &db, a, &a.member, TokenScope::Read).await?;
    let (soup, stew) = (Uuid::from_u128(1), Uuid::from_u128(2));
    let forbidden = ApiErrorCode::Forbidden;
    const COUNTED: &str =
        "SELECT operation || ' ' || outcome || ' ' || attempts || ' ' || coalesce(subject_id::text, 'several')
           FROM token_activity ORDER BY operation, outcome";
    let counted = async |lines: usize, attempts: i64| -> Result<Vec<Option<String>>> {
        let total = "SELECT sum(attempts)::text FROM token_activity";
        until_seen("the attempts are counted", async || {
            // First the sum: once it is right, no more is counted, and the lines stay as they are.
            let sum = test_db.texts(total, &[]).await?;
            let found = test_db.texts(COUNTED, &[]).await?;
            Ok(
                if found.len() == lines && sum == [Some(attempts.to_string())] {
                    Seen::Yes(found)
                } else {
                    Seen::NotYet(format!(
                        "{sum:?} in {found:?}, and not {attempts} in {lines} lines"
                    ))
                },
            )
        })
        .await
    };

    for _ in 0..3 {
        db.count_refusal(&program, "change_page", Some(soup), forbidden);
    }
    let one = format!("change_page forbidden 3 {soup}");
    assert_eq!(counted(1, 3).await?, [Some(one)]);

    // About another page: the line cannot name one any more. Another operation or reason is another line.
    db.count_refusal(&program, "change_page", Some(stew), forbidden);
    db.count_refusal(&program, "change_page", Some(soup), forbidden);
    db.count_refusal(&program, "trash_page", Some(soup), forbidden);
    db.count_refusal(
        &program,
        "trash_page",
        Some(soup),
        ApiErrorCode::RateLimited,
    );
    assert_eq!(
        counted(3, 7).await?,
        [
            Some("change_page forbidden 5 several".to_owned()),
            Some(format!("trash_page forbidden 1 {soup}")),
            Some(format!("trash_page rate_limited 1 {soup}")),
        ]
    );

    // In the next hour it is a new line. A change that was begun is never counted into one.
    test_db
        .run(
            "UPDATE token_activity SET refused_in = refused_in - interval '1 hour'",
            &[],
        )
        .await?;
    db.count_refusal(&program, "change_page", Some(soup), forbidden);
    let begun = db
        .begin_activity(program.clone(), new_line(), "change_page", Some(soup))
        .await?;
    db.end_activity(begun.activity().context("no line")?, Err(forbidden));
    counted(5, 9).await?;

    // Nobody's program has no line, and neither has a token that is gone.
    let person = scope(&db, &a.member, a.id).await?;
    db.count_refusal(&person, "change_page", Some(soup), forbidden);
    db.count_refusal(&program, "change_page", Some(soup), forbidden);
    counted(5, 10).await?;
    test_db.run("DELETE FROM api_tokens", &[]).await?;
    // Through a handle of its own, which has written all that it writes after an answer when it is closed.
    let other = zettel_db::connect_to_change(&test_db.url()).await?;
    other.count_refusal(&program, "delete_page", Some(soup), forbidden);
    other.count_refusal(&program, "change_page", Some(soup), forbidden);
    other.close().await;
    counted(5, 10).await?;

    // The owner reads the number with the line.
    let listed = db.token_activity(&person, PartOf::default()).await?.items;
    let attempts: Vec<u32> = listed.iter().map(|line| line.attempts).collect();
    assert_eq!(attempts.iter().sum::<u32>(), 10);
    assert_eq!(
        listed.iter().filter(|line| line.subject.is_none()).count(),
        1
    );
    test_db.close().await
}

/// A total that no number can hold must not lose what was counted before.
#[tokio::test]
async fn reads_add_up_and_stay_a_number() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let read = |pages, searches| NewReads {
        workspace_id: a.id,
        user_id: a.member.id,
        token_id: a.token,
        pages,
        searches,
    };
    let member = scope(&db, &a.member, a.id).await?;
    for (pages, searches, total) in [
        (3, 1, (3, 1)),
        (4, 0, (7, 1)),
        (u32::MAX, 0, (2_147_483_647, 1)),
    ] {
        db.add_token_reads(&[read(pages, searches)]).await?;
        let [today] = db
            .token_reads(&member)
            .await?
            .try_into()
            .ok()
            .context("not one line")?;
        assert_eq!((today.pages, today.searches), total);
        assert_eq!(today.token_name.as_str(), "Script");
    }
    // One that has ended, and one that is not in this workspace.
    let elsewhere = NewReads {
        workspace_id: world.b.id,
        ..read(1, 1)
    };
    db.add_token_reads(&[elsewhere]).await?;
    let all = test_db
        .texts("SELECT pages::text FROM token_reads", &[])
        .await?;
    assert_eq!(all.len(), 1);
    test_db.close().await
}
