//! What a report says about notes that once lost something without a word, or with the wrong one, from the upload to the
//! pages.

use anyhow::Result;
use zettel_api::{ImportStatus, ImportWarning as W, WarningTotal};
use zettel_test_support::trilium::{TriliumNote, export, picture};

use super::support::Stage;

/// Each warning with how often, and in how many notes.
fn told(warnings: &[WarningTotal]) -> Vec<(W, u32, u32)> {
    let told = warnings.iter().map(|it| (it.warning, it.count, it.notes));
    told.collect()
}

#[tokio::test]
async fn the_report_has_the_right_number_of_each_loss() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let marked = "<pre><code class=\"language-rust\"><a href=\"#l1\"></a>let a = 1;\n<a href=\"#l2\"></a>\
                  let b = <a href=\"https://a.example/spec\">spec</a>;</code></pre>";
    let pictures = "<p>one</p><img srcset=\"https://a.example/s.png 276w, https://a.example/l.png 700w\">\
                    <img srcset=\"nowhere.png 1x\" alt=\"gone\">";
    let php =
        "<p>before</p><?php if ($a > 1) { $b->c(); } ?><p>after</p><?xml:namespace prefix = o />";
    // Twice as many as are kept with their details, of two kinds.
    let many = (0..250).map(|n| {
        format!("<p><a href=\"javascript:{n}\">x</a><!-- {n} --><a href=\"{{note:widget000000}}\">y</a></p>")
    });
    let backend = "application/javascript;env=backend";
    let notes = [
        TriliumNote::text("marked000000", "Marked", marked),
        TriliumNote::text("pictures0000", "Pictures", pictures),
        TriliumNote::text("php000000000", "PHP", php),
        TriliumNote::text("many00000000", "Many", &many.collect::<String>()),
        TriliumNote::code("widget000000", "Widget", backend, "a < b && c();\n")
            .labelled("run", "hourly"),
        TriliumNote::code("snippet00000", "Snippet", backend, "d();\n"),
    ];
    let (import, report) = stage.ready(member, export(&notes)?).await?;
    let expected = [
        (W::CommentRemoved, 250, 1),
        (W::MissingImage, 1, 1),
        (W::LinkRemoved, 250, 1),
        (W::RemoteImageAsLink, 1, 1),
        (W::ScriptAsCode, 1, 1),
        (W::LinkInCode, 1, 1),
    ];
    assert_eq!(told(&report.warnings), expected);
    assert_eq!(
        (report.importable, report.skipped, report.unresolved_links),
        (6, 0, 0)
    );

    let root = stage
        .started(member, import, stage.pages.team.top())
        .await?;
    let done = stage.settled(member, import).await?;
    let ImportStatus::Done { outcome, .. } = &done else {
        anyhow::bail!("{done:?}");
    };
    assert_eq!((outcome.imported, outcome.failed), (6, 0));
    assert_eq!(told(&outcome.warnings), expected);
    let pages = picture(&stage.test_db, root).await?.join("\n");
    for there in [
        "\"language\":\"rust\",\"long_lines\":\"scroll\",\"text\":\"let a = 1;\\nlet b = spec;\"",
        "\"href\":\"https://a.example/spec\"",
        "\"href\":\"https://a.example/l.png\"",
        "\"language\":\"php\",\"long_lines\":\"scroll\",\"text\":\"<?php if ($a > 1) { $b->c(); } ?>\"",
        "\"text\":\"a < b && c();\\n\"",
        "\"text\":\"d();\\n\"",
        "\"href\":\"zettel:page/<widget000000>\"",
    ] {
        assert!(pages.contains(there), "{there} is not in\n{pages}");
    }
    for gone in ["javascript:", "namespace", "#l1"] {
        assert!(!pages.contains(gone), "{gone}");
    }
    stage.end().await
}
