//! What the server reads for its index.

use anyhow::{Context as _, Result};
use zettel_api::{CommentBody, PageId};
use zettel_db::search::PageToIndex;
use zettel_test_support::fixtures::{Comments, words};
use zettel_text::SEARCHED_TEXT;

use super::{Library, sorted};

const TEXT: usize = 16 << 20;

#[tokio::test]
async fn an_index_gets_everything_about_a_live_page_and_the_ids_of_the_others() -> Result<()> {
    let library = Library::new().await?;
    let (stage, p) = (&library.stage, &library.stage.pages);
    let (db, workspace) = (&stage.db, stage.world.a.id);
    library.write(p.child, &["First line", "second"]).await?;
    let elsewhere = PageId::generate();
    let asked = [p.child, p.trashed, elsewhere, p.diary];
    let read = db.pages_to_index(workspace, &asked, TEXT).await?;
    assert_eq!(sorted(read.gone.clone()), sorted([p.trashed, elsewhere]));
    assert_eq!(read.left, []);
    let ids = read.pages.iter().map(|page| page.id);
    assert_eq!(sorted(ids), sorted([p.child, p.diary]));
    let child = read.pages.iter().find(|page| page.id == p.child);
    let PageToIndex {
        list,
        space,
        author,
        tags,
        title,
        names,
        text,
        version,
        parent,
        ..
    } = child.unwrap().clone();
    assert_eq!((list, space), (p.team.list, p.team.id));
    assert_eq!(author, Some(stage.world.a.owner.id));
    assert_eq!(parent, Some(p.root));
    let mut expected = [library.tags.read_me, library.tags.internal];
    expected.sort_unstable();
    let (ids, names_of_tags): (Vec<_>, Vec<_>) = tags.into_iter().unzip();
    assert_eq!(ids, expected);
    let known = db.tags(&stage.member).await?;
    for (id, name) in ids.iter().zip(names_of_tags) {
        let tag = known.iter().find(|tag| tag.id == *id);
        assert_eq!(tag.map(|tag| tag.name.as_str()), Some(name.as_str()));
    }
    assert_eq!((title.as_str(), names.len()), ("Budget", 0));
    let lines: Vec<_> = text.lines().map(|line| line.text).collect();
    assert_eq!(lines, ["First line", "second"]);

    let versions = db.search_versions(workspace, None).await?;
    assert!(versions.contains(&(p.child, version, p.team.list)));
    let live = library.all().into_iter();
    let live = live.filter(|page| ![p.trashed, p.trashed_child].contains(page));
    let ids: Vec<PageId> = versions.iter().map(|(page, ..)| *page).collect();
    assert_eq!(ids, sorted(live), "in the order of their ids");
    let last = ids.last().copied();
    assert_eq!(db.search_versions(workspace, last).await?, []);
    assert!(db.all_workspaces().await?.contains(&workspace));
    let mut lists = db
        .lists_of(workspace, &[p.child, p.trashed, elsewhere])
        .await?;
    lists.sort_by_key(|(page, _)| *page != p.child);
    assert_eq!(lists[0], (p.child, Some(p.team.list)));
    assert!(lists.len() == 3 && lists[1..].iter().all(|(_, list)| list.is_none()));
    // In another workspace there is no such page.
    let other = db.pages_to_index(stage.world.b.id, &asked, TEXT).await?;
    assert_eq!((other.pages.len(), other.gone.len()), (0, asked.len()));
    library.stage.close().await
}

/// Whoever can read a page reads what people say about it, but for a thread that is not there yet.
#[tokio::test]
async fn an_index_gets_what_people_say_about_a_page() -> Result<()> {
    let library = Library::new().await?;
    let (stage, page) = (&library.stage, library.stage.pages.child);
    let (db, a) = (&stage.db, &stage.world.a);
    let comments = Comments::new(&stage.test_db, a);
    let (thread, _) = comments
        .thread(page, &a.owner, &words("Who has the key?"))
        .await?;
    comments
        .answer((page, thread), &a.member, &words("It is on the hook."))
        .await?;
    let (hidden, _) = comments
        .thread(page, &a.owner, &words("Not there yet"))
        .await?;
    let placing = "UPDATE comment_threads SET anchor = 'placing' WHERE id = $1::uuid";
    stage.test_db.run(placing, &[&hidden.0.to_string()]).await?;
    let said = async || {
        let read = db.pages_to_index(a.id, &[page], TEXT).await?;
        let page = read.pages.into_iter().next();
        anyhow::Ok(page.map(|page| (page.version, page.comments)))
    };
    let (before, lines) = said().await?.context("no page")?;
    assert_eq!(lines, ["Who has the key?", "It is on the hook."]);
    let shown = db.said_about(&stage.member, &[page]).await?;
    assert_eq!(shown.len(), 2);
    assert_eq!(
        db.said_about(&stage.member, &[stage.pages.trashed]).await?,
        []
    );

    // Whoever says more has the page read again.
    let more = CommentBody::try_from(words("Which hook?"))?;
    db.add_comment(&stage.member, (page, thread), &more).await?;
    let (after, lines) = said().await?.context("no page")?;
    assert_ne!(after, before);
    assert_eq!(lines.len(), 3);
    // One that is damaged takes nothing from the page, nor from the others.
    let damage = "UPDATE comments SET body = '[7]' WHERE id = (SELECT id FROM comments WHERE thread_id = $1::uuid ORDER BY id LIMIT 1)";
    stage.test_db.run(damage, &[&thread.0.to_string()]).await?;
    let (_, lines) = said().await?.context("no page")?;
    assert_eq!(lines, ["It is on the hook.", "Which hook?"]);
    assert_eq!(db.said_about(&stage.member, &[page]).await?.len(), 2);
    library.stage.close().await
}

