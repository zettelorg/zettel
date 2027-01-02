//! Exports of Notion in both of their forms, and what becomes of them.

use anyhow::Result;
use zettel_api::{ImportReport, ImportSource, ImportStatus, ImportWarning, PageId, UnlinkedChoice};
use zettel_test_support::notion::{Packed, export, html, markdown};
use zettel_test_support::trilium::picture;
use zettel_test_support::vault::File;

use super::everything::compare;
use super::support::Stage;

/// What the databases below a page have: their columns with the options, and the values of each row.
const DATABASES: &str = "
    SELECT p.title || ' has ' || string_agg(format('%s %s%s', t.name, t.type, coalesce(
             (SELECT ' [' || string_agg(o.name || ' ' || o.color, ', ' ORDER BY o.position) || ']' FROM property_options o
               WHERE o.property_id = t.id AND o.workspace_id = t.workspace_id), '')), '; ' ORDER BY c.position)
      FROM databases d JOIN pages p ON p.id = d.page_id AND p.workspace_id = d.workspace_id
      JOIN database_columns c ON c.database_id = d.page_id AND c.workspace_id = d.workspace_id
      JOIN properties t ON t.id = c.property_id AND t.workspace_id = c.workspace_id
      JOIN import_items i ON i.page_id = p.id
     GROUP BY p.id, p.title ORDER BY p.title";

const VALUES: &str = "
    SELECT p.title || ': ' || string_agg(format('%s = %s', t.name, coalesce(v.text_value, v.number_value::text, v.first_day::text
             || coalesce(' to ' || v.last_day::text, ''), o.name, '-> ' || q.title, 'ticked')), '; ' ORDER BY t.name, o.position)
      FROM property_values v JOIN pages p ON p.id = v.page_id AND p.workspace_id = v.workspace_id
      JOIN properties t ON t.id = v.property_id AND t.workspace_id = v.workspace_id
      JOIN import_items i ON i.page_id = p.id
      LEFT JOIN property_options o ON o.id = v.option_id AND o.workspace_id = v.workspace_id
      LEFT JOIN pages q ON q.id = v.target_page_id AND q.workspace_id = v.workspace_id
     GROUP BY p.id, p.title ORDER BY p.title";

async fn imported(stage: &Stage, zip: Vec<u8>) -> Result<(ImportReport, u32, PageId)> {
    let member = &stage.world.a.member;
    let (import, report) = stage.ready(member, zip).await?;
    let place = stage.pages.team.top();
    let started = stage
        .start(member, import, place, &[], UnlinkedChoice::Append)
        .await?;
    assert_eq!(started.status, 200);
    let ImportStatus::Done {
        root_page_id,
        outcome,
        ..
    } = stage.settled(member, import).await?
    else {
        anyhow::bail!("it did not come to its end");
    };
    assert_eq!(outcome.failed, 0);
    assert_eq!(outcome.imported + outcome.existing, report.importable);
    Ok((report, outcome.existing, root_page_id))
}

async fn becomes(files: &[File], expected: &str) -> Result<()> {
    let stage = Stage::new().await?;
    let (report, _, root) = imported(&stage, export(files, 1, Packed::Stored)?).await?;
    assert_eq!(report.source, ImportSource::Notion);
    let mut lines = vec!["What the report says:".to_owned()];
    let types = report.by_type.iter();
    lines.extend(types.map(|it| format!("{} {}", it.importable, it.note_type)));
    let warnings = report.warnings.iter();
    lines.extend(warnings.map(|it| format!("{} {}", it.count, it.warning.as_str())));
    lines.push(String::new());
    lines.extend(picture(&stage.test_db, root).await?);
    lines.push("\nWhat they have beside that:".to_owned());
    let more = "SELECT concat_ws(' ', title, icon, CASE WHEN created_at < now() - interval '1 day'
                      THEN to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI') END) FROM pages p
                 WHERE EXISTS (SELECT 1 FROM import_items i WHERE i.page_id = p.id)
                   AND (icon IS NOT NULL OR created_at < now() - interval '1 day') ORDER BY title";
    lines.extend(stage.texts(more).await?);
    lines.push("\nWhat is in the databases:".to_owned());
    lines.extend(stage.texts(DATABASES).await?);
    lines.extend(stage.texts(VALUES).await?);
    lines.push(String::new());
    compare(&lines.join("\n"), expected)?;
    let links = "SELECT count(*)::text FROM public_links";
    assert_eq!(stage.count(links).await?, 0);
    stage.end().await
}

