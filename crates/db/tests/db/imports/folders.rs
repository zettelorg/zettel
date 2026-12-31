//! Folders of notes, which have no ids: when one is the same as an earlier one, and who says so.

use anyhow::{Context as _, Result, bail};
use zettel_api::{
    AccessLevel, ApiErrorCode, EarlierFolder, EarlierFolderChoice, Grantee, ImportId, ImportStatus,
    ItemOrdinal, PageId, PublicConsent, PublicReach, StartImport, UnlinkedChoice,
};
use zettel_db::imports::{NewItem, NewItemState, ReadNote};
use zettel_test_support::fixtures::{Actor, PublicLinks, Tree};

use super::support::{Stage, into, note, read_note, with_files};
use crate::tenancy::code;

use EarlierFolderChoice::{AsNew, GoOn};

/// A note that says something, which is another thing for another number.
fn says(ordinal: u32, path: &str, parent: Option<u32>, what: i64) -> NewItem {
    NewItem {
        source_sum: Some((what << 32) | 7),
        ..note(ordinal, path, parent)
    }
}

/// One that says nothing, as a folder.
fn empty(ordinal: u32, path: &str) -> NewItem {
    NewItem {
        source_sum: path.ends_with(".md").then_some(0),
        ..note(ordinal, path, None)
    }
}

/// So many notes, of which those in `changed` say something else than the first time.
fn notes(count: u32, changed: std::ops::Range<u32>) -> Vec<NewItem> {
    let one = |at: u32| {
        says(
            at,
            &format!("/{at}.md"),
            None,
            if changed.contains(&at) { 2 } else { 1 },
        )
    };
    (0..count).map(one).collect()
}

/// An import of these notes. Each is to have another page than in any other import.
async fn ready(stage: &Stage, who: &Actor, items: &[NewItem]) -> Result<ImportId> {
    let read: Vec<_> = items.iter().map(read_note).collect();
    ready_from(stage, who, (items, &read)).await
}

async fn ready_from(
    stage: &Stage,
    who: &Actor,
    (items, read): (&[NewItem], &[ReadNote]),
) -> Result<ImportId> {
    let mut items = items.to_vec();
    for item in &mut items {
        if let NewItemState::Pending { page, .. } = &mut item.state {
            *page = PageId::generate();
        }
    }
    stage.ready_from(who, (&items, read), &[]).await
}

async fn asked(
    stage: &Stage,
    who: &Actor,
    import: ImportId,
) -> Result<(u32, Option<EarlierFolder>)> {
    let status = stage.import(who, import).await?.status;
    let ImportStatus::Ready {
        existing,
        earlier,
        room,
        ..
    } = status
    else {
        bail!("{status:?}");
    };
    if let Some(earlier) = &earlier {
        // What is said first is what happens if nobody says anything.
        let proposed = match earlier.proposal {
            GoOn => earlier.go_on,
            AsNew => earlier.as_new,
        };
        assert_eq!((proposed.existing, proposed.room), (existing, room));
        assert_eq!(earlier.as_new.existing, 0);
    }
    Ok((existing, earlier))
}

/// Imports these notes, and returns what was asked: how many have a page, what is proposed, and how many had one if it goes on.
async fn imported(
    stage: &Stage,
    who: &Actor,
    (items, said): (&[NewItem], Option<EarlierFolderChoice>),
) -> Result<(u32, Option<(EarlierFolderChoice, u32)>)> {
    let import = ready(stage, who, items).await?;
    let (existing, earlier) = asked(stage, who, import).await?;
    let start = StartImport {
        earlier_folder: said,
        ..into(stage.pages.team.top())
    };
    run(stage, who, (import, items), &start).await?;
    Ok((existing, earlier.map(|it| (it.proposal, it.go_on.existing))))
}

async fn run(
    stage: &Stage,
    who: &Actor,
    (import, items): (ImportId, &[NewItem]),
    start: &StartImport,
) -> Result<()> {
    let started = stage.start(who, import, start).await??;
    let ImportStatus::Running { root_page_id, .. } = started.status else {
        bail!("{started:?}");
    };
    let job = stage.job().await?;
    stage
        .make_pending(&job, root_page_id, items, usize::MAX)
        .await?;
    stage.end_run(&job).await
}

async fn pages(stage: &Stage) -> Result<usize> {
    Ok(stage.imported().await?.len())
}

/// Each time a few notes are changed. What the second import has found there is there for the third as well.
#[tokio::test]
async fn a_folder_stays_the_same_however_often_it_comes() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    assert_eq!(
        imported(&stage, member, (&notes(10, 0..0), None)).await?,
        (0, None)
    );
    let second = imported(&stage, member, (&notes(10, 0..4), None)).await?;
    assert_eq!(second, (10, Some((GoOn, 10))));
    // Of the first time only two are left, and two more are new.
    let mut third = notes(12, 0..8);
    third[0].source_sum = Some((3 << 32) | 7);
    assert_eq!(
        imported(&stage, member, (&third, None)).await?,
        (10, Some((GoOn, 10)))
    );
    assert_eq!(pages(&stage).await?, 12);
    stage.end().await
}

