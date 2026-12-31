//! What can happen between the upload and the last page.

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode};
use zettel_api::{
    ApiErrorCode, FileList, Import, ImportItemState, ImportLeft, ImportProblem, ImportStatus,
    ImportWarning, PageId, StoredFile, UnlinkedChoice,
};
use zettel_server::{Cpu, Lane};
use zettel_test_support::trilium::{TriliumNote, everything, export, picture};
use zettel_test_support::until_found;

use super::support::Stage;

const IMPORTED: &str = "SELECT count(*)::text FROM import_items WHERE state = 'imported'";

fn notes(count: usize) -> Vec<TriliumNote> {
    let notes = (0..count).map(|number| {
        let id = format!("note{number:08}");
        TriliumNote::text(&id, &format!("Note {number}"), "<p>Hello.</p>")
    });
    notes.collect()
}

#[tokio::test]
async fn two_people_import_the_same_export_and_learn_nothing_of_each_other() -> Result<()> {
    let stage = Stage::new().await?;
    let (admin, member) = (&stage.world.a.admin, &stage.world.a.member);
    let (first, _) = stage.ready(admin, everything()?).await?;
    // Where nobody else can look.
    let hidden = stage
        .started(admin, first, stage.pages.closed.top())
        .await?;
    stage.settled(admin, first).await?;
    let (second, report) = stage.ready(member, everything()?).await?;
    let own = stage
        .started(member, second, stage.pages.private.top())
        .await?;
    let done = stage.settled(member, second).await?;
    let ImportStatus::Done { outcome, .. } = &done else {
        anyhow::bail!("{done:?}");
    };
    assert_eq!(outcome.existing, 0);
    assert_eq!(outcome.imported + outcome.failed, report.importable);
    let theirs = picture(&stage.test_db, hidden).await?;
    assert_eq!(picture(&stage.test_db, own).await?, theirs);

    // Once more: all of it is there, and nothing comes twice.
    let (third, _) = stage.ready(member, everything()?).await?;
    let empty = stage
        .started(member, third, stage.pages.private.top())
        .await?;
    let done = stage.settled(member, third).await?;
    let ImportStatus::Done { outcome, .. } = &done else {
        anyhow::bail!("{done:?}");
    };
    assert_eq!((outcome.imported, outcome.failed), (0, 0));
    assert_eq!(outcome.existing, report.importable);
    assert_eq!(picture(&stage.test_db, empty).await?.len(), 1);
    stage.end().await
}

/// An older version of Zettel has left out scripts, for example. `docs/import.md` says what is tried here.
#[tokio::test]
async fn a_later_import_adds_what_an_earlier_one_has_skipped() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let notes = |client: TriliumNote| {
        let html = "<p><a href=\"{note:client000000}\">the client</a></p>";
        let notes = TriliumNote::text("sockets00000", "Sockets", html).child(client);
        export(&[notes])
    };
    let skipped = TriliumNote::other("client000000", "Client", "relationMap");
    let (first, report) = stage.ready(member, notes(skipped)?).await?;
    assert_eq!((report.importable, report.skipped), (1, 1));
    let parent = stage.pages.team.top();
    let root = stage.started(member, first, parent).await?;
    stage.settled(member, first).await?;
    let before = picture(&stage.test_db, root).await?;

    let mime = "application/javascript;env=backend";
    let client = TriliumNote::code("client000000", "Client", mime, "open();\n").label("run");
    for (imported, existing) in [(1, 1), (0, 2)] {
        let (next, report) = stage.ready(member, notes(client.clone())?).await?;
        assert_eq!((report.importable, report.skipped), (2, 0));
        let empty = stage.started(member, next, parent).await?;
        let done = stage.settled(member, next).await?;
        let ImportStatus::Done { outcome, .. } = &done else {
            anyhow::bail!("{done:?}");
        };
        assert_eq!((outcome.imported, outcome.existing), (imported, existing));
        // It is below the page that was there, and that says what it said.
        assert_eq!(picture(&stage.test_db, empty).await?.len(), 1);
        let after = picture(&stage.test_db, root).await?;
        let (old, new) = after.split_at(before.len());
        assert_eq!(old, before);
        assert!(new[0].contains("# \"Client\""), "{new:?}");
        assert!(new[1].contains("\"text\":\"open();\\n\""), "{new:?}");
        assert!(new[2].contains("script_as_code"), "{new:?}");
        assert_eq!(new.len(), 3);
    }
    stage.end().await
}

