//! Exports of Trilium that tests make up: a ZIP with the notes as HTML, as version 0.109 writes it.
//!
//! ```
//! # fn main() -> anyhow::Result<()> {
//! use zettel_test_support::trilium::{TriliumNote, export};
//!
//! let soup = TriliumNote::text("soup00000000", "Soup", "<p>Boil it.</p>").label("food");
//! let menu = "<p><a class=\"reference-link\" href=\"{note:soup00000000}\">Soup</a></p>";
//! let zip = export(&[TriliumNote::text("menu00000000", "Menu", menu).child(soup)])?;
//! assert!(zip.starts_with(b"PK"));
//! # Ok(())
//! # }
//! ```
//!
//! In the text of a note, `{note:<id>}` is the address of another one, and `{file:<id>}` that of an attachment.

mod everything;
mod picture;

use std::collections::HashMap;
use std::io::{Cursor, Write as _};

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

pub use everything::{EVERYTHING, Expected, everything};
pub use picture::picture;

/// A picture of one pixel.
pub const PIXEL: &[u8] =
    b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89";

/// Whether the archive has the content of something, and how.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Content {
    Whole,
    Missing,
    /// Its checksum is another one.
    Damaged,
}

#[derive(Debug, Clone)]
struct Attached {
    id: String,
    title: String,
    role: String,
    bytes: Vec<u8>,
    content: Content,
}

/// A note, with those below it.
#[derive(Debug, Clone)]
pub struct TriliumNote {
    id: String,
    title: String,
    note_type: String,
    mime: String,
    prefix: Option<String>,
    format: Option<&'static str>,
    /// Of its file. Without one there is no file, as for a folder.
    extension: Option<&'static str>,
    bytes: Vec<u8>,
    content: Content,
    is_clone: bool,
    attributes: Vec<Value>,
    attachments: Vec<Attached>,
    children: Vec<TriliumNote>,
}

impl TriliumNote {
    fn new(id: &str, title: &str, note_type: &str, mime: &str) -> Self {
        Self {
            id: id.to_owned(),
            title: title.to_owned(),
            note_type: note_type.to_owned(),
            mime: mime.to_owned(),
            prefix: None,
            format: None,
            extension: None,
            bytes: Vec::new(),
            content: Content::Whole,
            is_clone: false,
            attributes: Vec::new(),
            attachments: Vec::new(),
            children: Vec::new(),
        }
    }

