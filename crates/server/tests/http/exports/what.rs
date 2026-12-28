//! What is in the archive.

use anyhow::{Context as _, Result};
use zettel_api::{ExportFormat, PageBody};
use zettel_export::{Exported, PageContent, Why};

use zettel_test_support::fixtures::Bodies;

use super::support::{By, Stage};

/// The page with every kind of block, its file, and the page below it that cannot be read.
#[tokio::test]
async fn a_page_is_there_as_text_and_whole_for_zettel() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, extended) = (&stage.world.a, stage.pages.extended);
    let member = By::Person(&a.member);
    let export = stage
        .export(member, &format!("/pages/{}/export", extended.0))
        .await?;
    let damaged = stage.bodies.damaged;
    assert_eq!(
        export.names,
        [
            "Notes for Gus.md".to_owned(),
            format!("zettel/pages/{}.json", extended.0),
            "Notes for Gus/_files/report.pdf".to_owned(),
            "Notes for Gus/Broken.md".to_owned(),
            format!("zettel/pages/{}.json", damaged.0),
            "Left out.txt".to_owned(),
            "zettel/export.json".to_owned(),
        ]
    );
    // Byte for byte.
    assert_eq!(
        export.bytes("Notes for Gus/_files/report.pdf")?,
        stage.bodies.file_content
    );

    // What the API gives as blocks is what is there for Zettel: nothing is lost on the way out.
    let blocks = stage
        .get(member, &format!("/pages/{}/body", extended.0))
        .await?;
    let blocks: PageBody = blocks.json()?;
    let record = export.record(extended)?;
    let PageContent::Whole { blocks: exported } = &record.content else {
        anyhow::bail!("its content is missing");
    };
    assert_eq!(exported, &blocks.blocks);
    assert_eq!(exported, &stage.bodies.written);
    assert_eq!(record.path, "Notes for Gus.md");
    assert_eq!(record.files.len(), 1);
    assert_eq!(record.files[0].path, "Notes for Gus/_files/report.pdf");
    assert_eq!(record.files[0].file.id, stage.bodies.file);
    let text = export.text("Notes for Gus.md")?;
    assert!(
        text.starts_with("---\ntitle: \"Notes for Gus\"\n"),
        "{text}"
    );
    // The blocks of the fixtures show a file that the page does not have. It keeps the address that Zettel has
    // for it, and nothing says that it is missing: it was never to be in this export.
    assert!(text.contains("](zettel:file/"), "{text}");

    // A page that cannot be read is said to be so, and the rest is there.
    assert_eq!(export.record(damaged)?.content, PageContent::Damaged);
    let manifest = export.manifest()?;
    assert_eq!(manifest.exported, Exported::Page { page_id: extended });
    assert_eq!(manifest.content, ExportFormat::Markdown);
    assert_eq!((manifest.counts.pages, manifest.counts.files), (2, 1));
    assert_eq!(
        manifest.counts.file_bytes,
        u64::try_from(stage.bodies.file_content.len())?
    );
    let left: Vec<_> = manifest
        .left_out
        .iter()
        .map(|left| (left.why, left.page_id))
        .collect();
    assert_eq!(left, [(Why::Damaged, damaged)]);
    assert!(
        export
            .text("Left out.txt")?
            .contains("Notes for Gus/Broken.md")
    );
    assert_eq!(manifest.workspace.id, a.id);
    stage.db.close().await
}

#[tokio::test]
async fn as_html_it_can_be_read_without_any_program_and_runs_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let export = stage
        .export(By::Person(&a.member), "/export?format=html")
        .await?;
    let manifest = export.manifest()?;
    assert_eq!(manifest.content, ExportFormat::Html);
    let index = export.text("index.html")?;
    for page in [
        "General/Plan.html",
        "General/Plan/Budget.html",
        "Shared%20with%20me/Minutes.html",
    ] {
        assert!(
            index.contains(&format!("href=\"{page}\"")),
            "{page}: {index}"
        );
    }
    let pages = export.names.iter().filter(|name| name.ends_with(".html"));
    for name in pages {
        let html = export.text(name)?;
        assert!(html.starts_with("<!doctype html>"), "{name}");
        let policy = "http-equiv=\"Content-Security-Policy\" content=\"default-src ";
        assert!(html.contains(policy), "{name}");
        for live in [
            "<script",
            "<iframe",
            "<object",
            "<embed",
            "<form",
            " on",
            "javascript:",
        ] {
            let found = html
                .match_indices(live)
                .map(|(at, _)| &html[at..(at + 40).min(html.len())]);
            let found: Vec<_> = found.filter(|part| is_live(part)).collect();
            assert!(found.is_empty(), "{name}: {found:?}");
        }
    }
    // The same blocks as for Markdown: what is for Zettel does not depend on the text beside it.
    let extended = stage.pages.extended;
    let PageContent::Whole { blocks } = export.record(extended)?.content else {
        anyhow::bail!("its content is missing");
    };
    assert_eq!(blocks, stage.bodies.written);
    stage.db.close().await
}

/// Whether what begins like an attribute that runs something is one: ` on…=` right in a tag.
fn is_live(part: &str) -> bool {
    let Some(rest) = part.strip_prefix(" on") else {
        return true;
    };
    let name: String = rest.chars().take_while(char::is_ascii_alphabetic).collect();
    !name.is_empty() && rest[name.len()..].starts_with('=')
}

/// A link to a page goes to the file of that page, from wherever it is, and stays a link of Zettel to a page
/// that is not in the archive.
#[tokio::test]
async fn links_lead_to_the_pages_in_the_archive() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    let member = By::Person(&a.member);
    let bodies = Bodies::new(&stage.db, a).await?;
    bodies.mark(pages.child, "See", pages.extended).await?;
    bodies.mark(pages.restricted, "See", pages.extended).await?;
    let all = stage
        .export(member, &format!("/pages/{}/export", pages.root.0))
        .await?;
    let budget = all.text("Plan/Budget.md")?;
    assert!(budget.contains("(Notes%20for%20Gus.md)"), "{budget}");
    let salaries = all.text("Plan/Budget/Salaries.md")?;
    assert!(salaries.contains("(../Notes%20for%20Gus.md)"), "{salaries}");
    let as_html = format!("/pages/{}/export?format=html", pages.root.0);
    let html = stage.export(member, &as_html).await?;
    let budget = html.text("Plan/Budget.html")?;
    assert!(
        budget.contains("href=\"Notes%20for%20Gus.html\""),
        "{budget}"
    );

    // Alone, the page links to one that is elsewhere.
    let alone = stage
        .export(member, &format!("/pages/{}/export", pages.child.0))
        .await?;
    let budget = alone.text("Budget.md")?;
    let outside = format!("(zettel:page/{})", pages.extended.0);
    assert!(budget.contains(&outside), "{budget}");
    let record = alone.record(pages.child)?;
    let content = serde_json::to_string(&record.content)?;
    assert!(content.contains(&pages.extended.0.to_string()), "{content}");
    drop(all.manifest().context("the first archive is not whole")?);
    stage.db.close().await
}
