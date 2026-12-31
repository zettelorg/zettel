//! An import that a server of version 0.3.0 has begun, and that goes on after the update. That one left out scripts, which
//! are pages today.

use zettel_api::{ImportItemState, ImportReport, ImportSkip, PartOf, SkipCount};
use zettel_test_support::trilium::picture;

use super::*;

/// "Journal", in it the script "Client", in that "Below", and links between them.
fn zip() -> Result<Vec<u8>> {
    let html = "<p><a href=\"{note:client000000}\">the client</a> and <a href=\"{note:below0000000}\">more</a></p>\
                <section class=\"include-note\" data-note-id=\"client000000\">&nbsp;</section>";
    let below = "<p>See <a href=\"{note:journal00000}\">above</a>.</p>";
    let below = TriliumNote::text("below0000000", "Below", below);
    let mime = "application/javascript;env=backend";
    let client = TriliumNote::code("client000000", "Client", mime, "run();").label("run");
    export(&[TriliumNote::text("journal00000", "Journal", html).child(client.child(below))])
}

/// The rows as that server has stored them.
const OLDER: [&str; 2] = [
    "UPDATE import_items SET state = 'skipped', skip_reason = 'script', page_id = NULL, warnings = '[]', is_read = FALSE
      WHERE source_id = 'client000000'",
    "UPDATE import_items SET parent_ordinal = 0, warnings = '[{\"warning\": \"parent_not_imported\", \"count\": 1}]'
      WHERE source_id = 'below0000000'",
];

/// And its report.
const OLDER_REPORT: &str = r#"UPDATE imports SET report = report || '{"importable": 2, "skipped": 1,
    "skipped_by": [{"reason": "script", "notes": 1}],
    "by_type": [{"note_type": "code", "importable": 0, "skipped": 1},
                {"note_type": "text", "importable": 2, "skipped": 0}]}'"#;

impl Rig {
    async fn run_all(&self, statements: &[&'static str]) -> Result<()> {
        for statement in statements {
            self.test_db.run(statement, &[]).await?;
        }
        Ok(())
    }

    /// Goes on with it as a server that has just started.
    async fn until_ready(&mut self, id: ImportId) -> Result<ImportReport> {
        self.between = Between::default();
        for _ in 0..20 {
            if let ImportStatus::Ready { report, .. } = self.import(id).await?.status {
                return Ok(report);
            }
            self.turn().await;
        }
        anyhow::bail!("{:?}", self.import(id).await?.status)
    }

    /// Runs it, and returns the pages that it has made.
    async fn pages_of(&mut self, id: ImportId) -> Result<Vec<String>> {
        let outcome = self.outcome(id).await?;
        let ImportStatus::Done {
            root_page_id,
            report,
            ..
        } = self.import(id).await?.status
        else {
            anyhow::bail!("it is not done");
        };
        let made = outcome.imported + outcome.failed + outcome.existing;
        assert_eq!((made, outcome.skipped), (report.importable, report.skipped));
        assert_eq!(report.importable + report.skipped, report.notes_in_export);
        let mut lines = picture(&self.test_db, root_page_id).await?;
        lines.retain(|line| !line.trim_start().starts_with("- "));
        Ok(lines)
    }
}

/// The list and the report are kept as they were, whether the contents were read or not.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_was_listed_as_skipped_stays_so_and_the_next_import_brings_it() -> Result<()> {
    for is_read in [false, true] {
        let mut rig = Rig::new(Setting::default()).await?;
        let id = rig.upload(&zip()?).await?;
        let listed = "SELECT 'yes' FROM imports WHERE report IS NOT NULL";
        while rig.test_db.texts(listed, &[]).await?.is_empty() {
            rig.turn().await;
        }
        if is_read {
            rig.until_ready(id).await?;
        }
        rig.run_all(&OLDER).await?;
        rig.run_all(&[OLDER_REPORT]).await?;
        let report = rig.until_ready(id).await?;
        let reason = ImportSkip::Script;
        assert_eq!(report.skipped_by, [SkipCount { reason, notes: 1 }]);
        rig.start(id).await?;
        let pages = rig.pages_of(id).await?;
        let text = |text: &str| format!(r#"{{"marks":[],"text":"{text}","type":"text"}}"#);
        let to = |note: &str, text: &str| {
            let href = format!(r#"{{"href":"zettel:page/<{note}>","type":"link"}}"#);
            format!(r#"{{"marks":[{href}],"text":"{text}","type":"text"}}"#)
        };
        // Of the links to the script there are the words, or its title.
        let journal = [text("the client and "), to("below0000000", "more")].join(",");
        let below = [text("See "), to("journal00000", "above"), text(".")].join(",");
        let expected = [
            r##"# "Imported from Trilium" the root made"##.to_owned(),
            r##"    # "Journal" journal00000 imported"##.to_owned(),
            format!(r#"      paragraph {{"text":[{journal}]}}"#),
            format!(r#"      paragraph {{"text":[{}]}}"#, text("Client")),
            r##"        # "Below" below0000000 imported"##.to_owned(),
            format!(r#"          paragraph {{"text":[{below}]}}"#),
        ];
        assert_eq!(pages, expected);

        // The next one finds that the script has no page yet, and puts it where it was.
        let again = rig.started(&zip()?).await?;
        let outcome = rig.outcome(again).await?;
        assert_eq!(
            (outcome.imported, outcome.existing, outcome.skipped),
            (1, 2, 0)
        );
        let places =
            "SELECT p.title || ' in ' || a.title FROM pages p JOIN pages a ON a.id = p.parent_id
              WHERE p.title IN ('Client', 'Below') ORDER BY 1";
        let places = rig.test_db.texts(places, &[]).await?;
        let places: Vec<String> = places.into_iter().flatten().collect();
        assert_eq!(places, ["Below in Journal", "Client in Journal"]);
        rig.end().await?;
    }
    Ok(())
}

/// Nobody has seen anything of a list that is not complete, so it is made as today.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_list_that_was_only_begun_is_begun_anew() -> Result<()> {
    let mut rig = Rig::new(Setting::default()).await?;
    let id = rig.upload(&zip()?).await?;
    rig.turn().await;
    rig.run_all(&OLDER).await?;
    // It was stopped before "Below".
    let stopped = [
        "DELETE FROM import_items WHERE source_id = 'below0000000'",
        "UPDATE import_items SET is_read = FALSE",
        "UPDATE imports SET status = 'analysing', report = NULL, ready_at = NULL, record_bytes = 0",
    ];
    rig.run_all(&stopped).await?;
    let report = rig.until_ready(id).await?;
    assert_eq!((report.importable, report.skipped), (3, 0));
    let scope = rig.scope(&rig.world.a.member).await?;
    let items = rig
        .db
        .import_items(&scope, id, (None, None), PartOf::default());
    let items = items.await?.items;
    let states: Vec<_> = items.iter().map(|item| item.state).collect();
    assert_eq!(states, [ImportItemState::Pending; 3]);
    rig.start(id).await?;
    let mut titles = rig.pages_of(id).await?;
    titles.retain(|line| line.trim_start().starts_with('#'));
    assert_eq!(
        titles,
        [
            r##"# "Imported from Trilium" the root made"##,
            r##"    # "Journal" journal00000 imported"##,
            r##"        # "Client" client000000 imported"##,
            r##"            # "Below" below0000000 imported"##,
        ]
    );
    rig.end().await
}
