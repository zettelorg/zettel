//! Folders of Markdown and vaults of Obsidian, and what becomes of them.

use anyhow::Result;
use zettel_api::{
    ImportId, ImportReport, ImportSource, ImportStatus, ImportWarning, PageId, UnlinkedChoice,
};
use zettel_test_support::trilium::picture;
use zettel_test_support::vault::{File, folder, pack, vault};

use super::everything::compare;
use super::support::Stage;

/// Brings all of these files in, with all their tags.
async fn imported(stage: &Stage, files: &[File]) -> Result<(ImportId, ImportReport, PageId)> {
    let member = &stage.world.a.member;
    let (import, report) = stage.ready(member, pack(files)?).await?;
    let zettel_api::ReportedLabels::Shown { tags } = &report.labels else {
        anyhow::bail!("{report:?}");
    };
    let tags: Vec<&str> = tags.iter().map(|tag| tag.name.as_str()).collect();
    let place = stage.pages.team.top();
    let started = stage
        .start(member, import, place, &tags, UnlinkedChoice::Append)
        .await?;
    assert_eq!(started.status, 200);
    let ImportStatus::Done {
        root_page_id,
        outcome,
        report,
        ..
    } = stage.settled(member, import).await?
    else {
        anyhow::bail!("it did not come to its end");
    };
    // What the run says of the notes is what the report has said before.
    let of_notes = report.warnings.iter().filter(|it| it.notes > 0);
    if outcome.existing == 0 {
        assert_eq!(outcome.warnings, of_notes.copied().collect::<Vec<_>>());
    }
    assert_eq!(outcome.imported + outcome.existing, report.importable);
    Ok((import, report, root_page_id))
}

fn said(report: &ImportReport) -> Vec<String> {
    let mut lines = vec!["What the report says:".to_owned()];
    let one = |name: String, count: u32| format!("{count} {name}");
    lines.extend(
        report
            .by_type
            .iter()
            .map(|it| one(it.note_type.clone(), it.importable)),
    );
    lines.extend(
        report
            .warnings
            .iter()
            .map(|it| one(it.warning.as_str().to_owned(), it.count)),
    );
    lines
}

async fn becomes(files: &[File], source: ImportSource, expected: &str) -> Result<()> {
    let stage = Stage::new().await?;
    let (_, report, root) = imported(&stage, files).await?;
    assert_eq!(report.source, source);
    let mut lines = said(&report);
    lines.push(String::new());
    lines.extend(picture(&stage.test_db, root).await?);
    lines.push(String::new());
    lines.push("When they were made and changed:".to_owned());
    let times = "SELECT p.title || ': ' || to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI') || ', '
                        || to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI')
                   FROM pages p JOIN import_items i ON i.page_id = p.id WHERE i.note_type IN ('note', 'canvas') ORDER BY i.ordinal";
    lines.extend(stage.texts(times).await?);
    lines.push(String::new());
    compare(&lines.join("\n"), expected)?;
    // Nobody can open more than before, and nothing is public.
    assert_eq!(
        stage
            .count("SELECT count(*)::text FROM public_links")
            .await?,
        0
    );
    stage.end().await
}

#[tokio::test]
async fn a_vault_with_everything_becomes_exactly_these_pages() -> Result<()> {
    becomes(&vault(), ImportSource::Obsidian, "vault.txt").await
}

#[tokio::test]
async fn a_folder_of_markdown_becomes_exactly_these_pages() -> Result<()> {
    becomes(&folder(), ImportSource::Markdown, "folder.txt").await
}

fn note(path: &str, text: &str) -> File {
    (path.to_owned(), text.as_bytes().to_vec())
}

async fn existing(stage: &Stage, files: &[File]) -> Result<(u32, u32)> {
    let member = &stage.world.a.member;
    let import = stage.upload(member, pack(files)?).await?;
    let ImportStatus::Ready {
        report, existing, ..
    } = stage.settled(member, import).await?
    else {
        anyhow::bail!("it is not ready");
    };
    let cancelled = stage
        .call(
            member,
            axum::http::Method::DELETE,
            &format!("/{}", import.0),
            None,
        )
        .await?;
    assert!(cancelled.status.is_success(), "{cancelled:?}");
    Ok((report.importable, existing))
}

