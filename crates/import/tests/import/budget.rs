//! Small archives made to need a lot of memory or time.
//!
//! Each one is opened, and all its notes are converted, in a process of its own that may not use more than a fixed
//! amount of address space. If the ceiling is hit, that process is aborted and the test fails, without harm to the
//! machine it runs on. The time is not measured, because that says more about the machine: what is counted is how much
//! memory was asked for in all, which is the same everywhere.

use std::process::Command;

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_import::{ImportError, Limits, MetaError, Warning};
use zip::CompressionMethod;

use crate::support::{Outcomes, all, counted, imported, meta, note, open_with, skipped, zip_with};

/// 1 GiB. The test harness itself reserves a part of it for its threads.
const MAX_ADDRESS_SPACE_KIB: u32 = 1024 * 1024;

/// How much may be asked for in all, freed or not.
const MAX_WORK: u64 = 4 << 30;

/// Set in the process that does the work.
const INSIDE: &str = "ZETTEL_IMPORT_TEST_INSIDE";

type Outcome = Result<Outcomes, ImportError>;

/// Runs the test `name` again, under the ceiling, and there converts every note of the archive.
fn under_ceiling(
    name: &str,
    archive: impl FnOnce() -> Result<Vec<u8>>,
    check: impl FnOnce(Outcome) -> Result<()>,
) -> Result<()> {
    if std::env::var_os(INSIDE).is_some() {
        let archive = archive()?;
        let (outcome, asked_for) = counted(|| {
            open_with(archive, &Limits::default()).and_then(|mut export| all(&mut export))
        })?;
        anyhow::ensure!(asked_for < MAX_WORK, "asked for {asked_for} bytes in all");
        return check(outcome);
    }
    let output = Command::new("sh")
        .arg("-c")
        .arg(format!(
            "ulimit -v {MAX_ADDRESS_SPACE_KIB}; exec \"$0\" \"$@\""
        ))
        .arg(std::env::current_exe()?)
        .args(["--exact", name, "--nocapture"])
        .env(INSIDE, "1")
        .output()?;
    let report = String::from_utf8_lossy(&output.stderr);
    anyhow::ensure!(output.status.success(), "{}: {report}", output.status);
    let ran = String::from_utf8_lossy(&output.stdout).contains("1 passed");
    anyhow::ensure!(ran, "the test `{name}` was not found");
    Ok(())
}

/// An archive whose size is out of proportion to what it asks for.
fn pack(tree: &Value, files: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    let meta = meta(tree);
    let mut all: Vec<(&str, &[u8])> = vec![("!!!meta.json", &meta)];
    all.extend(files);
    let archive = zip_with(CompressionMethod::Deflated, &all)?;
    anyhow::ensure!(archive.len() < 200_000, "{} bytes", archive.len());
    Ok(archive)
}

fn page(id: &str, file: &str) -> Value {
    note(id, id, "text", "text/html", file)
}

/// An export of one note with this markup.
fn body(html: &str) -> Result<Vec<u8>> {
    pack(
        &json!([page("a", "a.html")]),
        &[("a.html", html.as_bytes())],
    )
}

fn is_converted(outcome: Outcome) -> Result<()> {
    let outcomes = outcome?;
    let [(_, page)] = imported(&outcomes)[..] else {
        anyhow::bail!("{:?}", skipped(&outcomes));
    };
    // The fallback would hide what the conversion costs.
    let mut warnings = page.warnings.iter().map(|counted| &counted.warning);
    anyhow::ensure!(warnings.all(|warning| *warning != Warning::MarkupTooComplex));
    Ok(())
}

#[test]
fn one_long_link_with_many_pieces_of_text() -> Result<()> {
    let html = format!(
        "<a href=\"https://a.example/{}\">{}</a>",
        "x".repeat(300_000),
        "<i>a</i>b".repeat(70_000)
    );
    under_ceiling(
        "budget::one_long_link_with_many_pieces_of_text",
        || body(&html),
        is_converted,
    )
}

#[test]
fn a_link_that_the_parser_repeats() -> Result<()> {
    let html = format!(
        "<p><a href=\"https://a.example/{}\">x{}",
        "x".repeat(8000),
        "<p>y".repeat(150_000)
    );
    under_ceiling(
        "budget::a_link_that_the_parser_repeats",
        || body(&html),
        is_converted,
    )
}

