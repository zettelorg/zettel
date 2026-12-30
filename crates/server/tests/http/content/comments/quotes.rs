//! A comment about words of a page that somebody has only quoted: the server finds them.

use super::*;
use zettel_api::{AddedComment, CommentQuote, CommentSaid};

impl Stage {
    async fn comment(&self, who: &Actor, page: PageId, body: Value) -> Result<Answer> {
        self.ask(who, Method::POST, (page, "/comments"), body).await
    }

    /// The thread of a comment that was taken.
    async fn commented(&self, who: &Actor, page: PageId, body: Value) -> Result<ThreadId> {
        let made = self.comment(who, page, body).await?;
        anyhow::ensure!(made.status == StatusCode::CREATED, "{:?}", made.error());
        Ok(made.json::<AddedComment>()?.thread_id)
    }
}

fn about(quote: &str) -> Value {
    json!({ "quote": quote, "markdown": "Is that **sure**?" })
}

#[tokio::test]
async fn quoted_words_get_the_thread_and_the_rest_of_the_page_stays() -> Result<()> {
    let stage = Stage::new().await?;
    let (page, member) = (stage.pages.extended, stage.member().clone());
    let bold = json!([
        { "type": "text", "text": "The ferry leaves ", "marks": [] },
        { "type": "text", "text": "next Tuesday", "marks": [{ "type": "bold" }] },
        { "type": "text", "text": " at noon, says ", "marks": [] },
        { "type": "mention", "id": "m", "user_id": member.id },
        { "type": "text", "text": ".", "marks": [] },
    ]);
    stage.has(page, &[bold, line("Bring boots.")]).await?;
    let edited = stage.edited(page).await?;
    let before = stage.markdown(page).await?.markdown;
    // As it is read, and as Markdown, over a mark and over the name of somebody.
    let name = member.email.split_once('@').map_or("", |(name, _)| name);
    let plain = stage
        .commented(&member, page, about("leaves next Tuesday at"))
        .await?;
    let written = stage
        .commented(&member, page, about("**next Tuesday** at noon"))
        .await?;
    let named = format!("noon, says @{name}.");
    let named = stage.commented(&member, page, about(&named)).await?;
    assert_eq!(stage.edited(page).await?, edited, "nobody has edited it");
    assert_eq!(stage.markdown(page).await?.markdown, before);
    let marks = marked(&stage.blocks(page).await?);
    let with = |thread: ThreadId| {
        let pieces = marks
            .iter()
            .filter(|(_, threads)| threads.contains(&thread));
        pieces.map(|(text, _)| text.as_str()).collect::<String>()
    };
    assert_eq!(with(plain), "leaves next Tuesday at");
    assert_eq!(with(written), "next Tuesday at noon");
    assert_eq!(with(named), "noon, says .");

    // And answering is the same call.
    let answer = json!({ "thread_id": plain, "markdown": "Yes." });
    assert_eq!(stage.commented(&member, page, answer).await?, plain);
    let quote = |text: &str| {
        let quote = CommentQuote::try_from(text.to_owned()).ok();
        ThreadAnchor::Text { quote }
    };
    until(async || {
        let anchors = stage.anchors(page).await?;
        Ok(anchors.contains(&(plain, quote("leaves next Tuesday at"))))
    })
    .await?;
    let list = stage.ask(&member, Method::GET, (page, "/threads"), Value::Null);
    let list: ThreadList = list.await?.json()?;
    let first = list.threads.iter().find(|it| it.id == plain);
    let first = first.context("it is not there")?;
    assert_eq!(first.replies, 1);
    let CommentSaid::Text { markdown, .. } = &first.first.said else {
        anyhow::bail!("{first:?}");
    };
    assert_eq!(markdown, "Is that **sure**?");
    stage.close().await
}

#[tokio::test]
async fn words_that_are_not_in_one_place_are_refused_by_what_is_there() -> Result<()> {
    let stage = Stage::new().await?;
    let (page, guest) = (stage.pages.extended, &stage.world.a.guest);
    let lines = ["Pay the ferry.", "Pay the cabin."];
    stage.has(page, &lines.map(line)).await?;
    let before = stage.stored(page).await?;
    for (quote, says) in [
        ("Pay the", "Pay the cabin"),
        ("Pay the ferry in May", "Pay the ferry"),
        // Over the end of a paragraph.
        ("ferry.\n\nPay", ""),
    ] {
        let refused = stage.comment(guest, page, about(quote)).await?;
        assert_eq!(refused.refused_as()?, (400, ApiErrorCode::BadRequest));
        let error = refused.error()?;
        assert_eq!(error.field.as_deref(), Some("quote"), "{quote}");
        assert!(error.message.contains(says), "{quote}: {error:?}");
    }
    let resolved = json!({ "quote": "ferry", "thread_id": ThreadId::generate(), "markdown": "?" });
    let both = stage.comment(guest, page, resolved).await?;
    assert_eq!(both.error()?.field.as_deref(), Some("quote"));
    let long = "word ".repeat(1_001);
    stage.has(page, &[line(&long)]).await?;
    let quote = "word ".repeat(1_001);
    let refused = stage.comment(guest, page, about(quote.trim())).await?;
    assert_eq!(refused.refused_as()?, (400, ApiErrorCode::BadRequest));
    assert_eq!(refused.error()?.field.as_deref(), Some("quote"));
    // Nobody learns what is on a page that they cannot open.
    let child = stage.pages.child;
    let hidden = stage.comment(guest, child, about("anything")).await?;
    assert_eq!(hidden.refused_as()?, (404, ApiErrorCode::NotFound));
    let counted = stage.stored(page).await?;
    let threads = |row: &[Option<String>]| {
        let row = row.first().cloned().flatten().unwrap_or_default();
        row.split(' ')
            .take(3)
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert_eq!(threads(&counted), threads(&before));
    stage.close().await
}

/// Whoever hears nothing sends it again, and there is one thread.
#[tokio::test]
async fn a_comment_on_quoted_words_that_is_sent_twice_is_made_once() -> Result<()> {
    let stage = Stage::new().await?;
    let (page, guest) = (stage.pages.extended, &stage.world.a.guest);
    stage.has(page, &[line("Some words")]).await?;
    let key = ChangeKey::generate();
    let send = async || {
        let call = stage.app.call(Method::POST, &stage.uri(page, "/comments"));
        let call = call.cookie(guest).key(key);
        call.json(about("Some words").to_string()).send().await
    };
    let made: AddedComment = send().await?.json()?;
    let again = send().await?;
    assert_eq!(again.error()?.code, ApiErrorCode::AlreadyDone);
    let told = String::from_utf8_lossy(&again.body);
    assert!(told.contains(&made.thread_id.0.to_string()), "{told}");
    assert_eq!(stage.anchors(page).await?.len(), 1);
    stage.close().await
}
