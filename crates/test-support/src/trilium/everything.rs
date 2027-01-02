//! One export with everything that Trilium can write, and much that is wrong.

use anyhow::Result;
use serde_json::json;
use zettel_api::ImportSkip;

use super::{PIXEL, TriliumNote, export_with};

/// What has to become of a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expected {
    Page,
    /// A page without its content.
    Failed,
    Skipped(ImportSkip),
}

/// Every note of [`everything`] but for further places: its id, its type, and what becomes of it.
pub const EVERYTHING: [(&str, &str, Expected); 37] = [
    ("root", "text", Expected::Page),
    ("kitchen00000", "text", Expected::Page),
    ("soup00000000", "text", Expected::Page),
    ("bread0000000", "text", Expected::Page),
    ("formats00000", "text", Expected::Page),
    ("tables000000", "text", Expected::Page),
    ("pictures0000", "text", Expected::Page),
    ("links0000000", "text", Expected::Page),
    ("board0000000", "book", Expected::Page),
    ("script000000", "code", Expected::Page),
    ("photo0000000", "image", Expected::Page),
    ("paper0000000", "file", Expected::Page),
    ("empty0000000", "text", Expected::Page),
    ("damaged00000", "text", Expected::Failed),
    ("missing00000", "text", Expected::Failed),
    (
        "lostphoto000",
        "image",
        Expected::Skipped(ImportSkip::MissingFile),
    ),
    ("brokenphoto0", "image", Expected::Page),
    ("widget000000", "code", Expected::Page),
    ("backend00000", "code", Expected::Page),
    (
        "secret000000",
        "text",
        Expected::Skipped(ImportSkip::Protected),
    ),
    (
        "markdown0000",
        "text",
        Expected::Skipped(ImportSkip::UnsupportedFormat),
    ),
    ("canvas000000", "canvas", Expected::Page),
    ("belowcanvas0", "text", Expected::Page),
    ("mermaid00000", "mermaid", Expected::Page),
    ("mindmap00000", "mindMap", Expected::Page),
    ("relations000", "relationMap", Expected::Page),
    ("render000000", "render", Expected::Page),
    ("search000000", "search", Expected::Page),
    ("webview00000", "webView", Expected::Page),
    (
        "notemap00000",
        "noteMap",
        Expected::Skipped(ImportSkip::UnsupportedType),
    ),
    (
        "launcher0000",
        "launcher",
        Expected::Skipped(ImportSkip::UnsupportedType),
    ),
    (
        "doc000000000",
        "doc",
        Expected::Skipped(ImportSkip::UnsupportedType),
    ),
    (
        "widgets00000",
        "contentWidget",
        Expected::Skipped(ImportSkip::UnsupportedType),
    ),
    ("sheet0000000", "spreadsheet", Expected::Page),
    (
        "hologram0000",
        "hologram",
        Expected::Skipped(ImportSkip::UnsupportedType),
    ),
    // The two at the end are not in the tree as notes.
    (
        "soup00000000",
        "text",
        Expected::Skipped(ImportSkip::DuplicateId),
    ),
    (
        "nobody000000",
        "text",
        Expected::Skipped(ImportSkip::CloneWithoutOriginal),
    ),
];

impl Expected {
    /// How many further places there are beside [`EVERYTHING`].
    pub const CLONES: u32 = 2;
    /// And how many texts without an id.
    pub const WITHOUT_ID: u32 = 1;

    /// How many notes of [`EVERYTHING`] become something that `fits`.
    #[must_use]
    pub fn count(fits: impl Fn(Self) -> bool) -> u32 {
        let fits = EVERYTHING.iter().map(|(_, _, it)| u32::from(fits(*it)));
        fits.sum()
    }
}

