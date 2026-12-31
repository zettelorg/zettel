//! Exports of Zettel that somebody has written by hand, to get at what is not theirs.

use std::io::{Cursor, Write as _};

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{ImportStatus, ParentRef};
use zettel_test_support::fixtures::{Bodies, Comments, words};

use super::support::Stage;

fn id_text(number: u32) -> String {
    format!("00000000-0000-7000-8000-{number:012}")
}

/// An archive that somebody has written by hand: a page with the id `page` and these blocks and threads.
fn by_hand(page: &str, title: &str, (blocks, threads): (Value, Value)) -> Result<Vec<u8>> {
    let record = json!({
        "id": page, "path": "Page.md", "space_id": id_text(9), "parent_id": id_text(8), "placement": { "at": "child", "parent_id": id_text(8) }, "position": "a1",
        "title": title, "other_names": [], "icon": null, "tags": [],
        // Nobody can have made it before 1970, nor edited it in some year to come.
        "created_at": "1960-01-01T00:00:00Z", "updated_at": "2099-01-01T00:00:00Z", "files": [],
        "content": { "state": "whole", "blocks": blocks }, "threads": threads,
    });
    let manifest = json!({
        "format": "zettel-export", "version": 1, "doc_schema_version": 5, "app_version": "0.0.0",
        "exported_at": "2026-12-27T10:00:00Z", "content": "markdown", "exported": { "what": "workspace" },
        "workspace": { "id": id_text(1), "name": "Elsewhere" }, "spaces": [], "tags": [], "people": [],
        "counts": { "pages": 0, "files": 0, "file_bytes": 0 }, "left_out": [],
    });
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, json) in [
        (format!("zettel/pages/{page}.json"), record),
        ("zettel/export.json".to_owned(), manifest),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())?;
        zip.write_all(json.to_string().as_bytes())?;
    }
    Ok(zip.finish()?.into_inner())
}

