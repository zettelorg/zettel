//! One account that sends or reads far more at a time than anybody needs to. All others go on as before.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use zettel_api::{ApiErrorCode, FileId, PageId, WorkspaceRole};
use zettel_e2e::{Member, Settings, Stage, refused, until};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::Actor;

use super::slow::Slow;
use super::{CHUNK, content, listed, under_way, until_there_are, upload};

/// What is done meanwhile takes this long at most.
const QUICK: Duration = Duration::from_secs(5);

/// A server that takes this machine for a proxy, and so takes every connection from it that it has room for: 800.
async fn behind_a_proxy() -> Result<Stage> {
    let db = TestDb::new().await?;
    let settings = Settings::new(&db.url())?.set("ZETTEL_TRUSTED_PROXIES", "127.0.0.0/8");
    Stage::with(db, &settings).await
}

/// Opens a page and puts a file on it, over new connections.
async fn goes_on(stage: &Stage) -> Result<()> {
    let owner = stage.member(&stage.world.a.owner)?;
    let work = async {
        owner.tree().await?;
        upload(&owner, stage.pages.child, content(CHUNK)).await?;
        anyhow::Ok(())
    };
    let done = tokio::time::timeout(QUICK, work).await;
    done.context("somebody else has to wait")?
}

/// A person with a bad connection drops a folder on a page.
#[tokio::test]
async fn slow_uploads_hold_up_neither_their_sender_nor_anybody_else() -> Result<()> {
    let stage = Stage::new().await?;
    let (member, page) = (stage.member(&stage.world.a.member)?, stage.pages.root);
    let sent = content(1000);
    let mut slow = Vec::new();
    for _ in 0..8 {
        let mut upload = Slow::upload(&member, page, sent.len()).await?;
        upload.send(&sent[..500]).await?;
        slow.push(upload);
    }
    // Three have their turn, and the others none of the room.
    until_there_are(&stage, 3, 0).await?;
    tokio::time::timeout(QUICK, listed(&member, page)).await??;
    goes_on(&stage).await?;
    assert_eq!(under_way(&stage).await?, 3);
    // Everybody gets there in the end, in whatever order they send the rest.
    for upload in slow.iter_mut().rev() {
        upload.send(&sent[500..]).await?;
    }
    for upload in &mut slow {
        assert_eq!(upload.status().await?, 201);
    }
    assert_eq!(listed(&member, page).await?.len(), 8);
    // Eight times the same, and what the other one sent.
    until_there_are(&stage, 0, 2).await?;
    stage.end().await
}

/// Three hold their turn, and hundreds are begun beside them, some of which stay and some go away again.
#[tokio::test]
async fn hundreds_of_uploads_of_one_account_take_no_connection_from_others() -> Result<()> {
    let stage = behind_a_proxy().await?;
    let (member, page) = (stage.member(&stage.world.a.member)?, stage.pages.root);
    let mut trickling = Vec::new();
    for _ in 0..3 {
        let mut upload = Slow::upload(&member, page, 100 * CHUNK).await?;
        upload.send(&content(CHUNK)).await?;
        trickling.push(upload);
    }
    until_there_are(&stage, 3, 3).await?;
    // Those that go away while they wait. Nobody would notice who does not listen to them.
    for _ in 0..800 {
        let mut gone = Slow::upload(&member, page, CHUNK).await?;
        gone.send(b"half").await?;
    }
    goes_on(&stage).await?;
    // Those that stay. Seven wait, and all others are told at once.
    let mut staying = Vec::new();
    for _ in 0..200 {
        staying.push(Slow::upload(&member, page, CHUNK).await?);
    }
    let mut answers = tokio::task::JoinSet::new();
    for mut upload in staying {
        answers.spawn(async move { upload.status().await });
    }
    let refused_at_once = async {
        for _ in 0..193 {
            let status = answers.join_next().await.context("too few")???;
            assert_eq!(status, 429);
        }
        anyhow::Ok(())
    };
    tokio::time::timeout(QUICK, refused_at_once).await??;
    goes_on(&stage).await?;
    until_there_are(&stage, 3, 3 + 1).await?;
    drop((answers, trickling));
    until_there_are(&stage, 0, 1).await?;
    stage.end().await
}

/// Whether somebody who wants to send a file is refused. Whoever waits gets no answer.
async fn is_refused(upload: &mut Slow) -> Result<bool> {
    match tokio::time::timeout(Duration::from_millis(300), upload.status()).await {
        Ok(status) => Ok(status? == 429),
        Err(_elapsed) => Ok(false),
    }
}