const FORMATS: &str = "<h2>Two</h2><h5>Five</h5>\
    <p>plain <strong>bold</strong> <i>italic</i> <u>under</u> <s>gone</s> <code>x=1</code> \
    <span style=\"color:hsl(0, 75%, 60%);background-color:#ffff00\">hot</span> H<sub>2</sub>O</p>\
    <p style=\"margin-left:40px\">in</p>\
    <ul><li>one<ol start=\"3\"><li>three</li><li>four</li></ol></li></ul>\
    <ul class=\"todo-list\"><li><label class=\"todo-list__label\"><input type=\"checkbox\" checked>\
    <span class=\"todo-list__label__description\">done</span></label></li>\
    <li data-trilium-task-state=\"doing\"><label class=\"todo-list__label\"><input type=\"checkbox\">\
    <span class=\"todo-list__label__description\">doing</span></label></li></ul>\
    <blockquote><p>said</p></blockquote>\
    <aside class=\"admonition warning\"><p>hot plate</p></aside>\
    <details class=\"trilium-collapsible\"><summary>More</summary><p>hidden</p></details>\
    <pre><code class=\"language-text-x-rustsrc\">fn main() {\n}</code></pre><hr>\
    <p><span class=\"math-tex\">\\(a^2\\)</span></p>\
    <!-- a note to myself -->";

const TABLES: &str = "<figure class=\"table\"><table><thead><tr><th>Dish</th><th colspan=\"2\">When</th></tr>\
    </thead><tbody><tr><td rowspan=\"2\">Soup</td><td>Monday</td><td><ul><li>hot</li><li>cold</li></ul></td></tr>\
    <tr><td>Tuesday</td><td><img src=\"{file:steam0000000}\" alt=\"steam\"></td></tr></tbody></table>\
    <figcaption>Plan</figcaption></figure>";

const PICTURES: &str = "<figure class=\"image image_resized\" style=\"width:50%;\">\
    <img src=\"{file:pot000000000}\" alt=\"a pot\"><figcaption>The pot</figcaption></figure>\
    <p>before <img src=\"data:image/png;base64,iVBORw0KGgo=\"> after</p>\
    <p><img src=\"https://pictures.example/cat.gif\" alt=\"a cat\"></p>\
    <p><img src=\"{note:photo0000000}\" alt=\"the photo\"></p>\
    <p><img src=\"{file:torn00000000}\" alt=\"torn\"></p>\
    <p><a href=\"{file:list00000000}\">the list</a> and <a href=\"{file:gone00000000}\">another</a></p>";

const LINKS: &str = "<p><a class=\"reference-link\" href=\"{note:soup00000000}\">Soup</a>, \
    <a href=\"{note:soup00000000}\">how to boil</a>, <a href=\"{note:relations000}\">the plan</a>, \
    <a href=\"#root/elsewhere000\">elsewhere</a>, <a href=\"https://example.org/a\">web</a>, \
    <a href=\"ftp://example.org/b\">old web</a>, <a href=\"javascript:alert(1)\">bad</a></p>\
    <section class=\"include-note\" data-note-id=\"bread0000000\" data-box-size=\"medium\">&nbsp;</section>";

const CANVAS: &str = r#"{"type": "excalidraw", "elements": [{"type": "ellipse"}, {"type": "text", "text": "Here"}]}"#;

const MIND_MAP: &str =
    r#"{"nodeData": {"topic": "Dinner", "children": [{"topic": "Soup"}, {"topic": "Bread"}]}}"#;

/// With a note that was deleted since.
const RELATION_MAP: &str = r#"{"notes": [{"noteId": "soup00000000", "x": 10, "y": 20}, {"noteId": "gone00000000"},
    {"noteId": "bread0000000", "x": 200, "y": 20}, {"noteId": "notemap00000"}], "transform": {"x": 0, "y": 0, "scale": 1}}"#;

fn kitchen() -> TriliumNote {
    // A link ahead, to a note that comes much later.
    let soup = "<p>Boil the <a href=\"{note:paper0000000}\">paper</a>.</p>";
    let soup = TriliumNote::text("soup00000000", "Soup", soup)
        .prefix("A")
        .label("Food")
        .label("food")
        .labelled("author", "Ana")
        .relation("goesWith", "bread0000000")
        .attach("unlinked0000", "recipe.pdf", "file", b"%PDF-1.4 of nobody")
        .attach("favicon00000", "icon.png", "favicon", PIXEL);
    let bread = TriliumNote::text("bread0000000", "Bread", "<p>Bake.</p>")
        .label("Food")
        .label("archived")
        .child(TriliumNote::clone_of("soup00000000", "Soup"));
    TriliumNote::text("kitchen00000", "Kitchen", "<p>Everything about food.</p>")
        .label("cooking")
        .children([soup, bread])
}