    fn with(self, extension: &'static str, bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            extension: Some(extension),
            bytes: bytes.into(),
            ..self
        }
    }

    /// A text with this HTML.
    #[must_use]
    pub fn text(id: &str, title: &str, html: &str) -> Self {
        let note = Self::new(id, title, "text", "text/html").with("html", html);
        Self {
            format: Some("html"),
            ..note
        }
    }

    /// A note without content that others are in.
    #[must_use]
    pub fn book(id: &str, title: &str) -> Self {
        Self::new(id, title, "book", "")
    }

    #[must_use]
    pub fn code(id: &str, title: &str, mime: &str, code: &str) -> Self {
        Self::new(id, title, "code", mime).with("txt", code)
    }

    #[must_use]
    pub fn picture(id: &str, title: &str, bytes: &[u8]) -> Self {
        let note = Self::new(id, title, "image", "image/png").with("png", bytes);
        note.labelled("originalFileName", title)
    }

    #[must_use]
    pub fn file(id: &str, title: &str, bytes: &[u8]) -> Self {
        let note = Self::new(id, title, "file", "application/pdf").with("pdf", bytes);
        note.labelled("originalFileName", title)
    }

    /// One of a type that is mostly data for a program.
    #[must_use]
    pub fn other(id: &str, title: &str, note_type: &str) -> Self {
        Self::new(id, title, note_type, "application/json").with("json", "{}")
    }

    /// The same with this in it.
    #[must_use]
    pub fn other_with(id: &str, title: &str, note_type: &str, content: &str) -> Self {
        Self::other(id, title, note_type).with("json", content)
    }

    /// As it is written for a protected note while nobody has typed the password.
    #[must_use]
    pub fn protected(id: &str) -> Self {
        Self::new(id, "[protected]", "text", "text/html")
    }

    /// A further place of the note with this id.
    #[must_use]
    pub fn clone_of(id: &str, title: &str) -> Self {
        let note = Self::new(id, title, "text", "text/html").with("clone.html", "This is a clone.");
        Self {
            is_clone: true,
            ..note
        }
    }

    #[must_use]
    pub fn mime(self, mime: &str) -> Self {
        Self {
            mime: mime.to_owned(),
            ..self
        }
    }

    /// As if it had been exported as Markdown.
    #[must_use]
    pub fn as_markdown(self) -> Self {
        Self {
            format: Some("markdown"),
            ..self
        }
    }

    #[must_use]
    pub fn prefix(self, prefix: &str) -> Self {
        Self {
            prefix: Some(prefix.to_owned()),
            ..self
        }
    }

    /// The archive does not have its content.
    #[must_use]
    pub fn missing(self) -> Self {
        Self {
            content: Content::Missing,
            ..self
        }
    }

    /// Its content cannot be read from the archive.
    #[must_use]
    pub fn damaged(self) -> Self {
        Self {
            content: Content::Damaged,
            ..self
        }
    }

    #[must_use]
    pub fn label(self, name: &str) -> Self {
        self.labelled(name, "")
    }

    #[must_use]
    pub fn labelled(self, name: &str, value: &str) -> Self {
        self.attribute("label", name, value)
    }

    #[must_use]
    pub fn relation(self, name: &str, target: &str) -> Self {
        self.attribute("relation", name, target)
    }

    fn attribute(mut self, kind: &str, name: &str, value: &str) -> Self {
        self.attributes.push(json!({
            "type": kind, "name": name, "value": value, "isInheritable": false, "position": 10,
        }));
        self
    }

    /// Attaches a file. `role` is `image` or `file`, or something that Trilium keeps for itself.
    #[must_use]
    pub fn attach(self, id: &str, title: &str, role: &str, bytes: &[u8]) -> Self {
        self.attached(id, title, role, bytes, Content::Whole)
    }

    #[must_use]
    pub fn attach_missing(self, id: &str, title: &str) -> Self {
        self.attached(id, title, "file", b"", Content::Missing)
    }

    #[must_use]
    pub fn attach_damaged(self, id: &str, title: &str, role: &str, bytes: &[u8]) -> Self {
        self.attached(id, title, role, bytes, Content::Damaged)
    }

    fn attached(
        mut self,
        id: &str,
        title: &str,
        role: &str,
        bytes: &[u8],
        content: Content,
    ) -> Self {
        self.attachments.push(Attached {
            id: id.to_owned(),
            title: title.to_owned(),
            role: role.to_owned(),
            bytes: bytes.to_vec(),
            content,
        });
        self
    }

    #[must_use]
    pub fn child(mut self, note: Self) -> Self {
        self.children.push(note);
        self
    }

    #[must_use]
    pub fn children(mut self, notes: impl IntoIterator<Item = Self>) -> Self {
        self.children.extend(notes);
        self
    }

    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Whether it is a further place of another one.
    #[must_use]
    pub fn is_clone(&self) -> bool {
        self.is_clone
    }

    /// The notes right below it.
    #[must_use]
    pub fn below(&self) -> &[Self] {
        &self.children
    }

    /// The name of its file, and of the folder of those below it.
    fn name(&self) -> String {
        if self.is_clone {
            format!("{} again", self.id)
        } else {
            self.id.clone()
        }
    }

    fn own_file(&self) -> Option<String> {
        Some(format!("{}.{}", self.name(), self.extension?))
    }

    fn attached_file(&self, attached: &Attached) -> String {
        format!("{}_{}", self.name(), attached.title)
    }
}

/// Where everything is in the archive.
#[derive(Debug, Default)]
struct Paths {
    notes: HashMap<String, String>,
    files: HashMap<String, String>,
}

impl Paths {
    fn add(&mut self, folder: &str, note: &TriliumNote) {
        if !note.is_clone {
            let file = note.own_file().unwrap_or_else(|| note.name());
            let known = self.notes.entry(note.id.clone());
            known.or_insert_with(|| format!("{folder}{file}"));
        }
        for attached in &note.attachments {
            let path = format!("{folder}{}", note.attached_file(attached));
            self.files.insert(attached.id.clone(), path);
        }
        for child in &note.children {
            self.add(&format!("{folder}{}/", note.name()), child);
        }
    }

    /// The text with addresses that are relative to `folder`, as links have them.
    fn fill_in(&self, folder: &str, text: &str) -> String {
        let up = "../".repeat(folder.matches('/').count());
        let mut text = text.to_owned();
        for (kind, paths) in [("note", &self.notes), ("file", &self.files)] {
            for (id, path) in paths {
                let place = format!("{{{kind}:{id}}}");
                if text.contains(&place) {
                    let path = path.replace('%', "%25").replace(' ', "%20");
                    text = text.replace(&place, &format!("{up}{path}"));
                }
            }
        }
        text
    }
}

