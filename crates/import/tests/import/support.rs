//! Builders for synthetic exports.

use std::io::{Cursor, Write as _};

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_import::{
    Block, ConvertedNote, Export, ImportError, Inline, Limits, LinkTarget, Marks, NoteId, NoteTree,
    SkipReason, TextBlock, TextKind, TextRun, Warning,
};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

pub(crate) type Reader = Cursor<Vec<u8>>;

/// A ZIP archive with these files, in order. They are not compressed, so that repetitive test
/// data does not look like a ZIP bomb.
pub(crate) fn zip(files: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    zip_with(CompressionMethod::Stored, files)
}

pub(crate) fn zip_with(method: CompressionMethod, files: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    let options = SimpleFileOptions::default().compression_method(method);
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in files {
        writer.start_file(*name, options)?;
        writer.write_all(content)?;
    }
    Ok(writer.finish()?.into_inner())
}

/// The metadata file for these top-level entries.
pub(crate) fn meta(files: &Value) -> Vec<u8> {
    json!({"formatVersion": 2, "appVersion": "0.0.0-test", "files": files})
        .to_string()
        .into_bytes()
}

/// An export with these entries in its tree and these files next to the metadata.
pub(crate) fn export(tree: &Value, files: &[(&str, &[u8])]) -> Result<Export<Reader>> {
    let meta = meta(tree);
    let mut all: Vec<(&str, &[u8])> = vec![("!!!meta.json", &meta)];
    all.extend(files);
    open(zip(&all)?)
}

pub(crate) fn open(bytes: Vec<u8>) -> Result<Export<Reader>> {
    Ok(open_with(bytes, &Limits::default())?)
}

pub(crate) fn open_with(bytes: Vec<u8>, limits: &Limits) -> Result<Export<Reader>, ImportError> {
    Export::open(Cursor::new(bytes), limits)
}

/// What `work` returns, and how many bytes of memory it has asked for in all, on this thread.
pub(crate) fn counted<T>(work: impl FnOnce() -> T) -> Result<(T, u64)> {
    let mut done = None;
    let info = allocation_counter::measure(|| done = Some(work()));
    Ok((done.context("it was not called")?, info.bytes_total))
}

/// What becomes of each note of the tree, in its order.
pub(crate) type Outcomes = Vec<(NoteId, Result<ConvertedNote, SkipReason>)>;

/// Converts every note of an export that can be, and insists that no other is missing.
pub(crate) fn all(export: &mut Export<Reader>) -> Result<Outcomes, ImportError> {
    let notes = export.tree().notes().iter();
    let ids: Vec<NoteId> = notes.map(|note| note.id.clone()).collect();
    assert_eq!(
        ids.len() + export.tree().rejected().len(),
        export.tree().note_count()
    );
    let outcomes = ids.into_iter().map(|id| {
        let told = export.skip_reason(&id);
        let outcome = match export.convert(&id) {
            Ok(converted) => Ok(converted),
            Err(ImportError::NotImportable { reason, .. }) => Err(reason),
            Err(error) => return Err(error),
        };
        assert_eq!(outcome.as_ref().err(), told.as_ref(), "{id}");
        Ok((id, outcome))
    });
    outcomes.collect()
}

/// The notes that are not imported, each with the reason.
pub(crate) fn skipped(outcomes: &Outcomes) -> Vec<(&str, SkipReason)> {
    let skipped = outcomes.iter();
    let skipped = skipped.filter_map(|(id, it)| Some((id.as_str(), it.clone().err()?)));
    skipped.collect()
}

/// The notes that are imported, each with what was found in it.
pub(crate) fn imported(outcomes: &Outcomes) -> Vec<(&str, &ConvertedNote)> {
    let imported = outcomes.iter();
    let imported = imported.filter_map(|(id, it)| Some((id.as_str(), it.as_ref().ok()?)));
    imported.collect()
}

/// The metadata of a note without attributes, attachments or children.
pub(crate) fn note(id: &str, title: &str, note_type: &str, mime: &str, file: &str) -> Value {
    json!({"isClone": false, "noteId": id, "title": title, "type": note_type, "mime": mime,
           "format": "html", "dataFileName": file, "attributes": [], "attachments": []})
}

pub(crate) fn id(id: &str) -> Result<NoteId> {
    Ok(NoteId::parse(id)?)
}

/// The page the exporter wraps around a note's HTML.
pub(crate) fn page(title: &str, body: &str) -> String {
    format!(
        "<html>\n  <head>\n    <meta charset=\"utf-8\">\n    <link rel=\"stylesheet\" \
         href=\"style.css\">\n    <title data-trilium-title>{title}</title>\n  </head>\n  \
         <body>\n    <div class=\"content\">\n      <h1 data-trilium-h1>{title}</h1>\n\n      \
         <div class=\"ck-content\">{body}</div>\n    </div>\n  </body>\n</html>"
    )
}

/// Converts `body` as the content of the note `home`, wrapped the way the exporter does it.
pub(crate) fn convert(body: &str) -> Result<ConvertedNote> {
    convert_page(&page("Home &amp; Garden", body))
}