/// After some months most of it says something else. Then nobody but its owner knows.
#[tokio::test]
async fn whoever_has_changed_most_is_asked() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    imported(&stage, member, (&notes(10, 0..0), None)).await?;
    let later = notes(10, 0..8);
    let import = ready(&stage, member, &later).await?;
    let (existing, earlier) = asked(&stage, member, import).await?;
    let earlier = earlier.context("nobody is asked")?;
    assert_eq!(
        (existing, earlier.proposal, earlier.go_on.existing),
        (0, AsNew, 10)
    );
    let go_on = StartImport {
        earlier_folder: Some(GoOn),
        ..into(stage.pages.team.top())
    };
    run(&stage, member, (import, &later), &go_on).await?;
    assert_eq!(pages(&stage).await?, 10);
    // From then on it is the same one by itself, and whoever wants a second one says so.
    assert_eq!(
        imported(&stage, member, (&later, Some(AsNew))).await?,
        (10, Some((GoOn, 10)))
    );
    assert_eq!(pages(&stage).await?, 20);
    stage.end().await
}

/// What two folders have in common that have nothing to do with each other: a template, and notes that say nothing.
#[tokio::test]
async fn a_template_makes_no_two_folders_one() -> Result<()> {
    let stage = Stage::new().await?;
    let (member, other) = (&stage.world.a.member, &stage.world.a.owner);
    let same = |from: u32| {
        vec![
            says(from, "/Templates/Daily.md", None, 5),
            empty(from + 1, "/Inbox.md"),
            empty(from + 2, "/Todo.md"),
            empty(from + 3, "/Ideas.md"),
            empty(from + 4, "/Projects/"),
        ]
    };
    let mut work = same(0);
    work.extend((5..9).map(|at| says(at, &format!("/Projects/{at}.md"), Some(4), 1)));
    imported(&stage, member, (&work, None)).await?;
    let mut home = same(0);
    home.push(says(5, "/Projects/Garden.md", Some(4), 1));
    // The one of two notes that they share is a good part of the smaller one: so there is a question, and what is said by
    // itself is that they are two.
    let found = imported(&stage, member, (&home, None)).await?;
    assert_eq!(found.0, 0);
    assert_eq!(found.1.map(|(proposal, _)| proposal), Some(AsNew));
    // All of it once more is the same folder, however little that is.
    let found = imported(&stage, other, (&home, None)).await?;
    assert_eq!(found, (6, Some((GoOn, 6))));
    home.extend((6..9).map(|at| says(at, &format!("/Mine/{at}.md"), None, 1)));
    let import = ready(&stage, &stage.world.a.admin, &home).await?;
    let (_, earlier) = asked(&stage, &stage.world.a.admin, import).await?;
    assert_ne!(earlier.map(|it| it.proposal), Some(GoOn));
    let below = "SELECT count(*)::text FROM pages p JOIN pages f ON f.id = p.parent_id
                  WHERE p.title = 'Title of /Projects/Garden.md' AND EXISTS (
                        SELECT 1 FROM pages w WHERE w.parent_id = f.id AND w.title = 'Title of /Projects/5.md')";
    assert_eq!(stage.texts(below).await?, ["0"]);
    stage.end().await
}

#[tokio::test]
async fn an_answer_without_a_question_is_refused() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let start = |said| StartImport {
        earlier_folder: Some(said),
        ..into(stage.pages.team.top())
    };
    let folder = ready(&stage, member, &notes(4, 0..0)).await?;
    let refused = stage.start(member, folder, &start(GoOn)).await?;
    assert_eq!(code(refused), Some(ApiErrorCode::BadRequest));
    // It is a new one.
    run(&stage, member, (folder, &notes(4, 0..0)), &start(AsNew)).await?;
    let export = ready(&stage, member, &[note(0, "a", None)]).await?;
    for said in [GoOn, AsNew] {
        let refused = stage.start(member, export, &start(said)).await?;
        assert_eq!(code(refused), Some(ApiErrorCode::BadRequest));
    }
    stage.end().await
}

