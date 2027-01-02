//! Somebody without an account reads a page by its link: what they see while the family goes on writing, after the
//! server was started again, and when links are turned off on it. And what the people of the page have of the
//! address of a link afterwards: it is theirs to read again, on a server with a secret key and on one without.

use anyhow::{Context as _, Result, ensure};
use serde_json::json;
use zettel_api::{
    ApiErrorCode, ChangedPublicLink, CreatedPublicLink, Database, MarkdownBody, MarkdownWrite,
    Page, PageId, PageKind, PagePublicLinks, PublicContent, PublicInline, PublicLink,
    PublicLinkAddress, PublicLinkSecret, PublicLinkSettings, PublicPage, PublicPageList,
    PublicReach, PublicRowList, PublicValue, RowPage, SecretUrl, ShownAddress, StoredFile,
    WriteMarkdown, WrittenMarkdown,
};
use zettel_e2e::{CallError, Member, Person, Server, Settings, Stage, refused, until};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, World};

const SETTINGS: PublicLinkSettings = PublicLinkSettings {
    name: None,
    shows: PublicReach::PageAndBelow,
    ends_at: None,
};

/// What somebody finds out from the address that they were sent.
pub(super) fn secret(address: &SecretUrl) -> Result<PublicLinkSecret> {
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
    let write = write.body(&WriteMarkdown::from(MarkdownWrite::append(markdown)));
    write.get::<WrittenMarkdown>().await.map(drop)
}

async fn open(visitor: &Person, secret: &PublicLinkSecret) -> Result<PublicPage, CallError> {
    visitor.call("open_public_link", &[secret]).get().await
}

/// The words of every line of text.
fn words(page: &PublicPage) -> String {
    let mut words = Vec::new();
    for block in &page.blocks {
        if let PublicContent::Paragraph { text } = &block.content {
            for piece in text {
                if let PublicInline::Text { text, .. } = piece {
                    words.push(text.as_str());
                }
            }
        }
    }
    words.join(" ")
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
    ensure!(list.items.len() == 1 && list.items[0].page_id == cakes);

    // A secret page is gone for them with the answer to whoever restricts it.
    let keep = zettel_api::RestrictKeep::OnlyMe;
    let restrict = owner.call("restrict_page", &[&cakes]);
    restrict
        .body(&zettel_api::RestrictPage { keep })
        .get::<zettel_api::AccessChanged>()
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
    owner.call("trash_page", &[&page]).get::<Page>().await?;
    let gone = refused(open(neighbour, &address).await)?;
    ensure!(gone == ApiErrorCode::LinkInvalid, "{gone:?}");
    let log = stage.server.log();
    ensure!(log.contains("/api/shared/…"), "no request is logged");
    ensure!(!log.contains(address.expose()), "the secret is in the log");
    stage.end().await
}

/// A table for the neighbours: first its names alone, and its columns once somebody says so. Then an admin, who has no full access to the
/// page, ends the link.
#[tokio::test]
async fn a_neighbour_reads_a_table_once_its_values_are_shown() -> Result<()> {
    let mut stage = Stage::new().await?;
    let member = stage.member(&stage.world.a.member)?;
    let database = member.call("create_database", &[]).body(&json!({
        "title": "Street party", "space_id": stage.pages.private.id,
        "columns": [{ "name": "Brings", "kind": "text" }],
    }));
    let database: Database = database.get().await?;
    let row = member.call("create_row", &[&database.id]);
    let row = row.body(&json!({ "title": "Number 7", "values": { "Brings": "Two chairs" } }));
    let row: RowPage = row.get().await?;
    let made = member.call("create_public_link", &[&database.id]);
    let made: CreatedPublicLink = made.body(&SETTINGS).get().await?;
    let address = secret(&made.address)?;
    let neighbour = Person::stranger(stage.server.url())?;
    let seen = open(&neighbour, &address).await?;
    ensure!(
        seen.page.kind == PageKind::Database && seen.database.is_none(),
        "{seen:?}"
    );

    let wider = json!({ "shows": "page_below_and_values", "expected_shows": "page_and_below" });
    let change = member.call("change_public_link", &[&database.id, &made.link.id]);
    let changed: ChangedPublicLink = change.body(&wider).get().await?;
    ensure!(changed.link.settings.shows.has_values(), "{changed:?}");
    // Also after the server was started again.
    stage.server.terminate()?;
    stage.server.ends().await?;
    stage.server = stage.server.settings().clone().start().await?;
    let neighbour = Person::stranger(stage.server.url())?;
    let seen = open(&neighbour, &address).await?;
    let views = seen.database.context("it shows no values")?.views;
    let view = views.first().context("it has no view")?;
    let rows = neighbour.call("list_public_rows", &[&address, &database.id]);
    let rows: PublicRowList = rows.query("view_id", view.id.0).get().await?;
    let value = PublicValue::Text {
        text: "Two chairs".to_owned(),
    };
    ensure!(
        rows.count == 1 && rows.items[0].values[0].value == value,
        "{rows:?}"
    );
    let page = neighbour.call("get_public_page", &[&address, &row.id]);
    let page: PublicPage = page.get().await?;
    ensure!(page.values[0].value == value, "{page:?}");

    let admin = stage.member(&stage.world.a.admin)?;
    admin
        .call("end_public_link", &[&made.link.id])
        .done()
        .await?;
    let gone = refused(open(&neighbour, &address).await)?;
    ensure!(gone == ApiErrorCode::LinkInvalid, "{gone:?}");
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
    let found = owner.call("list_page_public_links", &[&pages.root]);
    let found: PagePublicLinks = found.get().await?;
    let link = found.items.first().context("there is no link")?;
    ensure!(link.opened >= 1, "nobody counted: {link:?}");
    server.stop().await?;
    db.close().await
}