/// A note is known by its path, and only within one folder.
#[tokio::test]
async fn the_same_folder_twice_makes_nothing_twice() -> Result<()> {
    let stage = Stage::new().await?;
    let mut files: Vec<File> = (1..=6)
        .map(|day| {
            note(
                &format!("Diary/2026-01-0{day}.md"),
                &format!("Day {day} [[2026-01-01]]"),
            )
        })
        .chain([note("Home.md", "Mine"), note(".obsidian/app.json", "{}")])
        .collect();
    let (_, report, _) = imported(&stage, &files).await?;
    // With the folder.
    assert_eq!(report.importable, 8);
    let count = "SELECT count(*)::text FROM pages WHERE title LIKE '2026%'";
    assert_eq!(existing(&stage, &files).await?, (8, 8));

    // Later it has one note more, one is changed, and one has another name.
    files.push(note("Diary/2026-01-07.md", "Day 7 [[2026-01-01]]"));
    files[1].1 = b"Day 2, and what came after".to_vec();
    files[2].0 = "Diary/Third.md".to_owned();
    assert_eq!(existing(&stage, &files).await?, (9, 7));
    imported(&stage, &files).await?;
    assert_eq!(stage.count(count).await?, 7);
    // What is new is below the folder that is there already.
    let below = "SELECT count(*)::text FROM pages p JOIN pages f ON f.id = p.parent_id WHERE f.title = 'Diary'";
    assert_eq!(stage.count(below).await?, 8);
    let links = "SELECT count(*)::text FROM page_link l JOIN pages p ON p.id = l.target_page_id WHERE p.title = '2026-01-01'";
    assert!(stage.count(links).await? >= 7);

    // The diary of somebody else has the same days, and nothing of it is there.
    let others: Vec<File> = (1..=6)
        .map(|day| {
            note(
                &format!("Diary/2026-01-0{day}.md"),
                &format!("Theirs, {day}"),
            )
        })
        .chain([note("Home.md", "Mine"), note(".obsidian/app.json", "{}")])
        .collect();
    assert_eq!(existing(&stage, &others).await?, (8, 0));
    imported(&stage, &others).await?;
    assert_eq!(stage.count(count).await?, 13);
    stage.end().await
}

/// Whoever writes a file with the ids of things that they cannot open reaches none of them.
#[tokio::test]
async fn an_id_in_a_note_is_only_text() -> Result<()> {
    let stage = Stage::new().await?;
    let (page, person) = (stage.pages.diary.0, stage.world.a.member.id.0);
    let text = format!(
        "[a](zettel:page/{page}) [b](zettel:user/{person}) ![c](zettel:file/{page}) [[zettel:page/{page}]]\n"
    );
    let (_, report, _) = imported(&stage, &[note("a.md", &text)]).await?;
    assert_eq!(report.source, ImportSource::Markdown);
    let links = "SELECT count(*)::text FROM page_link l JOIN import_items i ON i.page_id = l.source_page_id";
    assert_eq!(stage.count(links).await?, 0);
    let told = report
        .warnings
        .iter()
        .find(|it| it.warning == ImportWarning::AddressAsText);
    assert_eq!(told.map(|it| it.count), Some(3));
    assert_eq!(
        stage
            .count("SELECT count(*)::text FROM notifications")
            .await?,
        0
    );
    stage.end().await
}

/// One odd file is no reason to refuse all others, and it is said which one it is.
#[tokio::test]
async fn a_file_that_stays_out_is_named() -> Result<()> {
    let stage = Stage::new().await?;
    let files = [
        note("Q: What.md", "A question"),
        note("blank.bmp", &"\0".repeat(3 << 20)),
        note("Notes/a.md", "x"),
        note("map.pdf", "%PDF"),
    ];
    let (import, report, _) = imported(&stage, &files).await?;
    // Two notes, their folder and the page of the loose files.
    assert_eq!((report.importable, report.skipped), (4, 1));
    let items = stage
        .items(&stage.world.a.member, import, "?state=skipped")
        .await?;
    let [item] = &items[..] else {
        anyhow::bail!("{items:?}");
    };
    let named =
        matches!(&item.note, zettel_api::ImportedNote::Shown { title, .. } if title == "blank.bmp");
    assert!(named, "{item:?}");
    assert_eq!(
        item.state,
        zettel_api::ImportItemState::Skipped {
            reason: zettel_api::ImportSkip::UnpacksTooFar
        }
    );
    // The same folder later: nothing is made twice, and a new file comes along.
    let mut later = files.to_vec();
    let more: Vec<File> = (1..=3)
        .map(|at| note(&format!("Notes/{at}.md"), "y"))
        .collect();
    later.extend(more);
    imported(&stage, &later).await?;
    later.push(note("Notes/new.pdf", "%PDF new"));
    let (_, report, root) = imported(&stage, &later).await?;
    assert_eq!(report.importable, 7);
    let pages = picture(&stage.test_db, root).await?.join("\n");
    assert!(
        pages.contains("Files") && pages.contains("new.pdf"),
        "{pages}"
    );
    assert!(!pages.contains("map.pdf"), "{pages}");
    stage.end().await
}

/// The page of a note stays as it is, also if the note shows a new picture now. That is on a page of its own then.
#[tokio::test]
async fn a_new_picture_of_a_note_that_stays_is_somewhere() -> Result<()> {
    let stage = Stage::new().await?;
    let mut files: Vec<File> = (1..=2)
        .map(|at| note(&format!("{at}.md"), "Mine"))
        .collect();
    files.push(note(".obsidian/app.json", "{}"));
    imported(&stage, &files).await?;
    // Nothing is changed, so it is the same folder, however small.
    assert_eq!(existing(&stage, &files).await?, (2, 2));
    files.extend((3..=6).map(|at| note(&format!("{at}.md"), "More")));
    imported(&stage, &files).await?;
    files[0].1 = b"Mine ![[new.png]]".to_vec();
    files.push(note("new.png", "PNG"));
    let (_, report, root) = imported(&stage, &files).await?;
    assert_eq!(report.importable, 7);
    let pages = picture(&stage.test_db, root).await?.join("\n");
    assert!(pages.contains("new.png"), "{pages}");
    stage.end().await
}