#[test]
fn many_links_to_a_file_with_long_names() -> Result<()> {
    under_ceiling(
        "budget::many_links_to_a_file_with_long_names",
        || {
            let mut owner = page("a", "a.html");
            owner["attachments"] = json!([{"attachmentId": "f", "title": "t".repeat(400_000),
                "mime": "m".repeat(100_000), "dataFileName": "f"}]);
            let links: String = (0..25_000)
                .map(|n| format!("<a href=f?{n}>x</a>y"))
                .collect();
            pack(&json!([owner]), &[("a.html", links.as_bytes()), ("f", b"")])
        },
        is_converted,
    )
}

#[test]
fn a_long_title_included_many_times() -> Result<()> {
    under_ceiling(
        "budget::a_long_title_included_many_times",
        || {
            let mut target = page("b", "b.html");
            target["title"] = json!("t".repeat(400_000));
            let html = "<section class=include-note data-note-id=b></section>".repeat(12_000);
            pack(
                &json!([page("a", "a.html"), target]),
                &[("a.html", html.as_bytes()), ("b.html", b"")],
            )
        },
        |outcome| {
            let outcomes = outcome?;
            let (_, page) = *imported(&outcomes).first().context("no note")?;
            // The title has 500 characters, and that 12,000 times is 6 MB.
            let length = page.document.plain_text().len();
            anyhow::ensure!((4 << 20..5 << 20).contains(&length), "{length} bytes");
            Ok(())
        },
    )
}

#[test]
fn many_notes_that_share_one_body() -> Result<()> {
    under_ceiling(
        "budget::many_notes_that_share_one_body",
        || {
            let notes: Vec<Value> = (0..2000)
                .map(|n| page(&format!("n{n}"), "a.html"))
                .collect();
            let html = "<p>x</p>".repeat(100_000);
            pack(&Value::from(notes), &[("a.html", html.as_bytes())])
        },
        |outcome| {
            // The others are among those that the tree has rejected.
            anyhow::ensure!(imported(&outcome?).len() == 1);
            Ok(())
        },
    )
}

/// 15 MB of metadata, most of it this item over and over. That is a small part of the largest accepted
/// size, to spare the unoptimised build. It is read as a stream, so more of it takes no more memory.
fn repeated(before: &str, item: &str, after: &str) -> Result<Vec<u8>> {
    let items = vec![item; 15_000_000 / (item.len() + 1)].join(",");
    metadata(&format!("{before}{items}{after}"))
}