/// In three seconds, as a request says it.
const SOON: &str = r#"SELECT to_char((now() + interval '3 seconds') AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"')"#;

/// The time of a link comes while nobody does anything. It is gone then, with its line in the log, whether the server has run
/// since it got that end or was started again before.
#[tokio::test]
async fn a_link_goes_at_the_moment_at_which_its_time_is_over() -> Result<()> {
    let mut stage = Stage::new().await?;
    let owner = stage.member(&stage.world.a.owner)?;
    let page = stage.pages.root;
    for again in [false, true] {
        let made = make(&owner, page, PublicReach::Page).await?;
        let soon = stage.db.texts(SOON, &[]).await?.pop().flatten();
        let end = serde_json::json!({ "ends_at": soon.context("no time")? });
        let change = owner.call("change_public_link", &[&page, &made.link.id]);
        let changed: ChangedPublicLink = change.body(&end).get().await?;
        ensure!(changed.link.settings.ends_at.is_some(), "{changed:?}");
        if again {
            let settings = stage.server.settings().clone();
            stage.server.stop().await?;
            stage.server = settings.start().await?;
        }
        let row = "SELECT id::text FROM public_links WHERE id = $1::uuid";
        let id = made.link.id.0.to_string();
        until("the link is gone", async || {
            Ok(stage.db.texts(row, &[&id]).await?.is_empty())
        })
        .await?;
    }
    let ended =
        "SELECT id::text FROM audit_log WHERE action = 'public_link_ended' AND detail = 'expired'";
    ensure!(stage.db.texts(ended, &[]).await?.len() == 2);
    stage.end().await
}

/// Made up, and used by nothing else.
const SECRET_KEY: &str = "4f8a1c6e0b3d59722ad6f09c3be81574c6a0d2f18e4b7953a1c6e0d4b8f2a735";
const OTHER_KEY: &str = "b17e3a9c5d0f28461ce4a7b93f05d8621a4c7e0b39d5f1824e6a0c3b7d91f5e2";

pub(super) async fn make(
    member: &Member,
    page: PageId,
    shows: PublicReach,
) -> Result<CreatedPublicLink> {
    let settings = PublicLinkSettings {
        name: None,
        shows,
        ends_at: None,
    };
    let make = member.call("create_public_link", &[&page]).body(&settings);
    Ok(make.get().await?)
}

/// What the server shows of the address of a link to somebody who asks for it again.
pub(super) async fn shown(
    member: &Member,
    page: PageId,
    link: &PublicLink,
) -> Result<ShownAddress> {
    let ask = member.call("read_public_link_address", &[&page, &link.id]);
    Ok(ask.get().await?)
}

