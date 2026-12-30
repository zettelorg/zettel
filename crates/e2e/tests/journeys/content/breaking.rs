//! The server is killed while people type and programs write.

use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use zettel_api::{
    ApiErrorCode, CHANGE_KEY, ChangeKey, MarkdownBody, MarkdownWrite, PageId, TextExchange,
    WriteMarkdown, WrittenMarkdown,
};
use zettel_e2e::{CallError, Member, Stage, rounds};

use super::{at, lines};
use crate::imports::gate;
use crate::typing::typist::{Typist, expect_once};

/// What a program that adds lines knows of each: it was told that it is there, or it never got an answer.
#[derive(Debug, Default)]
struct Book {
    answered: Vec<String>,
    /// With the names that they were sent with, to send them again.
    unanswered: Vec<(String, ChangeKey)>,
    /// How far it has counted, and whether the next number may be there as well.
    counted: u32,
    is_open: bool,
}

/// What the server says when it is certain that nothing was changed.
const NOT_DONE: [ApiErrorCode; 3] = [
    ApiErrorCode::BodyChanged,
    ApiErrorCode::PageBusy,
    ApiErrorCode::Unavailable,
];

/// Whether the server is still there.
fn goes_on<T>(answer: Result<T, CallError>) -> Result<Outcome> {
    match answer {
        Ok(_) => Ok(Outcome::Done),
        Err(CallError::Refused(body)) if body.code == ApiErrorCode::AlreadyDone => {
            Ok(Outcome::Done)
        }
        Err(CallError::Refused(body)) if NOT_DONE.contains(&body.code) => Ok(Outcome::NotDone),
        Err(CallError::Refused(body)) => {
            ensure!(body.code == ApiErrorCode::OutcomeUnknown, "{body:?}");
            Ok(Outcome::Unknown)
        }
        Err(CallError::Unreachable(_)) => Ok(Outcome::Gone),
        Err(CallError::Lost(_)) => Ok(Outcome::Unknown),
        Err(CallError::Wrong(error)) => Err(error),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Done,
    NotDone,
    /// Nobody was there any more.
    Gone,
    Unknown,
}

/// Asks for one line at the end of the page.
async fn add_line(member: &Member, page: PageId, line: &str, key: ChangeKey) -> Result<Outcome> {
    let markdown = line.to_owned();
    let write = member.call("write_page", &[&page]);
    let write = write.header(CHANGE_KEY, key.0.to_string());
    let write = write.body(&WriteMarkdown::from(MarkdownWrite::append(markdown)));
    goes_on(write.get::<WrittenMarkdown>().await)
}

/// Adds lines until the server has gone.
async fn add(
    member: &Member,
    page: PageId,
    book: &mut Book,
    round: u32,
    usual: Duration,
) -> Result<()> {
    for number in 0_u32.. {
        let line = format!("program {round}/{number}.");
        let key = ChangeKey::generate();
        match add_line(member, page, &line, key).await? {
            Outcome::Done => book.answered.push(line),
            Outcome::NotDone => {}
            Outcome::Gone => return Ok(()),
            Outcome::Unknown => {
                book.unanswered.push((line, key));
                return Ok(());
            }
        }
        // Whoever has to read the page before they change it gets a turn.
        tokio::time::sleep(Duration::from_millis(40).max(usual * 3)).await;
    }
    Ok(())
}

/// Counts up in one line of the page, until the server has gone. Whatever was answered is never undone.
async fn count(member: &Member, page: PageId, book: &mut Book) -> Result<()> {
    loop {
        let read = member.call("read_page", &[&page]).get::<MarkdownBody>();
        let read = match read.await {
            Ok(read) => read,
            Err(CallError::Unreachable(_) | CallError::Lost(_)) => return Ok(()),
            Err(CallError::Refused(body)) if body.code == ApiErrorCode::Unavailable => {
                return Ok(());
            }
            Err(error) => return Err(error.into()),
        };
        let piece = TextExchange {
            old: format!("count {};", book.counted),
            new: format!("count {};", book.counted + 1),
            all: false,
        };
        let exchange = WriteMarkdown::from(MarkdownWrite::Exchange {
            pieces: vec![piece],
            expected: Some(read.version),
        });
        let write = member.call("write_page", &[&page]).body(&exchange);
        match goes_on(write.get::<WrittenMarkdown>().await)? {
            Outcome::Done => book.counted += 1,
            Outcome::NotDone => {}
            Outcome::Gone => return Ok(()),
            Outcome::Unknown => {
                book.is_open = true;
                return Ok(());
            }
        }
    }
}

/// Sends everything again of which nobody knows. Then it is there, and not two times.
async fn send_again(member: &Member, page: PageId, book: &mut Book) -> Result<()> {
    for (line, key) in std::mem::take(&mut book.unanswered) {
        let told = add_line(member, page, &line, key).await?;
        ensure!(told == Outcome::Done, "{line}: {told:?}");
        book.answered.push(line);
    }
    Ok(())
}

async fn check(member: &Member, page: PageId, book: &mut Book) -> Result<Vec<String>> {
    let read = member.call("read_page", &[&page]).get::<MarkdownBody>();
    let read = lines(&read.await?.markdown);
    expect_once(&read, &book.answered).context("what was answered")?;
    let counts: Vec<_> = read.iter().filter(|it| it.starts_with("count ")).collect();
    let as_far = |number: u32| counts == [&format!("count {number};")];
    let may_be_further = book.is_open && as_far(book.counted + 1);
    ensure!(
        as_far(book.counted) || may_be_further,
        "it had counted to {}: {counts:?}",
        book.counted
    );
    book.counted += u32::from(may_be_further);
    book.is_open = false;
    Ok(read)
}

#[tokio::test]
async fn what_a_program_was_told_is_written_is_there_after_a_crash() -> Result<()> {
    let mut unanswered = 0;
    for rounds in rounds(8)? {
        let mut stage = Stage::new().await?;
        gate::install_everywhere(&stage).await?;
        let (a, page) = (stage.world.a.clone(), stage.pages.root);
        let mut book = Book::default();
        let start = WriteMarkdown::from(MarkdownWrite::append("count 0;".to_owned()));
        let owner = stage.member(&a.owner)?;
        let start = owner.call("write_page", &[&page]).body(&start);
        let began = Instant::now();
        start.get::<WrittenMarkdown>().await?;
        // What a write takes on this machine. A program has time for some of them before the server is killed.
        let usual = began.elapsed();
        let mut typists = Vec::new();
        for (number, actor) in [(1, &a.owner), (2, &a.admin), (3, &a.member)] {
            typists.push(Typist::new(actor, at(&stage, page), number)?);
        }
        for round in rounds {
            let mut open = Vec::new();
            for typist in &mut typists {
                typist.move_to(stage.server.settings().address());
                open.push(typist.come().await?);
            }
            let adding = stage.member(&a.admin)?;
            let counting = stage.member(&a.member)?;
            let mut other = Book {
                counted: book.counted,
                ..Book::default()
            };
            let typing = typists.iter_mut().zip(open);
            let typing = typing.map(|(typist, open)| typist.type_at_ease(open, usual));
            let typing = futures_util::future::try_join_all(typing);
            let kill = async {
                // While the server stores what a program has sent under a name, after another number of them each
                // time. That program has no answer then.
                gate::close(&stage, "done_changes INSERT", 2 + round % 4).await?;
                gate::kill_there(&mut stage).await
            };
            tokio::try_join!(
                typing,
                add(&adding, page, &mut book, round, usual),
                count(&counting, page, &mut other),
                kill
            )?;
            (book.counted, book.is_open) = (other.counted, other.is_open);
            unanswered += book.unanswered.len() + usize::from(book.is_open);
            stage.server = stage.server.settings().clone().start().await?;

            let reader = stage.member(&a.owner)?;
            let checked = async {
                send_again(&stage.member(&a.admin)?, page, &mut book).await?;
                let read = check(&reader, page, &mut book).await?;
                for typist in &typists {
                    expect_once(&read, typist.confirmed()).context("confirmed")?;
                }
                // Everybody comes back with what they still have.
                for typist in &mut typists {
                    typist.move_to(stage.server.settings().address());
                    typist.finish().await?;
                }
                let read = check(&reader, page, &mut book).await?;
                for typist in &typists {
                    expect_once(&read, typist.typed()).context("typed")?;
                }
                anyhow::Ok(())
            };
            checked.await.with_context(|| format!("round {round}"))?;
        }
        ensure!(book.counted > 0, "the program never got anywhere");
        stage.end().await?;
    }
    // Otherwise it was never killed at a moment that matters.
    assert!(unanswered > 0);
    Ok(())
}