/// The page that the exporter puts around the HTML of a note.
fn page(title: &str, html: &str) -> String {
    let title = title.replace('&', "&amp;").replace('<', "&lt;");
    format!(
        "<html>\n  <head>\n    <meta charset=\"utf-8\">\n    <title data-trilium-title>{title}</title>\n  \
         </head>\n  <body>\n    <div class=\"content\">\n      <h1 data-trilium-h1>{title}</h1>\n\n      \
         <div class=\"ck-content\">{html}</div>\n    </div>\n  </body>\n</html>"
    )
}

/// An archive that is being written.
struct Archive {
    zip: ZipWriter<Cursor<Vec<u8>>>,
    /// Contents to damage once it is written.
    damaged: Vec<Vec<u8>>,
}

impl Archive {
    fn add(&mut self, path: &str, bytes: &[u8], content: Content) -> Result<()> {
        // Not compressed: what repeats itself in a test must not look like a bomb, and is found again.
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        match content {
            Content::Missing => return Ok(()),
            Content::Damaged => self.damaged.push(bytes.to_vec()),
            Content::Whole => {}
        }
        self.zip.start_file(path, options)?;
        self.zip.write_all(bytes)?;
        Ok(())
    }

    /// Writes the files of a note and of those below it, and returns what the metadata says of it.
    fn note(&mut self, paths: &Paths, folder: &str, note: &TriliumNote) -> Result<Value> {
        let file = note.own_file();
        if let Some(file) = &file {
            let path = format!("{folder}{file}");
            if note.format == Some("html") {
                let html = paths.fill_in(folder, std::str::from_utf8(&note.bytes)?);
                let page = page(&note.title, &html);
                self.add(&path, page.as_bytes(), note.content)?;
            } else {
                self.add(&path, &note.bytes, note.content)?;
            }
        }
        let mut attachments = Vec::new();
        for attached in &note.attachments {
            let file = note.attached_file(attached);
            self.add(
                &format!("{folder}{file}"),
                &attached.bytes,
                attached.content,
            )?;
            attachments.push(json!({
                "attachmentId": attached.id, "title": attached.title, "role": attached.role,
                "mime": "application/octet-stream", "position": 10, "dataFileName": file,
            }));
        }
        let inner = format!("{folder}{}/", note.name());
        let mut children = Vec::new();
        for child in &note.children {
            children.push(self.note(paths, &inner, child)?);
        }
        let mut said = json!({
            "isClone": note.is_clone, "noteId": note.id, "title": note.title, "type": note.note_type,
            "mime": note.mime, "prefix": note.prefix, "isExpanded": false, "notePosition": 10,
            "attributes": note.attributes, "attachments": attachments,
        });
        if let Some(format) = note.format {
            said["format"] = json!(format);
        }
        if let Some(file) = file {
            said["dataFileName"] = json!(file);
        }
        if !children.is_empty() {
            said["dirFileName"] = json!(note.name());
            said["children"] = json!(children);
        }
        Ok(said)
    }

    fn end(self) -> Result<Vec<u8>> {
        let mut bytes = self.zip.finish()?.into_inner();
        for content in &self.damaged {
            let mut windows = bytes.windows(content.len().max(1));
            let at = windows.position(|window| window == content.as_slice());
            let at = at.context("what is to be damaged is not there")? + content.len() / 2;
            bytes[at] ^= 0x20;
        }
        Ok(bytes)
    }
}

/// An archive with these notes at the top.
///
/// # Errors
///
/// Fails if the archive cannot be written.
pub fn export(notes: &[TriliumNote]) -> Result<Vec<u8>> {
    export_with(notes, Vec::new())
}

/// The same with further entries at the top of the metadata, whatever they are.
///
/// # Errors
///
/// Fails if the archive cannot be written.
pub fn export_with(notes: &[TriliumNote], further: Vec<Value>) -> Result<Vec<u8>> {
    let mut paths = Paths::default();
    for note in notes {
        paths.add("", note);
    }
    let mut archive = Archive {
        zip: ZipWriter::new(Cursor::new(Vec::new())),
        damaged: Vec::new(),
    };
    let mut files = Vec::new();
    for note in notes {
        files.push(archive.note(&paths, "", note)?);
    }
    files.extend(further);
    for name in ["navigation.html", "index.html", "style.css"] {
        archive.add(name, b"made by the exporter", Content::Whole)?;
        files.push(json!({ "noImport": true, "dataFileName": name }));
    }
    let meta = json!({ "formatVersion": 2, "appVersion": "0.109.0", "files": files });
    archive.add("!!!meta.json", meta.to_string().as_bytes(), Content::Whole)?;
    archive.end()
}