/// A page gets two links. With a secret key the server seals their addresses for whoever has full access to the
/// page, through a restart. With another key or none it shows none of those again, and the links go on working. What
/// a server without a key makes is shown again as well, also after it has got one.
#[tokio::test]
async fn an_address_is_kept_for_its_people_with_a_key_and_without_one() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let with_key = Settings::new(&db.url())?.set("ZETTEL_SECRET_KEY", SECRET_KEY);
    let server = with_key.clone().start().await?;
    let owner = Person::signed_in(server.url(), &world.a.owner)?.member_of(world.a.id);
    let alone = make(&owner, pages.root, PublicReach::Page).await?;
    let below = make(&owner, pages.root, PublicReach::PageAndBelow).await?;
    ensure!(alone.link.address == PublicLinkAddress::Kept, "{alone:?}");

    // Whoever has the first cannot read what only the second shows.
    let visitor = Person::stranger(server.url())?;
    let (first, second) = (secret(&alone.address)?, secret(&below.address)?);
    let child = visitor.call("get_public_page", &[&first, &pages.child]);
    let child = refused(child.get::<PublicPage>().await)?;
    ensure!(child == ApiErrorCode::NotFound, "{child:?}");
    let child = visitor.call("get_public_page", &[&second, &pages.child]);
    child.get::<PublicPage>().await?;
    // This server made both and was asked with both. The one after it never hears of the second.
    let log = server.log();
    for told in [&first, &second] {
        ensure!(!log.contains(told.expose()), "a secret is in the log");
    }

    // The address that the list gives is the one that opens the page, also after a restart.
    server.stop().await?;
    let server = with_key.clone().start().await?;
    let owner = Person::signed_in(server.url(), &world.a.owner)?.member_of(world.a.id);
    let ShownAddress::Address { address } = shown(&owner, pages.root, &alone.link).await? else {
        anyhow::bail!("it is not kept");
    };
    ensure!(address.expose() == alone.address.expose(), "another one");
    ensure!(
        opens(&server, &secret(&address)?).await?,
        "it opens nothing"
    );
    // Not for somebody who can only edit the page, and the list of its links is not theirs either.
    let member = Person::signed_in(server.url(), &world.a.member)?.member_of(world.a.id);
    let asked = member.call("read_public_link_address", &[&pages.root, &alone.link.id]);
    let asked = refused(asked.get::<ShownAddress>().await)?;
    ensure!(asked == ApiErrorCode::Forbidden, "{asked:?}");
    // Nor do they take the link over. Whoever keeps it is told what it is, as it is stored.
    let taken = member.call("take_public_link", &[&pages.root, &alone.link.id]);
    let taken = refused(taken.get::<PublicLink>().await)?;
    ensure!(taken == ApiErrorCode::Forbidden, "{taken:?}");
    let mine = owner.call("take_public_link", &[&pages.root, &alone.link.id]);
    let mine: PublicLink = mine.get().await?;
    let same = (mine.id, &mine.settings) == (alone.link.id, &alone.link.settings);
    ensure!(same && mine.kept_by == alone.link.kept_by, "{mine:?}");

    // The twenty-first link of a page is refused, and says what to do.
    for _ in 2..20 {
        make(&owner, pages.root, PublicReach::Page).await?;
    }
    let settings = &SETTINGS;
    let more = owner
        .call("create_public_link", &[&pages.root])
        .body(settings);
    let Err(CallError::Refused(more)) = more.get::<CreatedPublicLink>().await else {
        anyhow::bail!("a page has more than twenty links");
    };
    ensure!(more.code == ApiErrorCode::Conflict, "{more:?}");
    ensure!(more.message.contains("at most 20 public links"), "{more:?}");

    // A new address: the old one opens nothing any more, and the new one is the one that is kept.
    let renew = owner.call("renew_public_link", &[&pages.root, &alone.link.id]);
    let renewed: CreatedPublicLink = renew.get().await?;
    ensure!(
        !opens(&server, &first).await?,
        "the old address still works"
    );
    ensure!(opens(&server, &secret(&renewed.address)?).await?);
    let again = shown(&owner, pages.root, &alone.link).await?;
    ensure!(
        matches!(&again, ShownAddress::Address { address } if address.expose() == renewed.address.expose()),
        "not the new one"
    );
    let log = server.log();
    for told in [&alone.address, &below.address, &renewed.address] {
        ensure!(
            !log.contains(secret(told)?.expose()),
            "a secret is in the log"
        );
    }
    server.stop().await?;
    let ran = with_key.run(&["verify"]).await?;
    let all_open = "Addresses of public links, sealed: 20. All of them open.\n";
    ensure!(ran.code == 0 && ran.out.contains(all_open), "{ran:?}");

    // A backup on a server with another key: every link works, no address is shown again, and `verify` says why.
    let elsewhere = Settings::new(&db.url())?.set("ZETTEL_SECRET_KEY", OTHER_KEY);
    let server = elsewhere.clone().start().await?;
    let owner = Person::signed_in(server.url(), &world.a.owner)?.member_of(world.a.id);
    ensure!(opens(&server, &second).await?, "the link is lost");
    let unread = shown(&owner, pages.root, &below.link).await?;
    ensure!(matches!(unread, ShownAddress::ShownOnce), "it was shown");
    server.stop().await?;
    let ran = elsewhere.run(&["verify"]).await?;
    let one = format!(
        "Public link {} of page {}: its address does not open with the ZETTEL_SECRET_KEY that is set here.\n",
        below.link.id.0, pages.root.0
    );
    ensure!(ran.code == 1 && ran.out.contains(&one), "{ran:?}");
    let does_not = "Addresses of public links, sealed: 20. Do not open: 20.\n";
    ensure!(ran.out.contains(does_not), "{ran:?}");
    ensure!(
        ran.out
            .contains("make a new address for the link under Share on its page")
    );

    // Without the key the links work as well, and what was sealed with it stays shut.
    let without = Settings::new(&db.url())?;
    let ran = without.run(&["verify"]).await?;
    let not_looked_at = "Addresses of public links, sealed: 20. They are not looked at, because \
                         ZETTEL_SECRET_KEY is not set here.";
    ensure!(ran.code == 0 && ran.out.contains(not_looked_at), "{ran:?}");
    let server = without.start().await?;
    let owner = Person::signed_in(server.url(), &world.a.owner)?.member_of(world.a.id);
    ensure!(opens(&server, &second).await?, "the link is lost");
    let unread = shown(&owner, pages.root, &below.link).await?;
    ensure!(matches!(unread, ShownAddress::ShownOnce), "it was shown");
    // One that is made there can be copied again.
    let plain = make(&owner, pages.child, PublicReach::Page).await?;
    ensure!(plain.link.address == PublicLinkAddress::Kept);
    ensure!(opens(&server, &secret(&plain.address)?).await?);
    let made = secret(&plain.address)?;
    // Each server of this test is at a port of its own.
    let is_same = |asked: &ShownAddress| match asked {
        ShownAddress::Address { address } => secret(address).is_ok_and(|asked| asked == made),
        ShownAddress::ShownOnce => false,
    };
    let asked = shown(&owner, pages.child, &plain.link).await?;
    ensure!(is_same(&asked), "it was not kept");
    let log = server.log();
    ensure!(
        !log.contains(secret(&plain.address)?.expose()),
        "a secret is in the log"
    );
    let settings = server.settings().clone();
    server.stop().await?;
    let ran = settings.run(&["verify"]).await?;
    let plain_opens = "Addresses of public links, stored as they are: 1. All of them open.\n";
    ensure!(ran.code == 0 && ran.out.contains(plain_opens), "{ran:?}");

    // The server gets its key back: it shows both kinds, and all of them open.
    let ran = with_key.run(&["verify"]).await?;
    ensure!(
        ran.code == 0 && ran.out.contains(all_open) && ran.out.contains(plain_opens),
        "{ran:?}"
    );
    let server = with_key.clone().start().await?;
    let owner = Person::signed_in(server.url(), &world.a.owner)?.member_of(world.a.id);
    let asked = shown(&owner, pages.child, &plain.link).await?;
    ensure!(is_same(&asked), "it is lost with a key");
    server.stop().await?;

    // One address of each kind is damaged under the right key. No other key is asked for.
    let damage =
        "UPDATE public_links SET secret_sha256 = sha256(secret_sha256) WHERE id = $1::uuid";
    for link in [&below.link, &plain.link] {
        db.run(damage, &[&link.id.0.to_string()]).await?;
    }
    let ran = with_key.run(&["verify"]).await?;
    for (link, page, wrong) in [
        (&below.link, pages.root, "its address opens, and"),
        (
            &plain.link,
            pages.child,
            "its address is stored as it is, and",
        ),
    ] {
        let (link, page) = (link.id.0, page.0);
        let line =
            format!("Public link {link} of page {page}: {wrong} is not the one of the link.\n");
        ensure!(ran.code == 1 && ran.out.contains(&line), "{ran:?}");
    }
    ensure!(!ran.out.contains("Put the secret key"), "{ran:?}");
    db.close().await
}