/// Trilium calls the file by the title of the note that was exported.
#[tokio::test]
async fn nobody_else_learns_what_the_file_is_called() -> Result<()> {
    let stage = Stage::new().await?;
    let (admin, member) = (&stage.world.a.admin, &stage.world.a.member);
    let workspace = format!("/api/workspaces/{}", stage.world.a.id.0);
    let uri = format!("{workspace}/imports?name=My%20divorce.zip");
    let call = stage.app.call(Method::POST, &uri).cookie(member);
    let import: Import = call.bytes(export(&notes(1))?).send().await?.json()?;
    stage.settled(member, import.id).await?;
    let one = format!("{workspace}/imports/{}", import.id.0);
    let read = async |who, uri: &str| {
        let answer = stage.app.call(Method::GET, uri).cookie(who).send().await?;
        assert_eq!(answer.status, StatusCode::OK, "{uri}");
        anyhow::Ok(String::from_utf8(answer.body.into())?)
    };
    let places = ["imports", "audit", "token-activity"].map(|it| format!("{workspace}/{it}"));
    let look = async || {
        for uri in places.iter().chain([&one]) {
            let said = read(admin, uri).await?;
            assert!(!said.contains("divorce"), "{uri}: {said}");
        }
        anyhow::Ok(())
    };
    assert!(read(member, &one).await?.contains("My divorce.zip"));
    look().await?;
    // Whatever becomes of it: somebody else is refused to start it, and then it runs.
    let parent = stage.pages.team.top();
    let choice = UnlinkedChoice::Append;
    let refused = stage.start(admin, import.id, parent, &[], choice).await?;
    let not_yours = (403, ApiErrorCode::NotYourImport);
    assert_eq!(refused.refused_as()?, not_yours);
    stage.started(member, import.id, parent).await?;
    stage.settled(member, import.id).await?;
    look().await?;
    stage.end().await
}

#[tokio::test]
async fn a_file_on_a_page_stays_when_the_import_of_it_goes() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let zip = everything()?;
    let page = stage.pages.root;
    let files = format!(
        "/api/workspaces/{}/pages/{}/files",
        stage.world.a.id.0, page.0
    );
    let uri = format!("{files}?name=backup.zip");
    let call = stage.app.call(Method::POST, &uri).cookie(member);
    let file: StoredFile = call.bytes(zip.clone()).send().await?.json()?;
    let (import, _) = stage.ready(member, zip.clone()).await?;
    let gone = stage
        .call(member, Method::DELETE, &format!("/{}", import.0), None)
        .await?;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    let cancelled = ImportStatus::Cancelled {
        left: ImportLeft::Nothing,
    };
    assert_eq!(stage.import(member, import).await?.status, cancelled);
    let uri = format!("{files}/{}", file.id.0);
    let back = stage
        .app
        .call(Method::GET, &uri)
        .cookie(member)
        .send()
        .await?;
    assert!(back.body == zip);
    stage.end().await
}

