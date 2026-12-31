//! What a server writes since 0.3.1: comments on words of a page, one of which are gone since, an own export that is
//! imported, and the address of a public link on a server without a key.

use anyhow::{Context as _, Result, ensure};
use serde_json::json;
use zettel_api::{
    AddComment, AddedComment, CreatedPublicLink, PageId, PublicLinkAddress, PublicLinkSettings,
    PublicReach, ThreadAnchor, ThreadList, WrittenMarkdown,
};
use zettel_e2e::{Member, Stage, shipped, typed, until};

use crate::things::import_all;

/// Makes this all that the page says.
async fn say(who: &Member, page: PageId, markdown: &str) -> Result<()> {
    let all = json!({ "mode": "replace", "markdown": markdown });
    let write = who.call("write_page", &[&page]).body(&all);
    write.get::<WrittenMarkdown>().await?;
    Ok(())
}

/// Whether the page has a thread on words that are there and one on words that are not.
async fn stands_as_expected(who: &Member, page: PageId) -> Result<bool> {
    let threads: ThreadList = who.call("list_threads", &[&page]).get().await?;
    let anchors = threads.items.iter().map(|thread| &thread.anchor);
    let mut quotes = [None, None];
    for anchor in anchors {
        match anchor {
            ThreadAnchor::Text { quote } => quotes[0].clone_from(quote),
            ThreadAnchor::Detached { quote } => quotes[1].clone_from(quote),
            ThreadAnchor::Page => return Ok(false),
        }
    }
    let expected = [shipped::ON_WORDS.0, shipped::ON_LOST_WORDS.0];
    let quotes = quotes.map(|quote| quote.map(String::from));
    Ok(quotes == expected.map(|words| Some(words.to_owned())))
}

/// The owner writes a page, comments on words of both of its lines and deletes the second. Then they export the page
/// and import it, and give the copy a name of its own. Nobody is told of any of that: it is their page.
pub(crate) async fn talk_and_move(stage: &Stage) -> Result<()> {
    let owner = stage.member(&stage.world.a.owner)?;
    let (title, lines) = shipped::TALKED_ABOUT;
    let page = owner.write_page(stage.pages.team.top(), title).await?;
    say(&owner, page, &lines.join("\n\n")).await?;
    for (quote, markdown) in [shipped::ON_WORDS, shipped::ON_LOST_WORDS] {
        let comment = AddComment {
            quote: Some(typed(quote)?),
            markdown: Some(typed(markdown)?),
            ..AddComment::default()
        };
        let add = owner.call("add_comment", &[&page]).body(&comment);
        add.get::<AddedComment>().await?;
    }
    until("both stand on their words", async || {
        let threads: ThreadList = owner.call("list_threads", &[&page]).get().await?;
        let stand = threads.items.iter();
        let stand =
            stand.filter(|thread| matches!(&thread.anchor, ThreadAnchor::Text { quote: Some(_) }));
        Ok(stand.count() == 2)
    })
    .await?;
    say(&owner, page, lines[0]).await?;
    until("the words of one thread are gone", async || {
        stands_as_expected(&owner, page).await
    })
    .await?;

    let export = owner.call("download_page_export", &[&page]).bytes().await?;
    let root = import_all(stage, &owner, ("boat.zip", export), &[]).await?;
    let tree = owner.tree().await?;
    let copy = tree.iter().find(|it| it.parent_page_id == Some(root));
    let copy = copy.context("no copy")?.id;
    let rename = owner.call("change_page", &[&copy]);
    let rename = rename.body(&json!({ "title": shipped::COPY }));
    rename.get::<serde_json::Value>().await?;
    until("its threads came along", async || {
        stands_as_expected(&owner, copy).await
    })
    .await
}

/// The owner makes one more link to the plan. The server has nothing to seal its address with.
pub(crate) async fn publish_without_a_key(stage: &Stage) -> Result<()> {
    let owner = stage.member(&stage.world.a.owner)?;
    let settings = PublicLinkSettings {
        name: Some(typed(shipped::PLAIN_LINK)?),
        shows: PublicReach::Page,
        ends_at: None,
    };
    let make = owner.call("create_public_link", &[&stage.pages.root]);
    let made: CreatedPublicLink = make.body(&settings).get().await?;
    ensure!(made.link.address == PublicLinkAddress::Kept, "{made:?}");
    let plain = "SELECT name FROM public_links WHERE address_plain IS NOT NULL";
    let plain = stage.db.texts(plain, &[]).await?;
    ensure!(plain == [Some(shipped::PLAIN_LINK.to_owned())], "{plain:?}");
    Ok(())
}