/// Otherwise it would say what somebody else has brought here.
#[tokio::test]
async fn a_folder_of_somebody_else_is_no_question() -> Result<()> {
    let stage = Stage::new().await?;
    let people = &stage.world.a;
    let files = notes(6, 0..0);
    let start = into(stage.pages.private.top());
    let private = ready(&stage, &people.member, &files).await?;
    run(&stage, &people.member, (private, &files), &start).await?;
    let theirs = ready(&stage, &people.owner, &files).await?;
    assert_eq!(asked(&stage, &people.owner, theirs).await?, (0, None));
    // One page that they can open says nothing of the others.
    let show = "UPDATE pages SET space_id = $1::uuid, access_list_id = $2::uuid, parent_id = NULL, position = 'a' || id::text
                 WHERE title = 'Title of /0.md'";
    let team = [stage.pages.team.id.0, stage.pages.team.list.0].map(|id| id.to_string());
    stage.test_db.run(show, &[&team[0], &team[1]]).await?;
    assert_eq!(asked(&stage, &people.owner, theirs).await?, (0, None));
    // And of what they can open they are told.
    let shared = ready(&stage, &people.member, &files).await?;
    let anew = StartImport {
        earlier_folder: Some(AsNew),
        ..into(stage.pages.team.top())
    };
    run(&stage, &people.member, (shared, &files), &anew).await?;
    let (existing, earlier) = asked(&stage, &people.owner, theirs).await?;
    assert_eq!(
        (existing, earlier.map(|it| it.import_id)),
        (6, Some(shared))
    );
    stage.end().await
}

/// A new note goes below a page that is there, and that one is public by now.
#[tokio::test]
async fn nothing_goes_below_a_public_page_without_a_yes() -> Result<()> {
    let stage = Stage::new().await?;
    let people = &stage.world.a;
    let mut files = notes(4, 0..0);
    files.push(empty(4, "/Projects/"));
    imported(&stage, &people.owner, (&files, None)).await?;
    let page = "SELECT id::text FROM pages WHERE title = 'Title of /Projects/'";
    let page = stage.texts(page).await?.pop().context("no page")?;
    PublicLinks::new(&stage.test_db, people)
        .publish(
            PageId(page.parse()?),
            &people.owner,
            PublicReach::PageAndBelow,
        )
        .await?;
    files.push(says(5, "/Projects/Secret.md", Some(4), 1));
    let import = ready(&stage, &people.owner, &files).await?;
    let there = into(stage.pages.team.top());
    let refused = stage.start(&people.owner, import, &there).await?;
    assert_eq!(code(refused), Some(ApiErrorCode::WouldBePublic));
    let agreeing = stage
        .scope(&people.owner)
        .await?
        .publishing(PublicConsent::Accept);
    stage.db.start_import(&agreeing, import, &there).await?;
    stage.end().await
}

fn person(who: &Actor) -> Grantee {
    Grantee::User { user_id: who.id }
}

async fn page_called(stage: &Stage, title: &str) -> Result<PageId> {
    let page = "SELECT id::text FROM pages WHERE title = $1";
    let page = stage.test_db.texts(page, &[title]).await?;
    let page = page.into_iter().flatten().next().context("no such page")?;
    Ok(PageId(page.parse()?))
}

/// The page above it is one that they can only read, so it lands further up, and there anybody could read it.
#[tokio::test]
async fn the_question_is_about_where_a_note_lands() -> Result<()> {
    let stage = Stage::new().await?;
    let (people, tree) = (&stage.world.a, Tree::new(&stage.test_db, &stage.world.a));
    let mut files = notes(4, 0..0);
    files.push(empty(4, "/Projects/"));
    files.push(NewItem {
        parent: Some(ItemOrdinal(4)),
        ..empty(5, "/Projects/Sub/")
    });
    imported(&stage, &people.member, (&files, None)).await?;
    let sub = page_called(&stage, "Title of /Projects/Sub/").await?;
    let list = tree.restrict(sub).await?;
    tree.grant(list, person(&people.member), AccessLevel::View)
        .await?;
    tree.grant(list, person(&people.owner), AccessLevel::Full)
        .await?;
    let links = PublicLinks::new(&stage.test_db, people);
    let projects = page_called(&stage, "Title of /Projects/").await?;
    files.push(says(6, "/Projects/Sub/Secret.md", Some(5), 1));

    // Nothing is public when it starts, and then somebody publishes the page.
    let early = ready(&stage, &people.member, &files).await?;
    let there = into(stage.pages.team.top());
    let started = stage.start(&people.member, early, &there).await??;
    let ImportStatus::Running { root_page_id, .. } = started.status else {
        bail!("{started:?}");
    };
    links
        .publish(projects, &people.owner, PublicReach::PageAndBelow)
        .await?;
    let job = stage.job().await?;
    stage
        .make_pending(&job, root_page_id, &files, usize::MAX)
        .await?;
    let above = "SELECT f.title FROM pages p JOIN pages f ON f.id = p.parent_id WHERE p.title = 'Title of /Projects/Sub/Secret.md'";
    assert_eq!(stage.texts(above).await?, ["Imported from Obsidian"]);
    stage.end_run(&job).await?;

    // Now it is asked before it starts. They have no full access, so they may not even agree.
    files.push(says(7, "/Projects/Sub/Another.md", Some(5), 1));
    let late = ready(&stage, &people.member, &files).await?;
    let refused = stage.start(&people.member, late, &there).await?;
    assert_eq!(code(refused), Some(ApiErrorCode::Forbidden));
    stage.end().await
}

