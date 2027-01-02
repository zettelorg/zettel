//! An export of Notion that tests make up, in both of its forms: a workspace with a page about a garden, a database of plants and one
//! of beds. It has what such an export has, in the markup that Notion writes, and nobody's words.

use std::io::{Cursor, Write as _};

use anyhow::Result;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::trilium::PIXEL;
use crate::vault::File;

/// The ids of the pages, as Notion writes them into the names of their files.
pub const GARDEN: &str = "a0000000000000000000000000000001";
pub const TOOLS: &str = "a0000000000000000000000000000002";
pub const PLANTS: &str = "a0000000000000000000000000000003";
pub const TOMATO: &str = "a0000000000000000000000000000004";
pub const BASIL: &str = "a0000000000000000000000000000005";
pub const BEDS: &str = "a0000000000000000000000000000006";
pub const NORTH: &str = "a0000000000000000000000000000007";
pub const DIARY: &str = "a0000000000000000000000000000008";
/// A page and a database that have a formula, a person, a day and a link wherever text can stand.
pub const ALL: &str = "a000000000000000000000000000000b";
pub const LISTS: &str = "a000000000000000000000000000000c";
pub const FIRST: &str = "a000000000000000000000000000000d";

fn file(path: &str, text: &str) -> File {
    let ids = [
        ("{garden}", GARDEN),
        ("{tools}", TOOLS),
        ("{plants}", PLANTS),
        ("{tomato}", TOMATO),
        ("{basil}", BASIL),
        ("{beds}", BEDS),
        ("{north}", NORTH),
        ("{diary}", DIARY),
        ("{all}", ALL),
        ("{lists}", LISTS),
        ("{first}", FIRST),
    ];
    let named = |text: &str| {
        ids.iter()
            .fold(text.to_owned(), |text, (sign, id)| text.replace(sign, id))
    };
    (named(path), named(text).into_bytes())
}

/// As much of a recording as says that it is one.
const BIRDS: &str = "ID3\u{4}\0\0\0\0\0\0";

const GARDEN_MD: &str = r##"# The garden: what we grow

A first line
and a second one. **Bold**, *slanted*, ~~gone~~ and `code`. $a^2$ is a formula.

[Tools](The%20garden%20what%20we%20g%20{garden}/Tools%20{tools}.md)

[Plants](The%20garden%20what%20we%20g%20{garden}/Plants%20{plants}.csv)