fn metadata(files: &str) -> Result<Vec<u8>> {
    let json = format!(r#"{{"formatVersion":2,"files":[{files}]}}"#);
    // Not compressed, because this much repetition is refused as a bomb.
    zip_with(
        CompressionMethod::Stored,
        &[("!!!meta.json", json.as_bytes())],
    )
}

#[test]
fn millions_of_entries_that_are_not_notes() -> Result<()> {
    under_ceiling(
        "budget::millions_of_entries_that_are_not_notes",
        || repeated("", "0", ""),
        |outcome| match outcome {
            Err(ImportError::Meta(MetaError::TooManyNotes { limit: 120_000 })) => Ok(()),
            other => anyhow::bail!("{other:?}"),
        },
    )
}

#[test]
fn millions_of_attributes() -> Result<()> {
    under_ceiling(
        "budget::millions_of_attributes",
        || {
            repeated(
                r#"{"noteId":"a","type":"text","attributes":["#,
                "0       ",
                "]}",
            )
        },
        // They are malformed, and counted.
        is_converted,
    )
}

/// Each is short, but takes some memory of its own.
#[test]
fn millions_of_attachments() -> Result<()> {
    under_ceiling(
        "budget::millions_of_attachments",
        || {
            let attachment = r#"{"attachmentId":"x"}"#;
            repeated(r#"{"noteId":"a","attachments":["#, attachment, "]}")
        },
        is_refused,
    )
}

#[test]
fn millions_of_labels() -> Result<()> {
    under_ceiling(
        "budget::millions_of_labels",
        || {
            let label = r#"{"type":"label","name":"x"}"#;
            let note = format!(
                r#"{{"noteId":"a","attributes":[{}]}}"#,
                vec![label; 20].join(",")
            );
            repeated("", &note, "")
        },
        |outcome| {
            // All but one have the id of another.
            let outcomes = outcome?;
            anyhow::ensure!(imported(&outcomes).len() + skipped(&outcomes).len() == 1);
            Ok(())
        },
    )
}

/// One note that nobody can keep apart from the others while it is read.
#[test]
fn one_note_with_endless_metadata() -> Result<()> {
    under_ceiling(
        "budget::one_note_with_endless_metadata",
        || {
            let children = r#"{"noteId":"b","children":[]},"#.repeat(10);
            let text = "x".repeat(33 << 20);
            metadata(&format!(
                r#"{{"noteId":"a","children":[{children}0],"x":"{text}"}}"#
            ))
        },
        is_refused,
    )
}

/// Each is short enough, and all of them are open at once.
#[test]
fn notes_in_each_other_with_long_metadata() -> Result<()> {
    under_ceiling(
        "budget::notes_in_each_other_with_long_metadata",
        || {
            let note = format!(r#"{{"x":"{}","children":["#, "x".repeat(6 << 20));
            metadata(&format!("{}{}", note.repeat(6), "]}".repeat(6)))
        },
        is_refused,
    )
}

fn is_refused(outcome: Outcome) -> Result<()> {
    match outcome {
        Err(ImportError::Meta(MetaError::TooManyDetails)) => Ok(()),
        other => anyhow::bail!("{:?}", other.map(|outcomes| outcomes.len())),
    }
}

#[test]
fn millions_of_unknown_fields() -> Result<()> {
    under_ceiling(
        "budget::millions_of_unknown_fields",
        || repeated(r#"{"noteId":"a","type":"text","#, r#""x":0"#, "}"),
        is_converted,
    )
}

#[test]
fn deep_folders_with_long_names() -> Result<()> {
    under_ceiling(
        "budget::deep_folders_with_long_names",
        || {
            let folder = format!(r#"{{"dirFileName":"{}","children":["#, "d".repeat(80));
            let clone = r#"{"noteId":"a","isClone":true,"dataFileName":"f"}"#;
            let clones = vec![clone; 50_000].join(",");
            metadata(&format!("{}{clones}{}", folder.repeat(48), "]}".repeat(48)))
        },
        is_refused,
    )
}

#[test]
fn a_list_whose_class_is_long() -> Result<()> {
    let html = format!(
        "<ul class=\"{}\">{}</ul>",
        "x".repeat(500_000),
        "<li>a".repeat(80_000)
    );
    under_ceiling(
        "budget::a_list_whose_class_is_long",
        || body(&html),
        is_converted,
    )
}

#[test]
fn a_figure_whose_style_is_long() -> Result<()> {
    let html = format!(
        "<figure style=\"{}\">{}</figure>",
        "a:b;".repeat(120_000),
        "<img src='data:image/png;base64,AA=='>".repeat(14_000)
    );
    under_ceiling(
        "budget::a_figure_whose_style_is_long",
        || body(&html),
        is_converted,
    )
}

#[test]
fn an_item_with_many_checkboxes() -> Result<()> {
    let html = format!(
        "<ul><li>{}{}</ul>",
        "<i></i>".repeat(60_000),
        "<input type=checkbox>".repeat(20_000)
    );
    under_ceiling(
        "budget::an_item_with_many_checkboxes",
        || body(&html),
        is_converted,
    )
}

#[test]
fn an_endless_supply_of_links_and_warnings() -> Result<()> {
    let html: String = (0..15_000)
        .map(|n| format!("<a href=no{n}>{n}</a><x{n}></x{n}><!--{n}-->"))
        .collect();
    under_ceiling(
        "budget::an_endless_supply_of_links_and_warnings",
        || body(&html),
        |outcome| {
            let outcomes = outcome?;
            let (_, page) = *imported(&outcomes).first().context("no note")?;
            let links = &page.unresolved_links;
            anyhow::ensure!(links.items.len() == 1000 && links.total() == 15_000);
            // Two kinds that have details.
            anyhow::ensure!(page.warnings.len() <= 202);
            Ok(())
        },
    )
}

/// Every attribute that means something, on elements that the parser repeats in each later
/// paragraph.
#[test]
fn long_attributes_on_repeated_elements() -> Result<()> {
    let attributes = [
        "alt",
        "checked",
        "class",
        "color",
        "colspan",
        "data",
        "data-href",
        "data-note-id",
        "data-title",
        "data-trilium-h1",
        "data-trilium-task-state",
        "data-url",
        "href",
        "rowspan",
        "src",
        "srcset",
        "start",
        "style",
        "type",
        "url",
    ];
    under_ceiling(
        "budget::long_attributes_on_repeated_elements",
        || {
            let mut files = Vec::new();
            for (n, name) in attributes.iter().enumerate() {
                let tag = ["b", "font", "a"][n % 3];
                // No spaces: too many of them would already stop the parser.
                let long = format!("https://a.example/{}", "x".repeat(400_000));
                let html = format!("<p><{tag} {name}=\"{long}\">{}", "<p> ".repeat(30_000));
                files.push((format!("{n}.html"), html));
            }
            let notes: Vec<Value> = files
                .iter()
                .map(|(file, _)| page(&file[..2], file))
                .collect();
            let meta = meta(&Value::from(notes));
            let mut all: Vec<(&str, &[u8])> = vec![("!!!meta.json", &meta)];
            all.extend(
                files
                    .iter()
                    .map(|(file, html)| (file.as_str(), html.as_bytes())),
            );
            zip_with(CompressionMethod::Stored, &all)
        },
        |outcome| {
            let outcomes = outcome?;
            let pages = imported(&outcomes);
            anyhow::ensure!(pages.len() == attributes.len());
            let mut warnings = pages.iter().flat_map(|(_, page)| &page.warnings);
            anyhow::ensure!(warnings.all(|w| w.warning != Warning::MarkupTooComplex));
            Ok(())
        },
    )
}

/// Costs that nothing in particular guards against: the budget on work has to stop them.
#[test]
fn work_that_multiplies() -> Result<()> {
    let many = |what: &str, times: usize| what.repeat(times);
    let attributes: String = (0..900).map(|n| format!(" a{n}")).collect();
    let bodies = [
        // Blocks that move up through many containers.
        format!("{}{}", many("<figure>", 140), many("<hr>", 100_000)),
        // Text that every one of many containers has to look at.
        format!(
            "{}{}",
            many("<span data-url=x>", 140),
            many("<i> </i>", 40_000)
        ),
        // Attributes that the parser clones for every paragraph, and compares for every element.
        format!("<p><b{attributes}>{}", many("<p>y", 60_000)),
        format!(
            "{}{}",
            many(&format!("<b{attributes}>"), 100),
            many("<b a0></b>", 60_000)
        ),
        // End tags without a start, each of which has the parser look at all open elements.
        format!("{}{}", many("<div>", 140), many("</li>", 400_000)),
        // The longest CSS that is still looked at, first without and then with colours.
        format!(
            "<p><font style=\"{}\">{}",
            many("a:b;", 250),
            many("<p>y", 60_000)
        ),
        format!(
            "<p><font style=\"{}\">{}",
            many("color:q;", 120),
            many("<p>y", 60_000)
        ),
    ];
    under_ceiling(
        "budget::work_that_multiplies",
        || {
            let names: Vec<String> = (0..bodies.len()).map(|n| format!("n{n}")).collect();
            let notes: Vec<Value> = names.iter().map(|name| page(name, name)).collect();
            let meta = meta(&Value::from(notes));
            let mut all: Vec<(&str, &[u8])> = vec![("!!!meta.json", &meta)];
            all.extend(
                names
                    .iter()
                    .zip(&bodies)
                    .map(|(name, body)| (name.as_str(), body.as_bytes())),
            );
            zip_with(CompressionMethod::Stored, &all)
        },
        |outcome| {
            for (id, page) in imported(&outcome?) {
                let mut warnings = page.warnings.iter().map(|w| &w.warning);
                let is_reported = warnings.any(|w| *w == Warning::MarkupTooComplex);
                anyhow::ensure!(is_reported, "{id}");
            }
            Ok(())
        },
    )
}

/// Tags whose end is only found inside a quoted value, for the text-only fallback.
#[test]
fn tags_without_an_end_in_the_fallback() -> Result<()> {
    let html = format!("{}{}", "<div>".repeat(200), "<a b=\">\"".repeat(128_000));
    under_ceiling(
        "budget::tags_without_an_end_in_the_fallback",
        || body(&html),
        |outcome| {
            anyhow::ensure!(imported(&outcome?).len() == 1);
            Ok(())
        },
    )
}
