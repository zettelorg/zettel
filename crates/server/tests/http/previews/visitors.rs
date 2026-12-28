//! What somebody with a public link gets of previews and players: what was fetched for the people who write the
//! page, and the link of a player. Nothing is fetched because a visitor reads.

use zettel_api::{CreatedPublicLink, PublicContent, PublicLinkPreview, PublicPage, WebLink};

use super::life::site;
use super::*;
use crate::tenancy::{send, uri};

const NEVER_FETCHED: &str = "http://example.org/never-fetched";
const VIDEO: &str = "https://vimeo.com/76979871";

fn web(link: &str) -> WebLink {
    WebLink::try_from(link.to_owned()).unwrap()
}

#[tokio::test]
async fn a_visitor_reads_what_was_fetched_and_has_nothing_fetched() -> Result<()> {
    let stage = Stage::with_text(site).await?;
    let page = stage.pages.extended;
    let shown_as = |link: &str, what: &str| format!("[{link}]({link} \"{what}\")");
    let text = [
        shown_as(LINK, "preview"),
        shown_as(VIDEO, "embed"),
        shown_as(NEVER_FETCHED, "preview"),
    ];
    let text = json!({ "mode": "append", "markdown": text.join("\n\n") });
    stage.write(page, text).await?;
    let found = stage.fetch(page, LINK).await?;
    let found = found.shown.context("nothing to show")?;
    let picture = found.picture.context("no picture")?;
    stage.until_read(page, 3).await?;
    let asked = stage.internet.requests().len();

    let link = format!("/pages/{}/public-link", page.0);
    let link = uri(&stage.world.a, &link);
    let settings = json!({ "shows": "page", "ends_at": null });
    let owner = &stage.world.a.owner;
    let made = send(&stage.app, owner, Method::POST, &link, settings).await?;
    ensure!(made.status == StatusCode::CREATED, "{made:?}");
    let made: CreatedPublicLink = made.json()?;
    let (_, secret) = made
        .address
        .expose()
        .rsplit_once('/')
        .context("no secret")?;
    let visit = async |rest: &str| -> Result<Answer> {
        let uri = format!("/api/shared/{secret}{rest}");
        stage.app.call(Method::GET, &uri).send().await
    };

    let read: PublicPage = visit("").await?.json()?;
    let contents: Vec<_> = read.blocks.into_iter().map(|block| block.content).collect();
    let card = PublicLinkPreview {
        title: found.title,
        description: found.description,
        host: found.host,
        picture: Some(picture),
    };
    assert_eq!(
        contents,
        [
            PublicContent::LinkPreview {
                href: web(LINK),
                shown: Some(card)
            },
            // Its link and nothing else: a visitor's page draws no player.
            PublicContent::Embed { href: web(VIDEO) },
            PublicContent::LinkPreview {
                href: web(NEVER_FETCHED),
                shown: None
            },
        ]
    );
    // The picture is no file of the page, and comes from this server by the link.
    assert_eq!(read.files, []);
    let rest = format!("/pages/{}/files/{}?disposition=inline", page.0, picture.0);
    let served = visit(&rest).await?;
    assert_eq!((served.status, &served.body[..]), (StatusCode::OK, PNG));
    assert_eq!(served.headers[header::CONTENT_TYPE], "image/png");
    assert_eq!(served.headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");

    // No visitor has the server ask another site for anything, and there is no way for one to ask.
    let ask = format!("/api/shared/{secret}/pages/{}/link-previews", page.0);
    let ask = stage.app.call(Method::POST, &ask);
    let ask = ask.json(json!({ "href": NEVER_FETCHED }).to_string());
    assert_eq!(ask.send().await?.status, StatusCode::NOT_FOUND);
    assert_eq!(stage.internet.requests().len(), asked);

    // The card becomes a line of text again, and its picture is no longer a visitor's.
    let line = format!("Read [this]({LINK}) first.");
    let line = json!({ "mode": "replace", "markdown": line, "expected": null });
    stage.write(page, line).await?;
    stage.until_read(page, 1).await?;
    let read: PublicPage = visit("").await?.json()?;
    let is_line = |content: &PublicContent| matches!(content, PublicContent::Paragraph { .. });
    assert!(read.blocks.iter().all(|block| is_line(&block.content)));
    assert_eq!(visit(&rest).await?.status, StatusCode::NOT_FOUND);
    // The people of the workspace still have it: the link is in the text.
    let rest = format!("files/{}?disposition=inline", picture.0);
    let theirs = stage.app.call(Method::GET, &stage.address(page, &rest));
    let theirs = theirs.cookie(&stage.world.a.member).send().await?;
    assert_eq!(theirs.status, StatusCode::OK);
    stage.close().await
}
