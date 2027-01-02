//! Files that the server fetches itself. Where it may go is tested in `crates/fetch`, and what makes a file of bytes in
//! `crates/db/tests/db/files`.

use std::net::SocketAddr;

use anyhow::Result;
use axum::http::{Method, StatusCode};
use serde_json::json;
use zettel_api::{ApiErrorCode, ChangeKey, FileKind, Made, UploadedFile};
use zettel_fetch_mock::Reply;
use zettel_server::{Config, LinkPreviews};
use zettel_test_support::until;

use super::support::PNG;
use super::web::{Web, held};
use crate::support::{App, config};

const BAD: (u16, ApiErrorCode) = (400, ApiErrorCode::BadRequest);

#[tokio::test]
async fn a_file_is_on_its_page_as_it_is_on_the_web() -> Result<()> {
    let web = Web::new(|path| match path {
        "/pictures/map.png" => Reply::ok("text/html", PNG),
        "/latest" => Reply::to("/files/plan%202.pdf?v=1"),
        "/named" => {
            let name = "content-disposition: attachment; filename*=UTF-8''%C3%9Cbersicht.txt\r\n";
            Reply::chunked(name, "hello")
        }
        _ => Reply::ok("application/pdf", b"%PDF-1.7 and so on"),
    })
    .await?;
    let page = web.pages.child;
    let before = web.text(page).await?;
    for (url, called, name, kind, size) in [
        // Whatever its server says, the bytes say what it is.
        (
            "pictures/map.png",
            None,
            "map.png",
            FileKind::Image,
            PNG.len(),
        ),
        ("latest", None, "plan 2.pdf", FileKind::Document, 18),
        // Its server does not say how large it is.
        ("named", None, "Übersicht.txt", FileKind::Document, 5),
        ("named", Some("a/b.txt"), "a_b.txt", FileKind::Document, 5),
    ] {
        let mut body = json!({ "url": format!("http://example.org/{url}") });
        if let Some(called) = called {
            body["name"] = json!(called);
        }
        let file = web.fetched(&body).await?;
        let found = (file.name.as_str(), file.kind, file.size_bytes as usize);
        assert_eq!(found, (name, kind, size), "{url}");
        let sign = if kind == FileKind::Image { "!" } else { "" };
        let start = format!("{sign}[");
        assert!(file.markdown.starts_with(&start), "{}", file.markdown);
        assert!(
            file.markdown
                .contains(&format!("(zettel:file/{})", file.id.0))
        );
        let address = web.address(page, &format!("files/{}", file.id.0));
        let got = web.app.call(Method::GET, &address);
        let got = got.cookie(&web.world.a.member).send().await?;
        assert_eq!(got.body.len(), size, "{url}");
    }
    // Nobody has asked for it to be shown.
    assert_eq!(web.text(page).await?, before);
    // The room of a file whose size nobody knew is that of its bytes, and all others gave theirs back.
    let counted = "SELECT count(*)::text FROM blobs
                    WHERE state <> 'ready' OR (size_bytes = 5 AND charged_bytes % 65536 <> 0) OR charged_bytes > 200000";
    assert_eq!(web.db.texts(counted, &[]).await?, [Some("0".to_owned())]);
    web.close().await
}