/// The server computes something for it that takes longer than anybody waits.
#[tokio::test]
async fn an_import_that_was_cancelled_holds_up_nobody() -> Result<()> {
    let mut stage = Stage::at_rest().await?;
    let (admin, member) = (stage.world.a.admin.clone(), stage.world.a.member.clone());
    let cpu = Cpu::default();
    let (go_on, wait) = std::sync::mpsc::sync_channel::<()>(1);
    let (begin, begun) = tokio::sync::oneshot::channel::<()>();
    let (mut work, busy) = (tokio::task::JoinSet::new(), cpu.clone());
    work.spawn(async move {
        let wait = move || begin.send(()).is_ok() && wait.recv().is_ok();
        busy.run(Lane::Bulk, wait).await
    });
    begun.await?;
    let first = stage.upload(&admin, export(&notes(1))?).await?;
    let second = stage.upload(&member, export(&notes(1))?).await?;
    stage.work_on(cpu);
    let taken = "SELECT count(*)::text FROM imports WHERE taken_by IS NOT NULL";
    stage.comes_to(taken, 1).await?;
    let gone = format!("/{}", first.0);
    let gone = stage.call(&admin, Method::DELETE, &gone, None).await?;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    // It is at the next one, and the computer is still busy.
    stage.comes_to(taken, 2).await?;
    go_on.send(())?;
    let is_done = work.join_next().await.context("nothing ran")??;
    assert!(is_done?);
    let ready = stage.settled(&member, second).await?;
    assert!(matches!(ready, ImportStatus::Ready { .. }), "{ready:?}");
    stage.end().await
}

/// Why an import failed after its start, and how many pages it says that there are.
type Failure = (ImportProblem, u32);

fn failure(status: &ImportStatus, root: PageId) -> Result<Failure> {
    let ImportStatus::Failed {
        problem,
        left: ImportLeft::Pages {
            root_page_id, made, ..
        },
    } = status
    else {
        anyhow::bail!("{status:?}");
    };
    assert_eq!(*root_page_id, root);
    Ok((*problem, *made))
}

/// Runs an import whose archive has a few batches, after `change`, and returns what it came to.
async fn after(change: &'static str, count: usize) -> Result<(Failure, usize)> {
    let mut stage = Stage::new().await?;
    let member = stage.world.a.member.clone();
    let (import, _) = stage.ready(&member, export(&notes(count))?).await?;
    stage.rest().await?;
    let parent = zettel_api::ParentRef::Page {
        page_id: stage.pages.child,
    };
    let root = stage.started(&member, import, parent).await?;
    stage.test_db.run(change, &[]).await?;
    stage.work();
    // The importer may not be let in any more.
    let owner = stage.world.a.owner.clone();
    let failure = failure(&stage.settled(&owner, import).await?, root)?;
    let made = stage.count(IMPORTED).await?;
    let blobs = "SELECT count(*)::text FROM blobs WHERE state <> 'ready'";
    assert_eq!(stage.count(blobs).await?, 0, "{change}");
    stage.end().await?;
    Ok((failure, made))
}

#[tokio::test]
async fn an_import_ends_when_its_owner_may_not_write_there_any_more() -> Result<()> {
    let lost = (ImportProblem::PlaceLost, 0);
    for change in [
        "UPDATE pages SET trashed_at = now(), trash_root_id = id WHERE title = 'Imported from Trilium'",
        "DELETE FROM pages WHERE title = 'Imported from Trilium'",
        "UPDATE imports SET created_by = NULL",
        "UPDATE users SET disabled_at = now() WHERE id = (SELECT created_by FROM imports)",
        "UPDATE access_grants SET level = 10 WHERE user_id IS NULL AND group_id IS NULL",
    ] {
        assert_eq!(after(change, 30).await?, (lost, 0), "{change}");
    }
    Ok(())
}

