//! People go on with their work while somebody imports into the same workspace. How long each thing takes them is
//! measured in `measure.rs`: here it only has to work.

use std::time::Duration;

use anyhow::{Result, ensure};
use futures_util::future::try_join_all;
use zettel_e2e::Stage;
use zettel_test_support::page_client::Address;
use zettel_test_support::trilium::{TriliumNote, export};
use zettel_test_support::{Browser, PageClient};

use super::{done, ready, start, upload};

/// Notes with some text and a picture, as a real collection has them.
fn collection(count: usize) -> Vec<TriliumNote> {
    let text =
        "<p>Some words that somebody has written down, long ago and for no reason.</p>".repeat(30);
    let note = |number: usize| {
        let html = format!("{text}<p><img src=\"{{file:file{number:08}}}\"></p>");
        let picture = format!("\u{89}{number}").repeat(20_000);
        TriliumNote::text(
            &format!("note{number:08}"),
            &format!("Note {number}"),
            &html,
        )
        .label("travel")
        .attach(
            &format!("file{number:08}"),
            "p.png",
            "image",
            picture.as_bytes(),
        )
    };
    (0..count).map(note).collect()
}

#[tokio::test]
async fn three_people_who_type_and_make_pages_notice_nothing_of_an_import() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let owner = stage.member(&a.owner)?;
    let import = upload(&owner, export(&collection(400))?).await?;
    let pages = [
        (stage.pages.root, &a.owner),
        (stage.pages.child, &a.admin),
        (stage.pages.root, &a.member),
    ];
    let open = pages.iter().zip(1..).map(async |((page, who), client)| {
        let at = Address {
            server: stage.server.settings().address(),
            workspace: a.id,
            page: *page,
        };
        PageClient::open(at, who, Browser::new(client)?).await
    });
    let open = try_join_all(open).await?;
    let (over, is_over) = tokio::sync::watch::channel(false);
    let typing = open.into_iter().map(async |mut tab| {
        let mut count = 0;
        while !*is_over.borrow() {
            tab.write(&format!("line {count}")).await?;
            tab.saved().await?;
            count += 1;
            tab.listen(Duration::from_millis(50)).await?;
        }
        ensure!(tab.gone.is_none(), "somebody was closed: {:?}", tab.gone);
        anyhow::Ok(count)
    });
    let making = async {
        let admin = stage.member(&a.admin)?;
        let mut count = 0;
        while !*is_over.borrow() {
            admin.write_page(stage.pages.team.top(), "Beside").await?;
            count += 1;
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        anyhow::Ok(count)
    };
    let importing = async {
        ready(&owner, import).await?;
        start(&owner, import, stage.pages.team.top()).await?;
        done(&owner, import).await?;
        over.send_replace(true);
        anyhow::Ok(())
    };
    let (typed, made, ()) = tokio::try_join!(try_join_all(typing), making, importing)?;
    ensure!(
        typed.iter().chain([&made]).all(|count| *count > 3),
        "it was over too soon: {typed:?} lines, {made} pages"
    );
    stage.end().await
}