/// What only a note shows whose page stays as it is would be nowhere.
#[tokio::test]
async fn a_new_file_in_a_note_that_stays_comes_along() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let start = StartImport {
        unlinked_attachments: UnlinkedChoice::Append,
        ..into(stage.pages.team.top())
    };
    let folder = |shown: &[(&str, u64)], more: bool| {
        let mut items = notes(if more { 5 } else { 4 }, 0..0);
        if let NewItemState::Pending { attachments, .. } = &mut items[0].state {
            *attachments = shown
                .iter()
                .map(|(id, size)| ((*id).to_owned(), *size))
                .collect();
        }
        let mut read: Vec<_> = items.iter().map(read_note).collect();
        read[0].shows = shown.iter().map(|(id, _)| (*id).to_owned()).collect();
        if more {
            // One that gets a page shows one of them, so it is there.
            read[4].shows = vec!["/c.png".to_owned()];
        }
        (items, read)
    };
    let (items, read) = folder(&[("/a.png", 5)], false);
    let first = ready_from(&stage, member, (&items, &read)).await?;
    run(&stage, member, (first, &items), &start).await?;
    let (mut items, read) = folder(&[("/a.png", 5), ("/b.png", 6), ("/c.png", 7)], true);
    let second = ready_from(&stage, member, (&items, &read)).await?;
    let (_, earlier) = asked(&stage, member, second).await?;
    assert_eq!(earlier.context("nobody is asked")?.go_on.new_files, 1);
    items.push(note(5, "/", None));
    run(&stage, member, (second, &items), &start).await?;
    let files = "SELECT array_to_string(unlinked, ' ') FROM import_items WHERE source_id = '/' AND state = 'imported'";
    assert_eq!(stage.texts(files).await?, ["/b.png"]);
    stage.end().await
}

/// The notes stay as they are, so a new file goes on a page of its own. It is said how much room that takes.
#[tokio::test]
async fn new_loose_files_come_along() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let folder = |files: &[(&str, u64)]| {
        let mut items: Vec<_> = notes(4, 0..0)
            .into_iter()
            .map(|it| with_files(it, &[], &[]))
            .collect();
        items.push(with_files(empty(4, "/Projects/"), &[], files));
        items.into_iter().unzip::<_, _, Vec<_>, Vec<_>>()
    };
    let start = StartImport {
        unlinked_attachments: UnlinkedChoice::Append,
        ..into(stage.pages.team.top())
    };
    let (items, read) = folder(&[("/Projects/a.pdf", 1 << 20)]);
    let first = ready_from(&stage, member, (&items, &read)).await?;
    run(&stage, member, (first, &items), &start).await?;

    let again = ready_from(&stage, member, (&items, &read)).await?;
    let (existing, earlier) = asked(&stage, member, again).await?;
    let room = earlier.context("nobody is asked")?.go_on.room;
    assert_eq!((existing, room.unlinked_files_mib), (5, 0));
    run(&stage, member, (again, &items), &start).await?;
    assert_eq!(pages(&stage).await?, 5);

    // One is new, and one has another size.
    let (mut items, read) = folder(&[("/Projects/a.pdf", 2 << 20), ("/Projects/b.pdf", 3 << 20)]);
    let third = ready_from(&stage, member, (&items, &read)).await?;
    let (_, earlier) = asked(&stage, member, third).await?;
    let go_on = earlier.context("nobody is asked")?.go_on;
    assert_eq!((go_on.new_files, go_on.room.unlinked_files_mib), (2, 5));
    items.push(note(5, "/", None));
    run(&stage, member, (third, &items), &start).await?;
    let files = "SELECT array_to_string(unlinked, ' ') FROM import_items WHERE source_id = '/' AND state = 'imported'";
    assert_eq!(
        stage.texts(files).await?,
        ["/Projects/a.pdf /Projects/b.pdf"]
    );
    assert_eq!(pages(&stage).await?, 6);
    // Everything that the report counts came to something.
    let ImportStatus::Done {
        report, outcome, ..
    } = stage.import(member, third).await?.status
    else {
        bail!("it is not done");
    };
    assert_eq!(
        (report.notes_in_export, outcome.imported, outcome.existing),
        (6, 1, 5)
    );
    // Whoever leaves them out gets no empty page for them.
    let last = ready_from(&stage, member, (&items[..5], &read)).await?;
    run(
        &stage,
        member,
        (last, &items[..5]),
        &into(stage.pages.team.top()),
    )
    .await?;
    assert_eq!(pages(&stage).await?, 6);
    stage.end().await
}