/// Each says what is wrong in words, about the field that has to change, and leaves nothing behind.
#[tokio::test]
async fn whoever_asks_hears_why_nothing_came() -> Result<()> {
    let web = Web::new(|path| match path {
        "/gone" => Reply::Bytes(b"HTTP/1.1 404 Not Found\r\n\r\n".to_vec()),
        "/private" => Reply::Bytes(b"HTTP/1.1 403 Forbidden\r\n\r\n".to_vec()),
        "/round" => Reply::to("/round"),
        "/inside" => Reply::to("http://10.0.0.1/a.png"),
        "/half" => Reply::Bytes(b"HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\nhalf".to_vec()),
        "/unsaid" => Reply::Bytes(b"HTTP/1.1 200 OK\r\n\r\nhalf".to_vec()),
        "/blob/a.png" => Reply::html("<!doctype html><title>a.png</title>"),
        _ => Reply::Bytes(b"220 mail ESMTP\r\n".to_vec()),
    })
    .await?;
    web.internet
        .name("inside.example.org", &[&["10.0.0.1".parse()?]]);
    let inside: SocketAddr = "10.0.0.1:80".parse()?;
    web.internet.site(inside, |_| Reply::ok("image/png", PNG));
    let (member, page) = (&web.world.a.member, web.pages.child);
    // All at once: an address that comes to nothing takes some seconds, whatever the reason. One waits for that, and the others
    // are told to ask again.
    let asked = [
        ("http://example.org/gone", "answered with 404"),
        ("http://example.org/private", "not for everybody"),
        ("http://example.org/round", "without an end"),
        ("http://example.org/inside", "private network"),
        ("http://inside.example.org/", "private network"),
        ("http://127.0.0.1/", "private network"),
        ("http://example.org/half", "stopped coming"),
        ("http://example.org/unsaid", "where the file ends"),
        ("http://example.org/blob/a.png", "this is a web page"),
        ("http://example.org/mail", "nothing answers"),
        ("http://nobody.example.org/", "private network"),
        ("http://example.org:6379/", "usual port"),
    ];
    let answers = asked.map(async |(url, _)| {
        let (body, key) = (json!({ "url": url, "show": true }), ChangeKey::generate());
        loop {
            let told = web.fetch(member, page, &body, key).await?;
            if told.refused_as()? != (429, ApiErrorCode::StillFetching) {
                return anyhow::Ok(told);
            }
        }
    });
    let answers = futures_util::future::try_join_all(answers).await?;
    for ((url, words), refused) in asked.into_iter().zip(answers) {
        assert_eq!(refused.refused_as()?, BAD, "{url}");
        let error = refused.error()?;
        assert_eq!(error.field.as_deref(), Some("url"), "{url}");
        assert!(error.message.contains(words), "{url}: {}", error.message);
        assert_eq!(error.made, None);
    }
    assert!(!web.internet.connected().contains(&inside));
    assert!(web.files(page).await?.is_empty());
    let left = "SELECT id::text FROM blobs WHERE state = 'uploading'";
    until("the room is given back", async || {
        Ok(web.db.texts(left, &[]).await?.is_empty())
    })
    .await?;
    web.close().await
}

/// Whether or not the other server says how large it is.
#[tokio::test]
async fn a_file_is_as_large_as_an_upload_may_be() -> Result<()> {
    const MIB: usize = 1 << 20;
    let web = Web::new(|path| {
        let (kind, size) = path.rsplit_once('/').unwrap();
        let content = vec![7; size.parse().unwrap()];
        match kind {
            "/said" => Reply::ok("application/zip", content),
            _ => Reply::chunked("", content),
        }
    })
    .await?;
    let limit = "UPDATE instance_settings SET max_file_bytes = 3145728";
    web.db.run(limit, &[]).await?;
    let (member, page) = (&web.world.a.member, web.pages.child);
    let fetch = async |kind: &str, size: usize| {
        let body = json!({ "url": format!("http://example.org/{kind}/{size}") });
        web.fetch(member, page, &body, ChangeKey::generate()).await
    };
    for kind in ["said", "unsaid"] {
        for size in [0, MIB, 3 * MIB] {
            let fits = fetch(kind, size).await?;
            assert_eq!(fits.status, StatusCode::CREATED, "{kind} {size}: {fits:?}");
        }
        let too_large = fetch(kind, 3 * MIB + 1).await?;
        let expected = (413, ApiErrorCode::PayloadTooLarge);
        assert_eq!(too_large.refused_as()?, expected, "{kind}");
        assert_eq!(too_large.error()?.field.as_deref(), Some("url"));
    }
    // Room for two MiB more, and no more than that.
    let room = "UPDATE instance_settings SET workspace_quota_bytes = 2097152 +
                       (SELECT sum(charged_bytes) FROM blobs WHERE state = 'ready')";
    until("the room of the others is given back", async || {
        let left = "SELECT id::text FROM blobs WHERE state = 'uploading'";
        Ok(web.db.texts(left, &[]).await?.is_empty())
    })
    .await?;
    web.db.run(room, &[]).await?;
    for kind in ["said", "unsaid"] {
        let full = fetch(kind, 2 * MIB + 1).await?;
        let expected = (413, ApiErrorCode::QuotaExceeded);
        assert_eq!(full.refused_as()?, expected, "{kind}");
    }
    until("a file fits that needs all of it", async || {
        Ok(fetch("unsaid", 2 * MIB).await?.status == StatusCode::CREATED)
    })
    .await?;
    web.close().await
}

