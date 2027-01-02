//! What somebody with a public link gets of previews and players: what was fetched for the people who write the
//! page, and the card of a player. Nothing is fetched because a visitor reads.

use zettel_api::{
    CreatedPublicLink, LinkHref, PublicContent, PublicInline, PublicLinkPreview, PublicMark,
    PublicPage, WebLink,
};

use super::life::site;
use super::*;
use crate::tenancy::{send, uri};

const NEVER_FETCHED: &str = "http://example.org/never-fetched";
const VIDEO: &str = "https://vimeo.com/76979871";

const WORDS: &str = "A site about a";

fn web(link: &str) -> WebLink {
    WebLink::try_from(link.to_owned()).unwrap()
}

/// A line that is these words, under a link.
fn line(words: &str, link: &str) -> PublicContent {
    let href = LinkHref::parse(link).unwrap();
    PublicContent::Paragraph {
        text: vec![PublicInline::Text {
            text: words.to_owned(),
            marks: vec![PublicMark::Link { href }],
        }],
    }
}

/// Of which nothing was fetched.
fn player() -> PublicContent {
    PublicContent::Embed {
        href: web(VIDEO),
        picture: None,
    }
}

#[tokio::test]
async fn a_visitor_reads_what_was_fetched_and_has_nothing_fetched() -> Result<()> {
    let stage = Stage::with_text(site).await?;
    let page = stage.pages.extended;
    let shown_as = |words: &str, link: &str, what: &str| format!("[{words}]({link} \"{what}\")");
    let text = [
        shown_as(WORDS, LINK, "preview"),
        shown_as(VIDEO, VIDEO, "embed"),
        shown_as(NEVER_FETCHED, NEVER_FETCHED, "preview"),
    ];
    let text = json!({ "mode": "append", "markdown": text.join("\n\n") });
    stage.write(page, text).await?;
    let found = stage.fetch(page, LINK).await?;
    let found = found.shown.context("nothing to show")?;
    let picture = found.picture.context("no picture")?;
    stage.until_read(page, 3).await?;
    let asked = stage.internet.requests().len();

    let link = format!("/pages/{}/public-links", page.0);
    let link = uri(&stage.world.a, &link);
    let settings = json!({ "name": null, "shows": "page", "ends_at": null });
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
                shown: card
            },
            // What is there the visitor's browser asks for, if they want it.
            player(),
            // Nothing was found behind it.
            line(NEVER_FETCHED, NEVER_FETCHED),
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

    // On a server that shows no previews, a visitor is shown none either: the card is its line, with the words
    // that somebody gave the link. The server that shows them still does, by the same database.
    let off = Config {
        link_previews: LinkPreviews::Off,
        ..Config::for_tests()
    };
    let off = AppState::new(Db::from_pool(stage.db.pool().clone()), off);
    let off = App::with_state(off);
    let read = off.call(Method::GET, &format!("/api/shared/{secret}"));
    let read: PublicPage = read.send().await?.json()?;
    let contents: Vec<_> = read.blocks.into_iter().map(|block| block.content).collect();
    let lines = [
        line(WORDS, LINK),
        player(),
        line(NEVER_FETCHED, NEVER_FETCHED),
    ];
    assert_eq!(contents, lines);
    // Nor its picture, for somebody who has kept the address of it: a file that is not shown.
    let kept = format!("/api/shared/{secret}{rest}");
    let kept = off.call(Method::GET, &kept).send().await?;
    assert_eq!(kept.status, StatusCode::NOT_FOUND);
    // The people of the workspace are shown none either, nor is a program of theirs: the page has no previews
    // there, and the picture is no file of it. Nothing is removed for that: where previews are on, both are there
    // as before.
    let member = &stage.world.a.member;
    let stored = stage.seen(member, page).await?;
    assert!(stored.iter().any(|it| it.href.as_str() == LINK));
    let list = off.call(Method::GET, &stage.address(page, "link-previews"));
    let list: LinkPreviewList = list.cookie(member).send().await?.json()?;
    assert_eq!((list.items, list.next), (Vec::new(), None));
    let theirs = stage.address(page, &format!("files/{}?disposition=inline", picture.0));
    let refused = off.call(Method::GET, &theirs).cookie(member).send().await?;
    assert_eq!(refused.refused_as()?, (404, ApiErrorCode::NotFound));
    assert_eq!(stage.seen(member, page).await?, stored);
    let given = stage.app.call(Method::GET, &theirs).cookie(member);
    assert_eq!(given.send().await?.status, StatusCode::OK);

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
