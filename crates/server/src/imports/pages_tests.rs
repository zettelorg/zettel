//! How many notes go together. All of it is counted: while a batch is stored, others wait.

use anyhow::Result;
use zettel_api::PageId;
use zettel_db::imports::ImportChoices;
use zettel_test_support::trilium::{TriliumNote, export};

use super::super::testing::{InMemory, session};
use super::*;

const MIB: usize = 1 << 20;

/// How many notes there are in each batch.
fn batches(notes: &[TriliumNote], room: usize) -> Result<Vec<usize>> {
    let mut session: InMemory = session(export(notes)?)?;
    session.room = room;
    let choices = ImportChoices {
        tags: Vec::new(),
        public: Vec::new(),
        unlinked_attachments: UnlinkedChoice::Leave,
    };
    let wishes = Wishes::new(PageId::generate(), &choices);
    let pending = (0..notes.len()).map(|number| PendingNote {
        ordinal: ItemOrdinal(u32::try_from(number).unwrap()),
        unlinked: Vec::new(),
        warnings: Vec::new(),
    });
    let pending: Vec<_> = pending.collect();
    let mut rest = &pending[..];
    let mut batches = Vec::new();
    while !rest.is_empty() {
        let bounds = Bounds {
            room,
            is_over: &|| false,
        };
        let some = draft_some(&mut session, &wishes, rest, (Care::None, bounds))?;
        let whole = some.iter().filter(|it| it.outcome == PageOutcome::Imported);
        assert_eq!(whole.count(), some.len(), "all of them fit");
        batches.push(some.len());
        rest = &rest[some.len()..];
    }
    Ok(batches)
}

/// So many notes, each with this in it.
fn alike(count: usize, html: impl Fn(usize) -> String) -> Vec<TriliumNote> {
    let notes = (0..count)
        .map(|number| TriliumNote::text(&format!("note{number:08}"), "Note", &html(number)));
    notes.collect()
}

#[test]
fn a_batch_ends_before_it_is_too_much() -> Result<()> {
    let plenty = 512 * MIB;
    let short = alike(60, |_| "<p>x</p>".to_owned());
    assert_eq!(batches(&short, plenty)?, [25, 25, 10]);

    // A hundred files.
    let pictures = (0..10).map(|number: usize| {
        let of = |picture: usize| format!("file{number:04}{picture:04}");
        let html: String = (0..40)
            .map(|it| format!("<img src=\"{{file:{}}}\">", of(it)))
            .collect();
        let note = TriliumNote::text(&format!("note{number:08}"), "Note", &html);
        (0..40).fold(note, |note, it| {
            note.attach(&of(it), &of(it), "image", &[1])
        })
    });
    assert_eq!(
        batches(&pictures.collect::<Vec<_>>(), plenty)?,
        [3, 3, 3, 1]
    );

    // 32 MiB, most of it in files.
    let large = (0..7_u8).map(|number| {
        let file = format!("file{number:08}");
        let html = format!("<img src=\"{{file:{file}}}\">");
        TriliumNote::text(&format!("note{number:08}"), "Note", &html).attach(
            &file,
            &file,
            "image",
            &vec![number; 11 * MIB],
        )
    });
    assert_eq!(batches(&large.collect::<Vec<_>>(), plenty)?, [3, 3, 1]);

    // 10,000 blocks.
    let long = alike(6, |_| "<p>x</p>".repeat(4_000));
    assert_eq!(batches(&long, plenty)?, [3, 3]);

    // 10,000 links to other pages: each is a row.
    let linked = alike(525, |number| {
        let links = (25..525).map(|to| format!("<a href=\"#root/note{to:08}\">x</a> "));
        let links = links.filter(|_| number < 25).collect::<String>();
        format!("<p>{links}</p>")
    });
    assert_eq!(batches(&linked, plenty)?[0], 20);
    Ok(())
}