/// The quota was lowered after it was asked for, or somebody else has filled the workspace.
#[tokio::test]
async fn an_import_ends_when_there_is_no_room_and_keeps_what_it_has() -> Result<()> {
    let mut stage = Stage::new().await?;
    let member = stage.world.a.member.clone();
    let mut all = notes(25);
    all.push(TriliumNote::picture("picture00000", "p.png", &[7; 100]));
    let (import, _) = stage.ready(&member, export(&all)?).await?;
    stage.rest().await?;
    let root = stage
        .started(&member, import, stage.pages.team.top())
        .await?;
    let quota = "UPDATE instance_settings SET workspace_quota_bytes = 1";
    stage.test_db.run(quota, &[]).await?;
    stage.work();
    let failed = failure(&stage.settled(&member, import).await?, root)?;
    assert_eq!(failed, (ImportProblem::NoRoom, 25));
    assert_eq!(stage.count(IMPORTED).await?, 25);
    // The next time it goes on with the rest.
    let quota = "UPDATE instance_settings SET workspace_quota_bytes = 10485760";
    stage.test_db.run(quota, &[]).await?;
    let (again, _) = stage.ready(&member, export(&all)?).await?;
    stage
        .started(&member, again, stage.pages.team.top())
        .await?;
    let done = stage.settled(&member, again).await?;
    let ImportStatus::Done { outcome, .. } = done else {
        anyhow::bail!("{done:?}");
    };
    assert_eq!((outcome.existing, outcome.imported), (25, 1));
    stage.end().await
}

/// An archive that lost a part in the database is no damaged export, and says nothing about the notes.
#[tokio::test]
async fn an_archive_that_the_database_has_lost_is_the_fault_of_the_server() -> Result<()> {
    let mut stage = Stage::at_rest().await?;
    let member = stage.world.a.member.clone();
    let large = "x".repeat(600_000);
    let note = TriliumNote::text("a00000000000", "A", &format!("<p>{large}</p>"));
    let import = stage.upload(&member, export(&[note])?).await?;
    stage
        .test_db
        .run("DELETE FROM blob_chunks WHERE seq = 1", &[])
        .await?;
    stage.work();
    let failed = ImportStatus::Failed {
        problem: ImportProblem::Internal,
        left: ImportLeft::Nothing,
    };
    assert_eq!(stage.settled(&member, import).await?, failed);
    stage.end().await
}

#[tokio::test]
async fn a_note_that_no_page_can_hold_is_a_file_and_the_others_are_pages() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    // 15 MB of code are more than a document has room for, with what it needs itself.
    let huge = TriliumNote::code(
        "huge00000000",
        "Dump",
        "text/x-sql",
        &"insert;\n".repeat(2_097_151),
    )
    .attach("notes0000000", "notes.txt", "file", b"about the dump");
    let small = TriliumNote::text("small0000000", "Small", "<p>Here.</p>");
    let (import, report) = stage.ready(member, export(&[huge, small])?).await?;
    let too_large = report
        .warnings
        .iter()
        .find(|it| it.warning == ImportWarning::PageTooLarge);
    assert_eq!(too_large.map(|it| it.count), Some(1), "{report:?}");
    let choice = UnlinkedChoice::Append;
    let started = stage
        .start(member, import, stage.pages.team.top(), &[], choice)
        .await?;
    assert_eq!(started.status, StatusCode::OK);
    stage.settled(member, import).await?;
    let items = stage
        .items(member, import, "?warning=page_too_large")
        .await?;
    let [item] = &items[..] else {
        anyhow::bail!("{items:?}");
    };
    let ImportItemState::Failed { page_id } = item.state else {
        anyhow::bail!("{item:?}");
    };
    let PageId(page) = page_id;
    let uri = format!("/api/workspaces/{}/pages/{page}/files", stage.world.a.id.0);
    let files: FileList = stage
        .app
        .call(Method::GET, &uri)
        .cookie(member)
        .send()
        .await?
        .json()?;
    let mut files: Vec<_> = files
        .items
        .iter()
        .map(|it| (it.name.as_str(), it.size_bytes))
        .collect();
    files.sort_unstable();
    assert_eq!(files, [("huge00000000.txt", 16_777_208), ("notes.txt", 14)]);
    stage.end().await
}