/// **An id in a file is nobody's here.** Whoever writes the ids of things that they cannot open into a file reaches none of
/// them, changes none of them, and learns of none.
#[tokio::test]
async fn the_ids_of_somebody_else_in_a_file_are_nothing_here() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, pages) = (&stage.test_db, &stage.world.a, &stage.pages);
    let comments = Comments::new(db, a);
    let (secret, _) = comments
        .thread(pages.restricted, &a.member, &words("A secret"))
        .await?;
    let bodies = Bodies::new(db, a).await?;
    let file = bodies
        .file(
            pages.restricted,
            "salaries.png",
            ("image/png", b"\x89PNG secret"),
        )
        .await?;
    let theirs = "SELECT md5(string_agg(line, '' ORDER BY line)) FROM (
           SELECT p::text AS line FROM pages p WHERE title IN ('Salaries', 'Diary') UNION ALL
           SELECT f::text FROM files f UNION ALL SELECT t::text FROM comment_threads t UNION ALL
           SELECT c::text FROM comments c) all_of_it";
    let before = stage.texts(theirs).await?;

    let [page, user] = [pages.restricted.0, a.member.id.0].map(|id| id.to_string());
    let link = |href: String| json!([{ "type": "link", "href": href }, { "type": "comment", "thread_id": secret }]);
    let word = |text: &str, marks: Value| json!({ "type": "text", "text": text, "marks": marks });
    let block = |content: Value| json!({ "id": null, "indent": 0, "content": content });
    let blocks = json!([
        block(json!({ "type": "paragraph", "text": [
            word("page", link(format!("zettel:page/{}", pages.diary.0))),
            word("file", link(format!("zettel:file/{}", file.0))),
            { "type": "page_link", "page_id": pages.diary },
            { "type": "mention", "id": "m", "user_id": user },
        ] })),
        block(json!({ "type": "page_link", "page_id": pages.diary })),
        block(json!({ "type": "image", "file_id": file, "alt": "Theirs", "width": null })),
    ]);
    // The thread of somebody else, once more, and their words in it.
    let threads = json!([{
        "id": secret, "anchor": { "kind": "page" }, "status": { "state": "open" },
        "comments": [{
            "id": id_text(5), "said": { "kind": "text", "text": [word("I quit", json!([]))] },
            "by": { "kind": "person", "person": { "user_id": user, "display_name": "member-a" }, "through": null },
            "created_at": "2099-01-01T00:00:00Z", "edited_at": null,
        }],
    }]);
    // The admin can open neither the page nor the diary.
    let admin = &a.admin;
    let (import, report) = stage
        .ready(admin, by_hand(&page, "Mine", (blocks, threads))?)
        .await?;
    assert_eq!(report.importable, 1);
    let root = stage.started(admin, import, pages.closed.top()).await?;
    let done = stage.settled(admin, import).await?;
    let ImportStatus::Done { outcome, .. } = &done else {
        anyhow::bail!("{done:?}");
    };
    // Nothing says that these are there.
    assert_eq!((outcome.imported, outcome.existing), (1, 0));

    let new = "SELECT id::text FROM pages WHERE parent_id = $1::uuid";
    let new = db.texts(new, &[&root.0.to_string()]).await?;
    let [Some(new)] = &new[..] else {
        anyhow::bail!("{new:?}");
    };
    assert_ne!(*new, page);
    let times = "SELECT (created_at = '1970-01-01Z')::text || ' ' || (updated_at BETWEEN '2026-01-01Z' AND now())
                   FROM pages WHERE id = $1::uuid";
    assert_eq!(
        db.texts(times, &[new]).await?,
        [Some("true true".to_owned())]
    );
    let said = "SELECT blocks::text FROM page_projection WHERE page_id = $1::uuid";
    let said = db
        .texts(said, &[new])
        .await?
        .into_iter()
        .flatten()
        .next()
        .context("no text")?;
    for id in [
        &page,
        &user,
        &pages.diary.0.to_string(),
        &file.0.to_string(),
        &secret.0.to_string(),
    ] {
        assert!(!said.contains(id.as_str()), "{id} is in {said}");
    }
    for nothing in [
        "SELECT 1::text FROM page_link WHERE source_page_id = $1::uuid",
        "SELECT 1::text FROM files WHERE page_id = $1::uuid",
        "SELECT 1::text FROM page_mentions WHERE page_id = $1::uuid",
        "SELECT 1::text FROM notifications WHERE page_id = $1::uuid",
    ] {
        assert_eq!(db.texts(nothing, &[new]).await?.len(), 0, "{nothing}");
    }
    // What the file has others say, whoever brought it has said, now and not in some other year.
    let comment = "SELECT (c.author_id = i.created_by)::text || ' ' || (c.created_at <= now()) || ' ' || (c.body ->> 0)
                     FROM comments c, imports i WHERE c.page_id = $1::uuid";
    let comment = db
        .texts(comment, &[new])
        .await?
        .into_iter()
        .flatten()
        .next()
        .context("no comment")?;
    assert!(
        comment.starts_with("true true ") && comment.contains("member-a:"),
        "{comment}"
    );
    db.run(
        "DELETE FROM comment_threads WHERE page_id = $1::uuid",
        &[new],
    )
    .await?;
    assert_eq!(
        stage.texts(theirs).await?,
        before,
        "something of theirs is another one now"
    );
    stage.end().await
}

/// Whoever can open the place can open the pages, and nobody else, whatever the file is about.
#[tokio::test]
async fn an_import_never_opens_a_page_to_anybody() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, pages) = (&stage.test_db, &stage.world.a, &stage.pages);
    let zip = by_hand(&id_text(2), "Mine", (json!([]), json!([])))?;
    let grants = "SELECT md5(string_agg(g::text, '' ORDER BY g::text)) FROM access_grants g";
    let lists = "SELECT count(*)::text FROM access_lists";
    let before = (stage.texts(grants).await?, stage.count(lists).await?);
    let into = ParentRef::Page {
        page_id: pages.restricted,
    };
    let (import, _) = stage.ready(&a.member, zip).await?;
    let root = stage.started(&a.member, import, into).await?;
    stage.settled(&a.member, import).await?;
    let on = "SELECT DISTINCT access_list_id::text FROM pages WHERE id = $1::uuid OR parent_id = $1::uuid";
    let on = db.texts(on, &[&root.0.to_string()]).await?;
    assert_eq!(on, [Some(pages.restricted_list.0.to_string())]);
    assert_eq!(
        (stage.texts(grants).await?, stage.count(lists).await?),
        before
    );
    assert_eq!(
        stage
            .count("SELECT count(*)::text FROM public_links")
            .await?,
        0
    );
    stage.end().await
}