/// People can say far more about a page than an index takes. The text comes first, and then the newest comments.
#[tokio::test]
async fn an_index_gets_as_many_comments_as_have_room() -> Result<()> {
    let library = Library::new().await?;
    let (stage, p) = (&library.stage, &library.stage.pages);
    let (db, a) = (&stage.db, &stage.world.a);
    let comments = Comments::new(&stage.test_db, a);
    let fill = "INSERT INTO comments (workspace_id, id, page_id, thread_id, author_id, body)
                SELECT $1::uuid, uuidv7(), $2::uuid, $3::uuid, $4::uuid,
                       jsonb_build_array(jsonb_build_object(
                         'type', 'text', 'text', rpad(n || ' ', 2000, 'x'), 'marks', '[]'::jsonb))
                  FROM generate_series(1, 5000) n";
    for page in [p.child, p.diary] {
        library.write(page, &["x"]).await?;
        let (thread, _) = comments.thread(page, &a.owner, &words("The first")).await?;
        let ids = [a.id.0, page.0, thread.0, a.owner.id.0].map(|id| id.to_string());
        let ids = ids.each_ref().map(String::as_str);
        stage.test_db.run(fill, &ids).await?;
    }
    let numbers = async || {
        let read = db.pages_to_index(a.id, &[p.child], TEXT).await?;
        let page = read.pages.into_iter().next().context("no page")?;
        assert!(!page.has_all_comments);
        let first = page.comments.iter().map(|said| said.split(' ').next());
        anyhow::Ok(
            first
                .map(|number| number.unwrap().parse())
                .collect::<Result<Vec<u32>, _>>()?,
        )
    };
    let newest = numbers().await?;
    let most = SEARCHED_TEXT / 2_000;
    assert!(
        (most * 9 / 10..=most).contains(&newest.len()),
        "{}",
        newest.len()
    );
    let begin = 5_001 - u32::try_from(newest.len())?;
    assert!(
        newest.iter().copied().eq(begin..=5_000),
        "the newest, in order"
    );

    // They count like a text, so two such pages do not come at once.
    let read = db
        .pages_to_index(a.id, &[p.child, p.diary], SEARCHED_TEXT / 2)
        .await?;
    assert_eq!((read.pages.len(), read.left.len()), (1, 1));

    let long = "UPDATE page_projection SET search_text = repeat('0123456789abcde ', $2::int / 16)
                 WHERE page_id = $1::uuid";
    let child = p.child.0.to_string();
    let half = (SEARCHED_TEXT / 2).to_string();
    stage.test_db.run(long, &[&child, &half]).await?;
    assert!(numbers().await?.len() <= most / 2);
    let all = SEARCHED_TEXT.to_string();
    stage.test_db.run(long, &[&child, &all]).await?;
    assert_eq!(numbers().await?, [0_u32; 0]);
    library.stage.close().await
}

/// Its rows are still there for a while. No index gets them, also after the server was started again.
#[tokio::test]
async fn an_index_gets_nothing_of_a_deleted_workspace() -> Result<()> {
    let library = Library::new().await?;
    let (stage, page) = (&library.stage, library.stage.pages.child);
    let (db, workspace) = (&stage.db, stage.world.a.id);
    assert_eq!(
        db.pages_to_index(workspace, &[page], TEXT)
            .await?
            .pages
            .len(),
        1
    );
    let delete = "UPDATE workspaces SET deleted_at = now() WHERE id = $1::uuid";
    stage
        .test_db
        .run(delete, &[&workspace.0.to_string()])
        .await?;

    let left = db.all_workspaces().await?;
    assert!(!left.contains(&workspace) && left.contains(&stage.world.b.id));
    assert_eq!(db.search_versions(workspace, None).await?, []);
    let read = db.pages_to_index(workspace, &[page], TEXT).await?;
    assert!(read.pages.is_empty() && read.left.is_empty());
    assert_eq!(read.gone, [page]);
    library.stage.close().await
}

/// Two texts of 10 MB do not come at once, and one that is alone does whatever its length.
#[tokio::test]
async fn as_much_text_is_read_at_once_as_has_room() -> Result<()> {
    let library = Library::new().await?;
    let (stage, p) = (&library.stage, &library.stage.pages);
    let long = "UPDATE page_projection SET search_text = repeat('0123456789abcde ', $2::int / 16)
                 WHERE page_id = $1::uuid";
    let pages = [p.root, p.child, p.diary];
    for (page, bytes) in pages.iter().zip(["10000000", "10000000", "20000000"]) {
        library.write(*page, &["x"]).await?;
        stage
            .test_db
            .run(long, &[&page.0.to_string(), bytes])
            .await?;
    }
    let mut left = sorted(pages);
    let mut turns = Vec::new();
    while !left.is_empty() {
        let read = stage
            .db
            .pages_to_index(stage.world.a.id, &left, TEXT)
            .await?;
        assert_eq!(read.gone, []);
        turns.push(read.pages.len());
        for (page, list) in &read.left {
            let on = stage.db.lists_of(stage.world.a.id, &[*page]).await?;
            assert_eq!(on, [(*page, Some(*list))]);
        }
        left = read.left.into_iter().map(|(page, _)| page).collect();
        assert!(turns.len() <= 3, "it does not end: {turns:?}");
    }
    assert_eq!(turns.iter().sum::<usize>(), 3);
    assert!(turns.len() > 1, "{turns:?}");
    library.stage.close().await
}