/// All of it is there: a file on two of the pages is there twice.
#[tokio::test]
async fn a_very_long_note_goes_on_in_pages_below_its_own() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let plan = "<p><a href=\"{file:plan00000000}\">plan</a></p>";
    let lines: String = (0..20_500).map(|line| format!("<p>{line}</p>")).collect();
    let long = TriliumNote::text("long00000000", "Log", &format!("{plan}{lines}{plan}"))
        .attach("plan00000000", "plan.pdf", "file", b"%PDF-1.4 plan")
        .child(TriliumNote::text("below0000000", "Below", "<p>x</p>"));
    let (import, report) = stage.ready(member, export(&[long])?).await?;
    let warning = ImportWarning::ContinuedOnSubpages;
    let said = |warnings: &[zettel_api::WarningTotal]| {
        let said = warnings.iter().find(|it| it.warning == warning);
        said.map(|it| it.count)
    };
    assert_eq!((said(&report.warnings), report.files), (Some(1), 2));
    let root = stage
        .started(member, import, stage.pages.team.top())
        .await?;
    let done = stage.settled(member, import).await?;
    let ImportStatus::Done { outcome, .. } = &done else {
        anyhow::bail!("{done:?}");
    };
    assert_eq!((outcome.imported, said(&outcome.warnings)), (2, Some(1)));
    let items = stage
        .items(member, import, "?warning=continued_on_subpages")
        .await?;
    assert_eq!(items.len(), 1);

    let picture = picture(&stage.test_db, root).await?;
    let pages = picture
        .iter()
        .filter(|line| line.trim_start().starts_with('#'));
    let pages: Vec<_> = pages.map(|line| line.trim_start()).collect();
    assert_eq!(
        pages,
        [
            "# \"Imported from Trilium\" the root made",
            "# \"Log\" long00000000 imported",
            "# \"Log (2)\" the rest made",
            "# \"Below\" below0000000 imported",
        ]
    );
    let words = picture.iter().filter(|line| line.contains("paragraph"));
    let words: Vec<_> = words.collect();
    // The plan twice, the line that says where it goes on, and what is below.
    assert_eq!(words.len(), 20_500 + 2 + 1 + 1);
    assert!(
        words[20_000 - 1].contains("Goes on in "),
        "{}",
        words[19_999]
    );
    assert_eq!(stage.count("SELECT count(*)::text FROM files").await?, 2);
    assert_eq!(
        stage
            .count("SELECT count(DISTINCT blob_id)::text FROM files")
            .await?,
        1
    );
    let links = "SELECT p.title FROM page_link l JOIN pages p ON p.id = l.target_page_id";
    assert_eq!(stage.texts(links).await?, ["Log (2)"]);
    stage.end().await
}

/// A file is read from the archive, and the connection breaks. That is not the fault of the archive.
#[tokio::test]
async fn an_import_survives_every_connection_that_breaks() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let notes = (0..40).map(|number: u32| {
        let (id, file) = (format!("note{number:08}"), format!("file{number:08}"));
        let html = format!("<p>{number}</p><img src=\"{{file:{file}}}\">");
        let picture = number.to_le_bytes().repeat(150_000);
        TriliumNote::text(&id, &format!("Note {number}"), &html)
            .attach(&file, "p.png", "image", &picture)
    });
    let zip = export(&notes.collect::<Vec<_>>())?;
    let (import, _) = stage.ready(member, zip).await?;
    let root = stage
        .started(member, import, stage.pages.team.top())
        .await?;
    let on_their_way = "SELECT least(count(*), 1)::text FROM blobs WHERE state = 'uploading'";
    // Nobody gets at the bytes until whoever reads there is cut off.
    let hold = "DO $$ BEGIN
           LOCK TABLE blob_chunks IN ACCESS EXCLUSIVE MODE;
           PERFORM wait_at_door();
         END $$";
    let cut = "SELECT pg_terminate_backend(pid)::text FROM pg_stat_activity
                WHERE datname = current_database() AND wait_event_type = 'Lock'
                  AND query LIKE '%SELECT%FROM blob_chunks%'";
    for _ in 0..3 {
        stage.comes_to(on_their_way, 1).await?;
        stage.test_db.shut_door().await?;
        let holding = async {
            stage.test_db.run(hold, &[]).await?;
            anyhow::Ok(())
        };
        let cutting = async {
            stage.test_db.until_at_door(1).await?;
            until_found(&stage.test_db, cut).await?;
            stage.test_db.open_door().await
        };
        tokio::try_join!(holding, cutting)?;
    }
    let done = stage.settled(member, import).await?;
    let ImportStatus::Done { outcome, .. } = &done else {
        anyhow::bail!("{done:?}");
    };
    assert_eq!((outcome.imported, outcome.failed), (40, 0));
    assert_eq!(outcome.warnings, []);
    let files = picture(&stage.test_db, root).await?;
    assert_eq!(
        files.iter().filter(|line| line.contains("- file")).count(),
        40
    );
    stage.end().await
}