See [the tools](https://www.notion.so/team/Tools-{tools}?pvs=21), [nothing](Gone%20a000000000000000000000000000000f.md) and [the web](https://example.org/a).

<aside>
🌱 Water it **early**

- in summer
</aside>

<aside>
<img src="https://www.notion.so/icons/drop_blue.svg" alt="drop" width="40px" />

Not at noon.

</aside>

- [x]  Dig
- [ ]  Sow
    
    in rows
    
- Folded once
    
    Hidden below.
    

$$
x = 1
$$

```python
<aside>
print("# no heading")
```

![A map](The%20garden%20what%20we%20g%20{garden}/map.png)

[plan.pdf](The%20garden%20what%20we%20g%20{garden}/plan.pdf)

[birds.mp3](The%20garden%20what%20we%20g%20{garden}/birds.mp3)

---

> Said by nobody
"##;

const PLANTS_CSV: &str = "\u{FEFF}Name,Amount,Ready,Kind,Tags,Sown,Bed,Shop,Notes,Seen\r\n\
Tomato: red,12,Yes,Fruit,\"warm, tall\",\"April 2, 2026\",North (Beds%20{beds}/North%20{north}.md),https://example.org/tomato,\"Two\nlines\",\"April 2, 2026 9:30 AM\"\r\n\
Basil,3.5,No,Herb,warm,\"April 9, 2026 → May 1, 2026\",North (Beds%20{beds}/North%20{north}.md),https://example.org/basil,,\r\n\
Pumpkin,1,No,Fruit,\"warm, wide\",,,,A plain one,\r\n\
Thyme,2,Yes,Herb,warm,,,,,\r\n";

/// The workspace as Markdown and CSV.
#[must_use]
pub fn markdown() -> Vec<File> {
    let garden = "The garden what we g {garden}";
    let mut files = vec![
        file(&format!("{garden}.md"), GARDEN_MD),
        file(
            &format!("{garden}/Tools {{tools}}.md"),
            "# Tools\n\nA spade, and back to [the garden](../The%20garden%20what%20we%20g%20{garden}.md).\n\nStatus: this is no property\n",
        ),
        file(&format!("{garden}/Plants {{plants}}_all.csv"), PLANTS_CSV),
        file(
            &format!("{garden}/Plants {{plants}}.csv"),
            "\u{FEFF}Name,Amount\r\nTomato: red,12\r\n",
        ),
        file(
            &format!("{garden}/Plants {{plants}}/Tomato red {{tomato}}.md"),
            "# Tomato: red\n\nAmount: 12\nReady: Yes\nKind: Fruit\nTags: warm, tall\nSown: April 2, 2026\nBed: North (../../Beds%20{beds}/North%20{north}.md)\nShop: https://example.org/tomato\nNotes: Two\nlines\nSeen: April 2, 2026 9:30 AM\n\nAsk: who waters it?\n",
        ),
        file(
            &format!("{garden}/Plants {{plants}}/Basil {{basil}}.md"),
            "# Basil\n\nAmount: 3.5\nReady: No\nKind: Herb\n\n",
        ),
        file("Beds {beds}.csv", "\u{FEFF}Name,Size\r\nNorth,2 x 4\r\n"),
        file(
            "Beds {beds}/North {north}.md",
            "# North\n\nSize: 2 x 4\n\nIn the shade.\n",
        ),
        file(
            "Private & Shared/Diary {diary}.md",
            "# Diary\n\nNothing happened.\n",
        ),
    ];
    files.extend(all_md());
    files.push(file(&format!("{garden}/plan.pdf"), "%PDF-1.7 the plan"));
    files.push(file(&format!("{garden}/birds.mp3"), BIRDS));
    files.push(file(&format!("{garden}/seeds.csv"), "a,b\n1,2\n"));
    files.push((file(&format!("{garden}/map.png"), "").0, PIXEL.to_vec()));
    files
}

/// A page as Notion writes it.
fn page(id: &str, head: &str, body: &str) -> String {
    let dashed = [0..8, 8..12, 12..16, 16..20, 20..32]
        .map(|part| &id[part])
        .join("-");
    format!(
        "<html><head><meta http-equiv=\"Content-Type\" content=\"text/html; charset=utf-8\"/><title>x</title><style>\n.callout {{ padding: 1rem; }}\n</style></head><body><article id=\"{dashed}\" class=\"page sans\"><header>{head}</header>{body}</article><span class=\"sans\" style=\"font-size:14px;padding-top:2em\"></span></body></html>"
    )
}

fn title(title: &str) -> String {
    format!("<h1 class=\"page-title\">{title}</h1><p class=\"page-description\"></p>")
}

fn body(text: &str) -> String {
    format!("<div class=\"page-body\">{text}</div>")
}

/// A formula, which Notion draws and keeps the source of.
#[must_use]
pub fn formula(source: &str) -> String {
    format!(
        "<style>@import url('https://cdnjs.cloudflare.com/ajax/libs/KaTeX/0.16.9/katex.min.css')</style><span data-token-index=\"0\" class=\"notion-text-equation-token\" style=\"user-select:all\"><span></span><span><span class=\"katex\"><span class=\"katex-mathml\"><math xmlns=\"http://www.w3.org/1998/Math/MathML\"><semantics><mrow><mi>drawn</mi></mrow><annotation encoding=\"application/x-tex\">{source}</annotation></semantics></math></span><span class=\"katex-html\" aria-hidden=\"true\">drawn</span></span></span><span>\u{FEFF}</span></span>"
    )
}

fn garden_html() -> String {
    let head = "<img class=\"page-cover-image\" src=\"The%20garden%20what%20we%20g%20{garden}/map.png\"/><div class=\"page-header-icon page-header-icon-with-cover\"><span class=\"icon\">🌱</span></div><h1 class=\"page-title\">The garden: what we grow</h1><p class=\"page-description\">All of it in one place.</p>";
    let (inline, block) = (formula("a^2"), formula("x = 1"));
    let text = format!(
        "<p class=\"\">A first line<br/>and a second one. <strong>Bold</strong>, <em>slanted</em>, <span style=\"border-bottom:0.05em solid\">under</span>, <del>gone</del>, <code>code</code>, <mark class=\"highlight-red\">red</mark> and <mark class=\"highlight-blue_background\">on blue</mark>. {inline} is a formula. Ask <span class=\"user\"><img src=\"https://example.org/ana.png\" class=\"icon user-icon\"/>@Ana</span> on <time>@May 4, 2026</time>.</p>\
<figure class=\"link-to-page\"><a href=\"The%20garden%20what%20we%20g%20{{garden}}/Tools%20{{tools}}.html\"><span class=\"icon\">🔧</span>Tools</a></figure>\
<p class=\"\">See <a href=\"https://www.notion.so/team/Tools-{{tools}}?pvs=21\">the tools</a>, <a href=\"Gone%20a000000000000000000000000000000f.html\">nothing</a> and <a href=\"https://example.org/a\">the web</a>.</p>\
<h2 class=\"block-color-green\">Work</h2>\
<figure class=\"block-color-gray_background callout\" style=\"white-space:pre-wrap;display:flex\"><div style=\"font-size:1.5em\"><span class=\"icon\">🌱</span></div><div style=\"width:100%\"><p class=\"\">Water it <strong>early</strong></p><p class=\"\">in summer</p></div></figure>\
<figure class=\"block-color-blue_background callout\" style=\"white-space:pre-wrap;display:flex\"><div style=\"font-size:1.5em\"><img class=\"icon\" src=\"https://www.notion.so/icons/drop_blue.svg\"/></div><div style=\"width:100%\">Not at noon.</div></figure>\
<ul class=\"to-do-list\"><li><div class=\"checkbox checkbox-on\"></div> <span class=\"to-do-children-checked\">Dig</span><div class=\"indented\"></div></li></ul>\
<ul class=\"to-do-list\"><li><div class=\"checkbox checkbox-off\"></div> <span class=\"to-do-children-unchecked\">Sow</span><div class=\"indented\"><p class=\"\">in rows</p></div></li></ul>\
<ul class=\"toggle\"><li><details open=\"\"><summary>Folded once</summary><p class=\"\">Hidden below.</p></details></li></ul>\
<details open=\"\"><summary style=\"font-weight:600;font-size:1.5em;line-height:1.3;margin:0\">A folded heading</summary><div class=\"indented\"><p class=\"\">In it.</p></div></details>\
<ol type=\"1\" class=\"numbered-list\" start=\"1\"><li>One<ol type=\"a\" class=\"numbered-list\" start=\"1\"><li>inside</li></ol></li></ol><ol type=\"1\" class=\"numbered-list\" start=\"2\"><li>Two</li></ol>\
<p class=\"\">Above<div class=\"indented\"><p class=\"\">and below it.</p></div></p>\
<figure class=\"equation\"><div class=\"equation-container\">{block}</div></figure>\
<pre class=\"code\"><code class=\"language-Python\">print(&quot;# no heading&quot;)</code></pre>\
<figure class=\"image\"><a href=\"The%20garden%20what%20we%20g%20{{garden}}/map.png\"><img style=\"width:360px\" src=\"The%20garden%20what%20we%20g%20{{garden}}/map.png\"/></a><figcaption>A map</figcaption></figure>\
<figure><div class=\"source\"><a href=\"The%20garden%20what%20we%20g%20{{garden}}/plan.pdf\">plan.pdf</a></div></figure>\
<figure><video controls src=\"The%20garden%20what%20we%20g%20{{garden}}/birds.mp3\"></video></figure>\
<div id=\"b0000000-0000-0000-0000-000000000001\" class=\"collection-content\"><h4 class=\"collection-title\">What grows</h4><table class=\"collection-content\"><thead><tr><th>Name</th></tr></thead><tbody><tr id=\"b0000000-0000-0000-0000-000000000002\"><td class=\"cell-title\"><a href=\"The%20garden%20what%20we%20g%20{{garden}}/Plants%20{{plants}}/Basil%20{{basil}}.html\">Basil</a></td></tr></tbody></table></div><br/><br/>\
<div class=\"collection-content\"><h4 class=\"collection-title\">Of another workspace</h4><table class=\"collection-content\"><thead><tr><th>Name</th></tr></thead><tbody><tr><td class=\"cell-title\">Hoe</td></tr></tbody></table></div><br/><br/>\
<figure><a href=\"https://example.org/seeds\" class=\"bookmark source\"><div class=\"bookmark-info\"><div class=\"bookmark-text\"><div class=\"bookmark-title\">Seeds</div><div class=\"bookmark-description\">All about seeds.</div></div><div class=\"bookmark-href\"><img src=\"https://example.org/icon.png\" class=\"icon bookmark-icon\"/>https://example.org/seeds</div></div><img src=\"https://example.org/seeds.png\" class=\"bookmark-image\"/></a></figure>\
<div class=\"column-list\"><div style=\"width:50%\" class=\"column\"><p class=\"\">Left</p></div><div style=\"width:50%\" class=\"column\"><p class=\"\">Right</p></div></div>\
<table class=\"simple-table\"><tbody><tr><th class=\"simple-table-header\">Bed</th><td class=\"\">North</td></tr></tbody></table>\
<blockquote class=\"\">Said by nobody</blockquote><hr/>"
    );
    page(GARDEN, head, &body(&text))
}

fn column(name: &str, kind: &str) -> String {
    format!(
        "<th><span class=\"icon property-icon\"><svg role=\"graphics-symbol\" viewBox=\"0 0 16 16\" class=\"types{kind}\"><path d=\"M1\"/></svg></span>{name}</th>"
    )
}

fn row(name: &str, kind: &str, value: &str) -> String {
    format!(
        "<tr class=\"property-row property-row-{kind}\"><th><span class=\"icon property-icon\"><svg viewBox=\"0 0 16 16\"></svg></span>{name}</th><td>{value}</td></tr>"
    )
}

fn plants_html() -> String {
    let columns = [
        column("Name", "Title"),
        column("Amount", "Number"),
        column("Kind", "Select"),
        column("Sum", "Formula"),
    ];
    let line = |id: &str, name: &str, amount: &str, kind: (&str, &str), sum: &str| {
        format!(
            "<tr id=\"{id}\"><td class=\"cell-title\"><a href=\"{name}\">{name}</a></td><td class=\"cell-a\">{amount}</td><td class=\"cell-b\"><span class=\"selected-value select-value-color-{}\">{}</span></td><td class=\"cell-c\">{sum}</td></tr>",
            kind.1, kind.0
        )
    };
    let rows = [
        line(
            "a0000000-0000-0000-0000-000000000004",
            "Tomato: red",
            "1,200",
            ("Fruit", "red"),
            "a",
        ),
        line(
            "a0000000-0000-0000-0000-000000000005",
            "Basil",
            "3.5",
            ("Herb", "green"),
            "b",
        ),
        line(
            "a0000000-0000-0000-0000-00000000000a",
            "Thyme",
            "2",
            ("Herb", "green"),
            "c",
        ),
    ];
    let table = format!(
        "<table class=\"collection-content\"><thead><tr>{}</tr></thead><tbody>{}</tbody></table>",
        columns.concat(),
        rows.concat()
    );
    page(PLANTS, &title("Plants"), &table)
}

/// What can stand in any line, with a word before it.
fn inline(word: &str) -> String {
    format!(
        "{word} {} <span class=\"user\">@Ben</span> <time>@May 4, 2026</time> <a href=\"https://example.org/{word}\">a link</a>",
        formula("b^2")
    )
}

fn inline_md(word: &str) -> String {
    format!("{word} $b^2$ @Ben May 4, 2026 [a link](https://example.org/{word})")
}

fn all_md() -> Vec<File> {
    let on_page = ["quote", "item", "heading", "line"];
    let signs = ["> ", "- ", "## ", ""];
    let lines = signs
        .iter()
        .zip(on_page)
        .map(|(sign, word)| format!("{sign}{}", inline_md(word)));
    let lines: Vec<String> = lines.collect();
    let callout = format!(
        "- above\n    \n    <aside>\n    🌱 {}\n    \n    second line\n    \n    </aside>",
        inline_md("callout")
    );
    let text = format!(
        "# {}\n\n{}\n\n{callout}\n",
        inline_md("All"),
        lines.join("\n\n")
    );
    vec![
        file("All {all}.md", &text),
        file(
            "Lists {lists}.csv",
            "\u{FEFF}Name,Text\r\n\"First $b^2$ @Ben May 4, 2026 a link\",\"cell $b^2$ @Ben May 4, 2026 a link (https://example.org/cell)\"\r\n",
        ),
        file(
            "Lists {lists}/First b^2 {first}.md",
            "# First $b^2$ @Ben May 4, 2026 a link\n\nText: cell $b^2$ @Ben May 4, 2026 a link (https://example.org/cell)\n\nIn it.\n",
        ),
    ]
}

fn all_html() -> Vec<File> {
    let head = format!(
        "<h1 class=\"page-title\">{}</h1><p class=\"page-description\">{}</p><table class=\"properties\"><tbody>{}</tbody></table>",
        inline("All"),
        inline("about"),
        row("Text", "text", &inline("property"))
    );
    let blocks = [
        format!("<p class=\"\">{}</p>", inline("line")),
        format!("<h2 class=\"\">{}</h2>", inline("heading")),
        format!("<blockquote class=\"\">{}</blockquote>", inline("quote")),
        format!(
            "<ul class=\"bulleted-list\"><li style=\"list-style-type:disc\">{}</li></ul>",
            inline("item")
        ),
        format!(
            "<ol type=\"1\" class=\"numbered-list\" start=\"1\"><li>{}</li></ol>",
            inline("number")
        ),
        format!(
            "<ul class=\"to-do-list\"><li><div class=\"checkbox checkbox-off\"></div> <span class=\"to-do-children-unchecked\">{}</span></li></ul>",
            inline("todo")
        ),
        format!(
            "<ul class=\"toggle\"><li><details open=\"\"><summary>{}</summary><p class=\"\">Below</p></details></li></ul>",
            inline("toggle")
        ),
        format!(
            "<figure class=\"block-color-gray_background callout\" style=\"white-space:pre-wrap;display:flex\"><div style=\"font-size:1.5em\"><span class=\"icon\">🌱</span></div><div style=\"width:100%\"><p class=\"\">{}</p></div></figure>",
            inline("callout")
        ),
        format!(
            "<table class=\"simple-table\"><tbody><tr><td class=\"\">{}</td></tr></tbody></table>",
            inline("square")
        ),
        format!(
            "<figure class=\"image\"><img src=\"https://example.org/x.png\"/><figcaption>{}</figcaption></figure>",
            inline("caption")
        ),
    ];
    let first = [inline("First"), inline("cell")];
    let lists = format!(
        "<table class=\"collection-content\"><thead><tr>{}{}</tr></thead><tbody><tr id=\"a0000000-0000-0000-0000-00000000000d\"><td class=\"cell-title\">{}</td><td>{}</td></tr></tbody></table>",
        column("Name", "Title"),
        column("Text", "Text"),
        first[0],
        first[1]
    );
    let of_first = format!(
        "<h1 class=\"page-title\">{}</h1><table class=\"properties\"><tbody>{}</tbody></table>",
        first[0],
        row("Text", "text", &first[1])
    );
    let view = format!(
        "<div id=\"a0000000-0000-0000-0000-00000000000c\" class=\"collection-content\"><h4 class=\"collection-title\">{}</h4><table class=\"collection-content\"><tbody></tbody></table></div>",
        inline("view")
    );
    let blocks = blocks.concat() + &view;
    vec![
        file("All {all}.html", &page(ALL, &head, &body(&blocks))),
        file("Lists {lists}.html", &page(LISTS, &title("Lists"), &lists)),
        file(
            "Lists {lists}/First {first}.html",
            &page(FIRST, &of_first, &body("<p class=\"\">In it.</p>")),
        ),
    ]
}

/// The same workspace as HTML.
#[must_use]
pub fn html() -> Vec<File> {
    let garden = "The garden what we g {garden}";
    let tomato = [
        row("Amount", "number", "1,200"),
        row(
            "Kind",
            "select",
            "<span class=\"selected-value select-value-color-red\">Fruit</span>",
        ),
        row(
            "Ready",
            "checkbox",
            "<div class=\"checkbox checkbox-on\"></div>",
        ),
        row(
            "Tags",
            "multi_select",
            "<span class=\"selected-value select-value-color-orange\">warm</span><span class=\"selected-value select-value-color-purple\">tall, very</span>",
        ),
        row("Sown", "date", "<time>@April 2, 2026</time>"),
        row(
            "Bed",
            "relation",
            "<a href=\"../../Beds%20{beds}/North%20{north}.html\"><span class=\"icon\">🛏</span>North</a>",
        ),
        row(
            "Owner",
            "person",
            "<span class=\"user\"><img src=\"https://example.org/ana.png\" class=\"icon user-icon\"/>Ana</span>",
        ),
        row("Sum", "formula", "a"),
        row(
            "Made",
            "created_time",
            "<time>@April 1, 2026 8:45 AM</time>",
        ),
        row(
            "Shop",
            "url",
            "<a href=\"https://example.org/tomato\" class=\"url-value\">https://example.org/tomato</a>",
        ),
    ];
    let properties = format!(
        "{}<table class=\"properties\"><tbody>{}</tbody></table>",
        title("Tomato: red"),
        tomato.concat()
    );
    let basil = format!(
        "{}<table class=\"properties\"><tbody>{}</tbody></table>",
        title("Basil"),
        row(
            "Ready",
            "checkbox",
            "<div class=\"checkbox checkbox-off\"></div>"
        )
    );
    let beds = format!(
        "<table class=\"collection-content\"><thead><tr>{}{}</tr></thead><tbody><tr id=\"a0000000-0000-0000-0000-000000000007\"><td class=\"cell-title\"><a href=\"x\">North</a></td><td>2 x 4</td></tr></tbody></table>",
        column("Name", "Title"),
        column("Size", "Text")
    );
    let mut files = vec![
        file(
            "index.html",
            "<!DOCTYPE html><html><head><title>Export</title></head><body><ul><li>everything</li></ul></body></html>",
        ),
        file(&format!("{garden}.html"), &garden_html()),
        file(
            &format!("{garden}/Tools {{tools}}.html"),
            &page(
                TOOLS,
                &title("Tools"),
                &body(
                    "<p class=\"\">A spade, and back to <a href=\"../The%20garden%20what%20we%20g%20{garden}.html\">the garden</a>.</p>",
                ),
            ),
        ),
        file(&format!("{garden}/Plants {{plants}}.html"), &plants_html()),
        file(
            &format!("{garden}/Plants {{plants}}/Tomato red {{tomato}}.html"),
            &page(
                TOMATO,
                &properties,
                &body("<p class=\"\">Ask: who waters it?</p>"),
            ),
        ),
        file(
            &format!("{garden}/Plants {{plants}}/Basil {{basil}}.html"),
            &page(BASIL, &basil, &body("")),
        ),
        file("Beds {beds}.html", &page(BEDS, &title("Beds"), &beds)),
        file(
            "Beds {beds}/North {north}.html",
            &page(
                NORTH,
                &title("North"),
                &body("<p class=\"\">In the shade.</p>"),
            ),
        ),
        file(
            "Private & Shared/Diary {diary}.html",
            &page(
                DIARY,
                &title("Diary"),
                &body("<p class=\"\">Nothing happened.</p>"),
            ),
        ),
    ];
    files.extend(all_html());
    files.push(file(&format!("{garden}/plan.pdf"), "%PDF-1.7 the plan"));
    files.push(file(&format!("{garden}/birds.mp3"), BIRDS));
    files.push((file(&format!("{garden}/map.png"), "").0, PIXEL.to_vec()));
    files
}

/// How Notion packs the parts of an export into the ZIP that it gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Packed {
    /// As they are.
    Stored,
    /// Once more, as some programs do it.
    Deflated,
}