#[tokio::test]
async fn a_workspace_in_markdown_becomes_exactly_these_pages() -> Result<()> {
    becomes(&markdown(), "notion-markdown.txt").await
}

#[tokio::test]
async fn a_workspace_in_html_becomes_exactly_these_pages() -> Result<()> {
    becomes(&html(), "notion-html.txt").await
}

/// A page is known by its id, whatever it is called and wherever it is by now, and a row that has no file by its database and its
/// title. What is new comes along, and its values go into the columns that are there.
#[tokio::test]
async fn importing_twice_makes_nothing_twice() -> Result<()> {
    let stage = Stage::new().await?;
    let mut files = markdown();
    let (first, existing, _) = imported(&stage, export(&files, 1, Packed::Stored)?).await?;
    assert_eq!(existing, 0);
    let pages = "SELECT count(*)::text FROM pages";
    let before = stage.count(pages).await?;
    let (_, existing, _) = imported(&stage, export(&files, 3, Packed::Deflated)?).await?;
    assert_eq!(existing, first.importable);
    // The page that everything of an import goes under.
    assert_eq!(stage.count(pages).await?, before + 1);

    for (path, text) in &mut files {
        if path.ends_with("_all.csv") {
            text.extend(b"Dill,7,Yes,Herb,warm,,,,,\r\n");
        }
        *path = path.replace("Tools ", "All tools ");
    }
    let (report, existing, _) = imported(&stage, export(&files, 1, Packed::Stored)?).await?;
    assert_eq!(
        (report.importable, existing),
        (first.importable + 1, first.importable)
    );
    let dill = "SELECT count(*)::text FROM property_values v JOIN pages p ON p.id = v.page_id
                 JOIN pages d ON d.id = p.parent_id WHERE p.title = 'Dill' AND d.title = 'Plants'";
    assert_eq!(stage.count(dill).await?, 4, "amount, ready, kind and a tag");
    stage.end().await
}

/// In both forms the ids are the same, so the one finds what the other has made.
#[tokio::test]
async fn html_finds_what_markdown_has_made() -> Result<()> {
    let stage = Stage::new().await?;
    let (first, ..) = imported(&stage, export(&markdown(), 1, Packed::Stored)?).await?;
    let (report, existing, _) = imported(&stage, export(&html(), 1, Packed::Stored)?).await?;
    // Also the folder, which is known by its name, and the row that has no file, by its database and its title.
    assert_eq!(existing, report.importable, "{report:?}, and {first:?}");
    stage.end().await
}

/// Whoever can write a file can write any id into it. None of them is one of this workspace.
#[tokio::test]
async fn an_id_in_the_file_is_nothing_here() -> Result<()> {
    let stage = Stage::new().await?;
    let secret = stage.pages.diary.0.simple();
    let text = format!(
        "# A\n\n[x](https://www.notion.so/{secret}) [y](zettel:page/{})\n",
        stage.pages.diary.0
    );
    let files = [(format!("A {secret}.md"), text.into_bytes())];
    let (report, existing, _) = imported(&stage, export(&files, 1, Packed::Stored)?).await?;
    assert_eq!((report.importable, existing), (1, 0));
    let links =
        "SELECT count(*)::text FROM page_link l JOIN import_items i ON i.page_id = l.source_page_id
                  JOIN pages p ON p.id = l.target_page_id WHERE p.title = 'Diary'";
    assert_eq!(stage.count(links).await?, 0);
    let told = report
        .warnings
        .iter()
        .find(|it| it.warning == ImportWarning::AddressAsText);
    assert_eq!(told.map(|it| it.count), Some(1));
    stage.end().await
}

/// Whatever somebody has written into a cell, the import comes to its end, and nothing of it is gone.
#[tokio::test]
async fn a_cell_that_fits_on_no_page_ends_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    let cell = "line\n".repeat(60_000);
    let table = format!("Name,Note\nLong,\"{cell}\"\nShort,x\nOpen,\"never closed\n{cell}");
    let files = [(format!("T {}.csv", "b".repeat(32)), table.into_bytes())];
    let (report, existing, _) = imported(&stage, export(&files, 1, Packed::Stored)?).await?;
    assert_eq!((report.importable, existing), (4, 0));
    let files = "SELECT p.title || ' ' || f.name || ' ' || b.size_bytes FROM files f JOIN pages p ON p.id = f.page_id
                   JOIN blobs b ON b.id = f.blob_id ORDER BY p.title";
    assert_eq!(
        stage.texts(files).await?,
        ["Long Note.txt 299999", "Open Note.txt 300012"]
    );
    stage.end().await
}