/// Somebody closes the window while many files wait, opens it again and begins anew.
#[tokio::test]
async fn whoever_goes_away_leaves_the_line_to_others() -> Result<()> {
    let stage = Stage::new().await?;
    let (member, page) = (stage.member(&stage.world.a.member)?, stage.pages.root);
    let mut running = Vec::new();
    for _ in 0..3 {
        running.push(Slow::upload(&member, page, 100 * CHUNK).await?);
    }
    until_there_are(&stage, 3, 0).await?;
    let mut waiting = Vec::new();
    loop {
        let mut one_more = Slow::upload(&member, page, CHUNK).await?;
        if is_refused(&mut one_more).await? {
            break;
        }
        waiting.push(one_more);
        ensure!(waiting.len() < 20, "nobody is refused");
    }
    drop(waiting);
    let free = until("there is a place", async || {
        let mut one_more = Slow::upload(&member, page, CHUNK).await?;
        Ok(!is_refused(&mut one_more).await?)
    });
    // Long before the patience of anybody ends.
    tokio::time::timeout(QUICK, free).await??;
    drop(running);
    stage.end().await
}

/// How many answers there are of each kind among these, that nobody goes on to read.
async fn statuses(downloads: Vec<Slow>) -> Result<(usize, usize, Vec<Slow>)> {
    let (mut served, mut refused, mut open) = (0, 0, Vec::new());
    for mut download in downloads {
        match download.status().await? {
            200 => served += 1,
            429 => refused += 1,
            other => anyhow::bail!("an answer with {other}"),
        }
        open.push(download);
    }
    Ok((served, refused, open))
}

/// The person and `more` others, all of whom may read what everybody may.
async fn people(stage: &Stage, first: &Actor, more: usize) -> Result<Vec<Member>> {
    let mut people = vec![stage.member(first)?];
    for number in 0..more {
        let name = format!("{}-{number}", first.id.0);
        let person = stage
            .world
            .a
            .person(&stage.db, &name, WorkspaceRole::Member);
        people.push(stage.member(&person.await?)?);
    }
    Ok(people)
}

/// Asks for a picture as often as a page has it, all at once as with HTTP/2, and is slow to read them. Fails
/// unless all of them come.
async fn sixty_pictures(who: &Member, page: PageId, picture: FileId) -> Result<()> {
    let mut asked = Vec::new();
    for _ in 0..60 {
        asked.push(Slow::download(who, page, picture).await?);
    }
    let (served, refused, _) = statuses(asked).await?;
    ensure!(served == 60, "{refused} pictures were refused");
    Ok(())
}

/// Seven accounts take all that they can, read nothing of it, and ask for more. Everybody else gets their
/// pictures, more of them than there are places left, and slowly.
#[tokio::test]
async fn hundreds_of_downloads_that_nobody_reads_hold_up_nothing() -> Result<()> {
    let stage = behind_a_proxy().await?;
    let page = stage.pages.root;
    let hogs = people(&stage, &stage.world.a.member, 6).await?;
    let video = upload(&hogs[0], page, content(40 * CHUNK)).await?.id;
    let picture = upload(&hogs[0], page, content(CHUNK / 2)).await?.id;
    let mut paused = Vec::new();
    for hog in &hogs {
        for _ in 0..100 {
            paused.push(Slow::download(hog, page, video).await?);
        }
    }
    goes_on(&stage).await?;
    tokio::time::timeout(QUICK, listed(&hogs[0], page)).await??;
    let admin = stage.member(&stage.world.a.admin)?;
    let pictures = sixty_pictures(&admin, page, picture);
    tokio::time::timeout(2 * QUICK, pictures).await??;
    drop(paused);
    stage.end().await
}

/// More pictures at once than a server has connections.
#[tokio::test]
async fn everybody_who_opens_a_page_together_gets_all_of_its_pictures() -> Result<()> {
    let stage = behind_a_proxy().await?;
    let page = stage.pages.root;
    let group = people(&stage, &stage.world.a.member, 19).await?;
    let size = 200_000;
    let picture = upload(&group[0], page, content(size)).await?.id;
    let mut pictures = tokio::task::JoinSet::new();
    for person in group.into_iter().map(Arc::new) {
        for _ in 0..60 {
            let person = Arc::clone(&person);
            pictures.spawn(async move {
                let mut picture = Slow::download(&person, page, picture).await?;
                anyhow::Ok((picture.status().await?, picture.rest().await?))
            });
        }
    }
    while let Some(answer) = pictures.join_next().await {
        let (status, bytes) = answer??;
        ensure!(status == 200 && bytes > size, "{bytes} bytes with {status}");
    }
    stage.end().await
}

/// Many programs send all of a file before they look at the answer.
#[tokio::test]
async fn whoever_sends_too_much_is_told_so() -> Result<()> {
    let stage = Stage::new().await?;
    let (member, page) = (stage.member(&stage.world.a.member)?, stage.pages.root);
    let limit = "UPDATE instance_settings SET max_file_bytes = 1048576";
    stage.db.run(limit, &[]).await?;
    for _ in 0..5 {
        let answer = upload(&member, page, vec![7; 20 * 1024 * 1024]).await;
        assert_eq!(refused(answer)?, ApiErrorCode::PayloadTooLarge);
    }
    stage.end().await
}
