//! Somebody without an account reads a page by its link: what they see while the family goes on writing, after the
//! server was started again, and when links are turned off on it.

use anyhow::{Context as _, Result, ensure};
use zettel_api::{
    ApiErrorCode, CreatedPublicLink, MarkdownBody, PageId, PagePublicLink, PublicContent,
    PublicInline, PublicLinkSecret, PublicLinkSettings, PublicPage, PublicPageList, PublicReach,
    SecretUrl, StoredFile, WriteMarkdown, WrittenMarkdown,
};
use zettel_e2e::{CallError, Member, Person, Server, Settings, Stage, refused, until};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, World};

const SETTINGS: PublicLinkSettings = PublicLinkSettings {
    shows: PublicReach::PageAndBelow,
    ends_at: None,
};

/// What somebody finds out from the address that they were sent.
fn secret(address: &SecretUrl) -> Result<PublicLinkSecret> {
    let (_, secret) = address.expose().split_once("/shared/").context("no link")?;
    Ok(secret.to_owned().try_into()?)
}

async fn publish(member: &Member, page: PageId) -> Result<PublicLinkSecret, CallError> {
    let publish = member.call("create_public_link", &[&page]).body(&SETTINGS);
    let made: CreatedPublicLink = publish.get().await?;
    Ok(secret(&made.address)?)
}

async fn append(member: &Member, page: PageId, markdown: String) -> Result<(), CallError> {
    let write = member.call("write_page", &[&page]);
    let write = write.body(&WriteMarkdown::Append { markdown });
    write.get::<WrittenMarkdown>().await.map(drop)
}

async fn open(visitor: &Person, secret: &PublicLinkSecret) -> Result<PublicPage, CallError> {
    visitor.call("open_public_link", &[secret]).get().await
}

/// The words of every line of text.
fn words(page: &PublicPage) -> String {
    let lines = page.blocks.iter().filter_map(|block| match &block.content {
        PublicContent::Paragraph { text } => Some(text),
        _ => None,
    });
    let texts = lines.flatten().filter_map(|piece| match piece {
        PublicInline::Text { text, .. } => Some(text.as_str()),
        _ => None,
    });
    texts.collect::<Vec<_>>().join(" ")
}

#[tokio::test]
async fn a_neighbour_reads_what_the_family_writes() -> Result<()> {
    // With everything that a server ever says about a request.
    let db = TestDb::new().await?;
    let settings = Settings::new(&db.url())?.set("RUST_LOG", "debug");
    let stage = Stage::with(db, &settings).await?;
    let owner = stage.member(&stage.world.a.owner)?;
    let page = owner
        .write_page(stage.pages.team.top(), "Street party")
        .await?;
    let below = zettel_api::ParentRef::Page { page_id: page };
    let cakes = owner.write_page(below, "Cakes").await?;
    let address = publish(&owner, page).await?;
    let neighbour = Person::stranger(stage.server.url())?;
    let seen = open(&neighbour, &address).await?;
    ensure!(seen.page.title.as_str() == "Street party", "{seen:?}");

    // What is typed gets there by itself, and so does a picture.
    append(&owner, page, "Bring a chair".to_owned()).await?;
    let picture = b"GIF89a a street".to_vec();
    let upload = owner.call("upload_file", &[&page]).query("name", "a.gif");
    let picture_of: StoredFile = upload.file(picture.clone()).get().await?;
    append(
        &owner,
        page,
        format!("![Street](zettel:file/{})", picture_of.id.0),
    )
    .await?;
    until("the neighbour sees the picture", async || {
        let seen = open(&neighbour, &address).await?;
        Ok(!seen.files.is_empty() && words(&seen).contains("Bring a chair"))
    })
    .await?;
    let file = neighbour.call("download_public_file", &[&address, &page, &picture_of.id]);
    ensure!(file.bytes().await? == picture, "it is another picture");
    let list: PublicPageList = neighbour
        .call("list_public_pages", &[&address, &page])
        .get()
        .await?;
    ensure!(list.pages.len() == 1 && list.pages[0].page_id == cakes);

    // A secret page is gone for them with the answer to whoever restricts it.
    let keep = zettel_api::RestrictKeep::OnlyMe;
    let restrict = owner.call("restrict_page", &[&cakes]);
    restrict
        .body(&zettel_api::RestrictPage { keep })
        .done()
        .await?;
    let hidden = neighbour.call("get_public_page", &[&address, &cakes]);
    let hidden = refused(hidden.get::<PublicPage>().await)?;
    ensure!(hidden == ApiErrorCode::NotFound, "{hidden:?}");

    // Whoever has the link has nothing else: not even a word of the page by the way that members go.
    let member_route = neighbour.member_of(stage.world.a.id);
    let read = member_route.call("read_page", &[&page]);
    let read = refused(read.get::<MarkdownBody>().await)?;
    ensure!(read == ApiErrorCode::Unauthenticated, "{read:?}");

    let neighbour = member_route.person();
    owner.call("trash_page", &[&page]).done().await?;
    let gone = refused(open(neighbour, &address).await)?;
    ensure!(gone == ApiErrorCode::LinkInvalid, "{gone:?}");
    let log = stage.server.log();
    ensure!(log.contains("/api/shared/…"), "no request is logged");
    ensure!(!log.contains(address.expose()), "the secret is in the log");
    stage.end().await
}

async fn opens(server: &Server, secret: &PublicLinkSecret) -> Result<bool> {
    let visitor = Person::stranger(server.url())?;
    match open(&visitor, secret).await {
        Ok(_) => Ok(true),
        Err(CallError::Refused(body)) if body.code == ApiErrorCode::LinkInvalid => Ok(false),
        Err(other) => Err(other.into()),
    }
}

/// `ZETTEL_PUBLIC_LINKS=off` closes the door, and the links are there again when it is taken away.
#[tokio::test]
async fn a_link_outlives_the_server_and_rests_while_links_are_turned_off() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let settings = Settings::new(&db.url())?;
    let server = settings.start().await?;
    let owner = Person::signed_in(server.url(), &world.a.owner)?.member_of(world.a.id);
    let address = publish(&owner, pages.root).await?;
    ensure!(opens(&server, &address).await?, "it does not work");
    // It is written down a moment later, and at the latest when the server stops.
    server.stop().await?;

    let off = Settings::new(&db.url())?.set("ZETTEL_PUBLIC_LINKS", "off");
    let server = off.start().await?;
    ensure!(!opens(&server, &address).await?, "it is not off");
    server.stop().await?;

    let server = Settings::new(&db.url())?.start().await?;
    ensure!(opens(&server, &address).await?, "it is gone");
    let owner = Person::signed_in(server.url(), &world.a.owner)?.member_of(world.a.id);
    let found = owner.call("get_public_link", &[&pages.root]);
    let found: PagePublicLink = found.get().await?;
    let link = found.link.context("there is no link")?;
    ensure!(link.opened >= 1, "nobody counted: {link:?}");
    server.stop().await?;
    db.close().await
}