/// It is the same work of the server as for previews, so whoever turns that off has turned off both.
#[tokio::test]
async fn a_server_that_fetches_nothing_says_so() -> Result<()> {
    let web = Web::new(|_| Reply::ok("image/png", PNG)).await?;
    let off = Config {
        link_previews: LinkPreviews::Off,
        ..config()
    };
    let app = App::with_config(&web.db, off);
    let address = web.address(web.pages.child, "files/fetch");
    let body = json!({ "url": "http://example.org/a.png" }).to_string();
    let call = |who| {
        app.call(Method::POST, &address)
            .cookie(who)
            .json(body.clone())
    };
    let refused = call(&web.world.a.member).send().await?;
    assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));
    let message = refused.error()?.message;
    assert!(message.contains("fetches nothing") && message.contains("`content`"));
    // Somebody who may not write there learns nothing of it.
    let stranger = call(&web.world.outsider).send().await?;
    assert_eq!(stranger.refused_as()?, (404, ApiErrorCode::NotFound));
    assert!(web.internet.connected().is_empty());
    web.close().await
}

#[tokio::test]
async fn whoever_may_not_write_has_nothing_fetched() -> Result<()> {
    let web = Web::new(|_| Reply::ok("image/png", PNG)).await?;
    let a = &web.world.a;
    let body = json!({ "url": "http://example.org/a.png" });
    for (who, page, expected) in [
        (&a.guest, web.pages.extended, (403, ApiErrorCode::Forbidden)),
        (&a.guest, web.pages.child, (404, ApiErrorCode::NotFound)),
        (
            &a.member,
            web.pages.trashed,
            (409, ApiErrorCode::PageTrashed),
        ),
    ] {
        let refused = web.fetch(who, page, &body, ChangeKey::generate()).await?;
        assert_eq!(refused.refused_as()?, expected);
    }
    assert!(web.internet.connected().is_empty());
    web.close().await
}

/// Somebody can want a page of the web as a file, and says so with its name.
#[tokio::test]
async fn a_page_of_the_web_is_a_file_if_it_is_called_one() -> Result<()> {
    const PAGE: &str = "<!doctype html><title>Soup</title>";
    let web = Web::new(|_| Reply::html(PAGE)).await?;
    for body in [
        json!({ "url": "http://example.org/soup.HTML" }),
        json!({ "url": "http://example.org/soup", "name": "soup.html" }),
    ] {
        let file = web.fetched(&body).await?;
        assert_eq!(file.size_bytes as usize, PAGE.len());
    }
    web.close().await
}

/// A program gives up after a while and asks again, with a name of its own for each time. It gets the one file that is on its
/// way, and so does whoever asks a third time because that answer was lost.
#[tokio::test]
async fn whoever_asks_again_waits_for_the_file_that_is_coming() -> Result<()> {
    let (goes_on, reply) = held();
    let web = Web::new(reply).await?;
    let (member, page) = (&web.world.a.member, web.pages.child);
    let body = json!({ "url": "http://example.org/notes.txt", "show": true });
    web.give_up(page, &body, ChangeKey::generate()).await?;

    let key = ChangeKey::generate();
    let let_go = async {
        web.until_waiting(1).await?;
        goes_on.add_permits(1);
        anyhow::Ok(())
    };
    let (second, ()) = tokio::try_join!(web.fetch(member, page, &body, key), let_go)?;
    assert_eq!(second.status, StatusCode::CREATED, "{second:?}");
    let file: UploadedFile = second.json()?;
    let third = web.fetch(member, page, &body, key).await?;
    assert_eq!(third.refused_as()?, (409, ApiErrorCode::AlreadyDone));
    let made = Some(Made::File { file_id: file.id });
    assert_eq!(third.error()?.made, made);

    assert_eq!(web.internet.requests().len(), 1);
    assert_eq!(web.files(page).await?, ["notes.txt"]);
    let text = web.text(page).await?;
    assert_eq!(text.matches(&file.markdown).count(), 1, "{text}");
    web.close().await
}