/// On a small server fewer of them go together, and none is left out for that.
#[test]
fn a_batch_ends_when_there_is_no_more_memory_for_it() -> Result<()> {
    let long = alike(12, |_| "<p>x</p>".repeat(700));
    assert_eq!(batches(&long, 512 * MIB)?, [12]);
    let few = batches(&long, 16 * MIB)?;
    assert!(few.len() > 1, "{few:?}");
    assert_eq!(few.iter().sum::<usize>(), 12);
    Ok(())
}

/// What an import asks for is what it takes: nobody else would know of the rest.
#[test]
fn a_note_takes_no_more_memory_than_it_may() -> Result<()> {
    let links = (0..3_000).map(|n| format!("<a href=\"https://a.example/{n}\">x</a> "));
    for html in [
        "<p>word word</p>".repeat(3_000),
        "<p><b>x</b> <i>y</i> z</p>".repeat(3_000),
        format!("<p>{}</p>", "word ".repeat(200_000)),
        links.collect(),
        format!(
            "<table>{}</table>",
            "<tr><td>a</td><td>b</td></tr>".repeat(3_000)
        ),
        format!("<ul>{}</ul>", "<li>a</li>".repeat(4_000)),
        format!("<pre><code>{}</code></pre>", "x = 1\n".repeat(60_000)),
        // More than goes on one page.
        "<p>x</p>".repeat(24_000),
    ] {
        let start: String = html.chars().take(40).collect();
        let mut session = session(export(&alike(1, |_| html.clone()))?)?;
        let choices = ImportChoices {
            tags: Vec::new(),
            public: Vec::new(),
            unlinked_attachments: UnlinkedChoice::Leave,
        };
        let wishes = Wishes::new(PageId::generate(), &choices);
        let pending = [PendingNote {
            ordinal: ItemOrdinal(0),
            unlinked: Vec::new(),
            warnings: Vec::new(),
        }];
        let mut room = MIB;
        let taken = loop {
            let bounds = Bounds {
                room,
                is_over: &|| false,
            };
            session.room = room;
            session.is_all = false;
            let mut made = None;
            let taken = allocation_counter::measure(|| {
                made = Some(draft_some(
                    &mut session,
                    &wishes,
                    &pending,
                    (Care::None, bounds),
                ));
            });
            let taken = usize::try_from(taken.bytes_max)?;
            assert!(taken <= room, "{start}: {taken} of {room}");
            match made.context("it was not called")? {
                Ok(_made) => break taken,
                Err(MakeError::NoRoom) => room *= 2,
                Err(error) => return Err(error.into()),
            }
        };
        assert!(taken > room / 16, "{start}: only {taken} of {room}");
    }
    Ok(())
}

/// Postgres has refused what is in it. What is attached is none of that.
#[test]
fn a_note_without_its_content_keeps_what_is_attached() -> Result<()> {
    let note = TriliumNote::text("note00000000", "Note", "<p>x</p>").attach(
        "plan00000000",
        "plan.pdf",
        "file",
        b"%PDF-1.4",
    );
    let mut session: InMemory = session(export(&[note])?)?;
    let choices = ImportChoices {
        tags: Vec::new(),
        public: Vec::new(),
        unlinked_attachments: UnlinkedChoice::Append,
    };
    let wishes = Wishes::new(PageId::generate(), &choices);
    let pending = PendingNote {
        ordinal: ItemOrdinal(0),
        unlinked: vec!["plan00000000".to_owned()],
        warnings: Vec::new(),
    };
    let bounds = Bounds {
        room: 512 * MIB,
        is_over: &|| false,
    };
    let care = Care::WithoutContent;
    let some = draft_some(&mut session, &wishes, &[pending], (care, bounds))?;
    let files = some[0].parts.iter().flat_map(|part| &part.files);
    let files: Vec<_> = files.map(|file| file.name.as_str()).collect();
    assert_eq!(files, ["plan.pdf", "note00000000.html"]);
    let warnings = some[0].tally.counts();
    let warnings: Vec<_> = warnings.iter().map(|told| told.warning).collect();
    assert_eq!(warnings, [ImportWarning::PageTooLarge]);
    Ok(())
}