/// Converts `page` as the whole file of the note `home`, which has something of everything around
/// it to link to: a child, a sibling folder, an image note, a drawing and two attachments.
pub(crate) fn convert_page(page: &str) -> Result<ConvertedNote> {
    let tree = json!([{
        "noteId": "top", "title": "Top", "type": "book", "mime": "", "dirFileName": "Top",
        "children": [
            {
                "noteId": "home", "title": "Home & Garden", "type": "text", "mime": "text/html",
                "format": "html", "dataFileName": "Home.html", "dirFileName": "Home",
                "attachments": [
                    {"attachmentId": "attImage", "title": "photo.png", "role": "image",
                     "mime": "image/png", "position": 10, "dataFileName": "Home_photo.png"},
                    {"attachmentId": "attFile", "title": "plan.pdf", "role": "file",
                     "mime": "application/pdf", "position": 20, "dataFileName": "1_plan.pdf"},
                    {"attachmentId": "attGone", "title": "gone.pdf", "role": "file",
                     "mime": "application/pdf", "position": 30, "dataFileName": "gone.pdf"}
                ],
                "children": [
                    {"noteId": "child", "title": "Child", "type": "text", "mime": "text/html",
                     "format": "html", "dataFileName": "50% done.html"}
                ]
            },
            {"noteId": "folder", "title": "Folder", "type": "book", "mime": "",
             "dirFileName": "Folder", "children": [
                {"isClone": true, "noteId": "child", "title": "Child", "type": "text",
                 "dataFileName": "Child.clone.html"}
             ]},
            {"noteId": "picture", "title": "Picture", "type": "image", "mime": "image/jpeg",
             "dataFileName": "Picture.jpg"},
            {"noteId": "sketch", "title": "Sketch", "type": "relationMap",
             "mime": "application/json", "dataFileName": "Sketch.json"}
        ]
    }]);
    let mut export = export(
        &tree,
        &[
            ("Top/Home.html", page.as_bytes()),
            ("Top/Home_photo.png", b"png"),
            ("Top/1_plan.pdf", b"pdf"),
            ("Top/Home/50% done.html", b"<p>child</p>"),
            ("Top/Folder/Child.clone.html", b"<p>This is a clone.</p>"),
            ("Top/Picture.jpg", b"jpg"),
            ("Top/Sketch.json", b"{}"),
        ],
    )?;
    Ok(export.convert(&id("home")?)?)
}

/// Converts a note that has one attachment, stored under this file name.
pub(crate) fn convert_with_attachment(file: &str, body: &str) -> Result<ConvertedNote> {
    let mut owner = note("a", "A", "text", "text/html", "A.html");
    owner["attachments"] = json!([{"attachmentId": "x", "title": file, "role": "image",
                                   "mime": "image/png", "dataFileName": file}]);
    let mut export = export(
        &json!([owner]),
        &[("A.html", body.as_bytes()), (file, b"png")],
    )?;
    Ok(export.convert(&id("a")?)?)
}

/// Reads metadata under the default limits.
pub(crate) fn parse(json: &[u8]) -> Result<NoteTree, zettel_import::MetaError> {
    NoteTree::parse(json, &Limits::default())
}

/// Where a run links to.
pub(crate) fn target(run: &TextRun) -> Option<&LinkTarget> {
    run.link.as_deref()
}

/// Converts `body` and insists that nothing was lost.
pub(crate) fn blocks(body: &str) -> Result<Vec<Block>> {
    let note = convert(body)?;
    anyhow::ensure!(
        note.warnings.is_empty() && note.unresolved_links.is_empty(),
        "unexpected losses: {:?} {:?}",
        note.warnings,
        note.unresolved_links
    );
    Ok(note.document.blocks)
}

/// The warnings of a conversion, without their counts.
pub(crate) fn warnings(note: &ConvertedNote) -> Vec<Warning> {
    note.warnings
        .iter()
        .map(|counted| counted.warning.clone())
        .collect()
}

pub(crate) fn plain(text: &str) -> Inline {
    marked(text, Marks::default())
}

pub(crate) fn marked(text: &str, marks: Marks) -> Inline {
    Inline::Text(TextRun {
        text: text.to_owned(),
        marks,
        link: None,
    })
}

/// A text block with unformatted text.
pub(crate) fn block(kind: TextKind, text: &str, children: Vec<Block>) -> Block {
    Block::Text(TextBlock {
        kind,
        line: match text {
            "" => Vec::new(),
            text => vec![plain(text)],
        },
        children,
    })
}

pub(crate) fn paragraph(text: &str) -> Block {
    block(TextKind::Paragraph, text, Vec::new())
}

/// The run of a document that is a single line with uniform formatting.
pub(crate) fn only_run(blocks: &[Block]) -> Result<&TextRun> {
    let [Block::Text(text)] = blocks else {
        anyhow::bail!("not a single text block: {blocks:?}");
    };
    let [Inline::Text(run)] = text.line.as_slice() else {
        anyhow::bail!("not a single run: {:?}", text.line);
    };
    Ok(run)
}