/// The file comes after its request was given up and before the next one. Once somebody has heard of it, the same request is
/// a wish for another one.
#[tokio::test]
async fn a_file_that_came_while_nobody_waited_is_there_for_whoever_asks_again() -> Result<()> {
    let (goes_on, reply) = held();
    let web = Web::new(reply).await?;
    let (member, page) = (&web.world.a.member, web.pages.child);
    let body = json!({ "url": "http://example.org/notes.txt" });
    web.give_up(page, &body, ChangeKey::generate()).await?;
    goes_on.add_permits(2);
    until("the file is on the page", async || {
        Ok(web.files(page).await?.len() == 1)
    })
    .await?;
    let ask = async || {
        let answer = web.fetch(member, page, &body, ChangeKey::generate());
        answer.await?.json::<UploadedFile>()
    };
    let first = ask().await?;
    assert_eq!(web.files(page).await?.len(), 1);
    assert_eq!(web.internet.requests().len(), 1);
    let other = ask().await?;
    assert_ne!(first.id, other.id);
    assert_eq!(web.files(page).await?.len(), 2);
    assert_eq!(web.internet.requests().len(), 2);
    web.close().await
}

/// One request of an account waits for its file. The others are not refused: they hear that theirs is coming, and it comes
/// once.
#[tokio::test]
async fn whoever_finds_another_one_waiting_hears_soon_that_the_file_is_coming() -> Result<()> {
    let (goes_on, reply) = held();
    let web = Web::new(reply).await?;
    let (member, page) = (&web.world.a.member, web.pages.child);
    let bodies = [1, 2].map(|it| json!({ "url": format!("http://example.org/{it}.txt") }));
    let ask = async |body| web.fetch(member, page, body, ChangeKey::generate()).await;
    let meanwhile = async {
        web.until_waiting(1).await?;
        let told = ask(&bodies[1]).await?;
        assert_eq!(told.refused_as()?, (429, ApiErrorCode::StillFetching));
        let message = told.error()?.message;
        assert!(message.contains("send the same request again"), "{message}");
        goes_on.add_permits(bodies.len());
        anyhow::Ok(())
    };
    let (first, ()) = tokio::try_join!(ask(&bodies[0]), meanwhile)?;
    assert_eq!(first.status, StatusCode::CREATED, "{first:?}");
    let second = ask(&bodies[1]).await?;
    assert_eq!(second.status, StatusCode::CREATED, "{second:?}");
    assert_eq!(web.internet.requests().len(), 2);
    assert_eq!(web.files(page).await?.len(), 2);
    web.close().await
}

/// Two ask for the same, as a model does twice. The second one hears that the file is coming, and does as it is told once the
/// first one has the file: it gets that one, by its old name and by a new one.
#[tokio::test]
async fn whoever_is_told_to_ask_again_gets_the_file_that_came_meanwhile() -> Result<()> {
    let (goes_on, reply) = held();
    let web = Web::new(reply).await?;
    let (member, page) = (&web.world.a.member, web.pages.child);
    let body = json!({ "url": "http://example.org/1.txt" });
    let ask = async |key| web.fetch(member, page, &body, key).await;
    let own = ChangeKey::generate();
    let meanwhile = async {
        web.until_waiting(1).await?;
        let told = ask(own).await?;
        assert_eq!(told.refused_as()?, (429, ApiErrorCode::StillFetching));
        goes_on.add_permits(1);
        anyhow::Ok(())
    };
    let (first, ()) = tokio::try_join!(ask(ChangeKey::generate()), meanwhile)?;
    let first = first.json::<UploadedFile>()?;
    for key in [own, ChangeKey::generate()] {
        assert_eq!(ask(key).await?.json::<UploadedFile>()?.id, first.id);
    }
    assert_eq!(web.internet.requests().len(), 1);
    assert_eq!(web.files(page).await?.len(), 1);
    web.close().await
}