fn zip<'f>(
    files: impl IntoIterator<Item = (String, &'f [u8])>,
    how: CompressionMethod,
) -> Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (path, bytes) in files {
        let options = SimpleFileOptions::default().compression_method(how);
        zip.start_file(path, options)?;
        zip.write_all(bytes)?;
    }
    Ok(zip.finish()?.into_inner())
}

/// These files as Notion gives them: in a ZIP with so many parts, each a ZIP with the same folder in it.
///
/// # Errors
///
/// Fails if a path is none that a ZIP can have.
pub fn export(files: &[File], parts: usize, packed: Packed) -> Result<Vec<u8>> {
    const EXPORT: &str = "Export-0b1c2d3e-0000-4000-8000-000000000001";
    let size = files.len().div_ceil(parts).max(1);
    let mut inner = Vec::new();
    for (number, part) in files.chunks(size).enumerate() {
        let files = part
            .iter()
            .map(|(path, bytes)| (format!("{EXPORT}/{path}"), bytes.as_slice()));
        inner.push((
            format!("{EXPORT}-Part-{}.zip", number + 1),
            zip(files, CompressionMethod::Deflated)?,
        ));
    }
    let how = match packed {
        Packed::Stored => CompressionMethod::Stored,
        Packed::Deflated => CompressionMethod::Deflated,
    };
    zip(
        inner
            .iter()
            .map(|(name, bytes)| (name.clone(), bytes.as_slice())),
        how,
    )
}