/// Postgres refuses the page of one note, for a reason that nobody has thought of.
#[tokio::test]
async fn one_note_that_cannot_be_stored_holds_up_no_other() -> Result<()> {
    let mut stage = Stage::new().await?;
    let member = stage.world.a.member.clone();
    let mut all = notes(60);
    all.insert(
        30,
        TriliumNote::text("cursed000000", "Cursed", "<p>abracadabra</p>"),
    );
    let (import, _) = stage.ready(&member, export(&all)?).await?;
    stage.rest().await?;
    for sql in [
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
           IF NEW.search_text LIKE '%abracadabra%' THEN RAISE 'no'; END IF; RETURN NEW; END $$",
        "CREATE TRIGGER refuse BEFORE INSERT ON page_projection FOR EACH ROW EXECUTE FUNCTION refuse()",
    ] {
        stage.test_db.run(sql, &[]).await?;
    }
    stage
        .started(&member, import, stage.pages.team.top())
        .await?;
    stage.work();
    let done = stage.settled(&member, import).await?;
    let ImportStatus::Done { outcome, .. } = done else {
        anyhow::bail!("{done:?}");
    };
    assert_eq!((outcome.imported, outcome.failed), (60, 1));
    let failed = stage.items(&member, import, "?state=failed").await?;
    let failed = failed.first().context("none failed")?;
    let ImportItemState::Failed { page_id } = failed.state else {
        anyhow::bail!("{failed:?}");
    };
    let files = "SELECT name FROM files WHERE page_id = $1::uuid";
    let files = stage
        .test_db
        .texts(files, &[&page_id.0.to_string()])
        .await?;
    assert_eq!(files, [Some("cursed000000.html".to_owned())]);
    stage.end().await
}

/// Reports wait for people, and people do not wait for the reports of others.
#[tokio::test]
async fn a_report_that_waits_is_in_nobodys_way() -> Result<()> {
    let stage = Stage::new().await?;
    let (member, admin, owner) = (
        &stage.world.a.member,
        &stage.world.a.admin,
        &stage.world.a.owner,
    );
    let (waiting, _) = stage.ready(member, export(&notes(1))?).await?;
    let (other, _) = stage.ready(owner, export(&notes(1))?).await?;
    let own = stage.send(member, export(&notes(1))?).await?;
    assert_eq!(own.refused_as()?, (409, ApiErrorCode::ImportRunning));
    let choice = UnlinkedChoice::Leave;
    let theirs = stage
        .start(admin, waiting, stage.pages.team.top(), &[], choice)
        .await?;
    assert_eq!(theirs.refused_as()?, (403, ApiErrorCode::NotYourImport));
    let gone = stage
        .call(admin, Method::DELETE, &format!("/{}", waiting.0), None)
        .await?;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    stage.ready(member, export(&notes(1))?).await?;
    stage.started(owner, other, stage.pages.team.top()).await?;
    stage.settled(owner, other).await?;
    stage.end().await
}