/// The file has come and is being stored when somebody has waited long enough. What they hear is what the server knows, and not
/// that nobody knows whether their change was made.
#[tokio::test]
async fn whoever_waits_while_the_file_is_stored_hears_that_it_is_coming() -> Result<()> {
    let web = Web::new(|_| Reply::ok("text/plain", b"notes")).await?;
    let (member, page) = (&web.world.a.member, web.pages.child);
    web.db.shut_door().await?;
    for sql in [
        "CREATE FUNCTION wait_to_store() RETURNS trigger LANGUAGE plpgsql
         AS $$ BEGIN PERFORM wait_at_door(); RETURN NEW; END $$",
        "CREATE TRIGGER wait_to_store BEFORE INSERT ON files
         FOR EACH ROW EXECUTE FUNCTION wait_to_store()",
    ] {
        web.db.run(sql, &[]).await?;
    }
    let (body, key) = (
        json!({ "url": "http://example.org/1.txt" }),
        ChangeKey::generate(),
    );
    let ask = async || web.fetch(member, page, &body, key).await;
    let meanwhile = async {
        web.db.until_at_door(1).await?;
        let told = ask().await?;
        web.db.open_door().await?;
        anyhow::Ok(told)
    };
    let (first, told) = tokio::try_join!(ask(), meanwhile)?;
    assert_eq!(told.refused_as()?, (429, ApiErrorCode::StillFetching));
    let first = first.json::<UploadedFile>()?;
    let again = ask().await?;
    assert_eq!(again.refused_as()?, (409, ApiErrorCode::AlreadyDone));
    let made = Some(Made::File { file_id: first.id });
    assert_eq!(again.error()?.made, made);
    assert_eq!(web.files(page).await?.len(), 1);
    web.close().await
}

/// Three servers that say nothing keep the places for fetches. The files that somebody sends have others.
#[tokio::test]
async fn slow_servers_keep_nobody_from_uploading() -> Result<()> {
    let (goes_on, reply) = held();
    let web = Web::new(reply).await?;
    let (member, page) = (&web.world.a.member, web.pages.child);
    let bodies = [1, 2, 3, 4].map(|it| json!({ "url": format!("http://example.org/{it}.txt") }));
    let ask = async |body| web.fetch(member, page, body, ChangeKey::generate()).await;
    let fetches = futures_util::future::try_join_all(bodies.iter().map(&ask));
    let meanwhile = async {
        until("three are asked", async || {
            Ok(web.internet.requests().len() == 3)
        })
        .await?;
        let address = web.address(page, "files?name=map.png");
        let sent = web.app.call(Method::POST, &address).cookie(member);
        let sent = sent.bytes(PNG).key(ChangeKey::generate()).send().await?;
        assert_eq!(sent.status, StatusCode::CREATED, "{sent:?}");
        // The fourth asks once one of the others is through, and its answer lies nowhere until then.
        assert_eq!(web.internet.requests().len(), 3);
        goes_on.add_permits(bodies.len());
        anyhow::Ok(())
    };
    let (fetched, ()) = tokio::try_join!(fetches, meanwhile)?;
    for (body, answer) in bodies.iter().zip(fetched) {
        let answer = if answer.status == StatusCode::CREATED {
            answer
        } else {
            assert_eq!(answer.refused_as()?, (429, ApiErrorCode::StillFetching));
            ask(body).await?
        };
        assert_eq!(answer.status, StatusCode::CREATED, "{answer:?}");
    }
    assert_eq!(web.internet.requests().len(), 4);
    assert_eq!(web.files(page).await?.len(), 5);
    web.close().await
}