fn texts() -> Vec<TriliumNote> {
    vec![
        TriliumNote::text("formats00000", "Formats", FORMATS),
        // Trilium has kept the same picture twice.
        TriliumNote::text("tables000000", "Tables", TABLES)
            .attach("steam0000000", "steam.png", "image", PIXEL)
            .attach("steamagain00", "steam again.png", "image", PIXEL),
        TriliumNote::text("pictures0000", "Pictures", PICTURES)
            .attach(
                "pot000000000",
                "50% pot.png",
                "image",
                b"\x89PNG\r\n\x1a\n a pot",
            )
            .attach_damaged(
                "torn00000000",
                "torn.png",
                "image",
                b"\x89PNG\r\n\x1a\n torn apart",
            )
            .attach("list00000000", "list.txt", "file", b"eggs, milk")
            .attach_missing("gone00000000", "gone.txt"),
        TriliumNote::text("links0000000", "Links", LINKS),
    ]
}

fn broken() -> Vec<TriliumNote> {
    vec![
        TriliumNote::text("empty0000000", "", ""),
        TriliumNote::text(
            "damaged00000",
            "Damaged",
            "<p>Nobody can read this one.</p>",
        )
        .damaged(),
        TriliumNote::text("missing00000", "Missing", "").missing(),
        TriliumNote::picture("lostphoto000", "lost.png", PIXEL).missing(),
        TriliumNote::picture(
            "brokenphoto0",
            "broken.png",
            b"\x89PNG\r\n\x1a\n broken photo",
        )
        .damaged(),
    ]
}

fn special() -> Vec<TriliumNote> {
    let below = TriliumNote::text("belowcanvas0", "Below", "<p>Under a map.</p>");
    let backend = "application/javascript;env=backend";
    vec![
        TriliumNote::code("widget000000", "Widget", "application/javascript", "x()")
            .label("widget"),
        TriliumNote::code("backend00000", "Backend", backend, "y()"),
        TriliumNote::protected("secret000000"),
        TriliumNote::text("markdown0000", "Markdown", "# Hello").as_markdown(),
        TriliumNote::other_with("canvas000000", "Canvas", "canvas", CANVAS),
        TriliumNote::other_with(
            "mermaid00000",
            "Mermaid",
            "mermaid",
            "graph TD;\n  Pot-->Stove;\n",
        ),
        TriliumNote::other_with("mindmap00000", "Mind map", "mindMap", MIND_MAP),
        TriliumNote::other_with("relations000", "Relations", "relationMap", RELATION_MAP),
        TriliumNote::other("render000000", "Render", "render")
            .relation("renderNote", "script000000"),
        TriliumNote::other("search000000", "Search", "search").labelled("searchString", "#food"),
        TriliumNote::other("webview00000", "Web view", "webView")
            .labelled("webViewSrc", "https://example.org/view"),
        TriliumNote::other("notemap00000", "Note map", "noteMap").child(below),
        TriliumNote::other("launcher0000", "Launcher", "launcher"),
        TriliumNote::other("doc000000000", "Doc", "doc"),
        TriliumNote::other("widgets00000", "Widgets", "contentWidget"),
        TriliumNote::other("sheet0000000", "Sheet", "spreadsheet"),
        TriliumNote::other("hologram0000", "Hologram", "hologram"),
    ]
}

/// The archive that [`EVERYTHING`] is about.
///
/// # Errors
///
/// Fails if it cannot be written.
pub fn everything() -> Result<Vec<u8>> {
    let sketch = "fn main() {\n    println!(\"<b>\");\n}\n";
    let root = TriliumNote {
        extension: None,
        ..TriliumNote::text("root", "root", "")
    };
    let root = root
        .child(kitchen())
        .children(texts())
        .child(TriliumNote::book("board0000000", "Board").labelled("viewType", "board"))
        .child(TriliumNote::code(
            "script000000",
            "Sketch",
            "text/x-rustsrc",
            sketch,
        ))
        .child(TriliumNote::picture("photo0000000", "photo.png", PIXEL))
        .child(TriliumNote::file(
            "paper0000000",
            "paper.pdf",
            b"%PDF-1.4 paper",
        ))
        .children(broken())
        .children(special())
        .child(TriliumNote::clone_of("bread0000000", "Bread"));
    export_with(
        &[root],
        vec![
            json!({ "noteId": "soup00000000", "title": "Another soup", "type": "text" }),
            json!({ "noteId": "nobody000000", "isClone": true, "title": "Nobody", "type": "text" }),
            json!({ "title": "No id", "type": "text" }),
        ],
    )
}
