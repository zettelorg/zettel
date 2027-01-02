//! A page as an HTML document.

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use zettel_api::{
    Block, BlockContent, CellKind, CodeLanguage, HeadingLevel, Icon, ImageAlign, Inline, LongLines,
    TableRow, TextKind, TodoState,
};
use zettel_doc::blocks::{ListNumber, ListNumbers};

use crate::html::Html;
use crate::html_contents::Headings;
use crate::html_line::{anchor, line};
use crate::names::UNTITLED;
use crate::page::{PageDoc, Target};
use crate::sidecar::PageContent;

/// The file of a page.
#[must_use]
pub fn page(doc: &PageDoc<'_>) -> Html {
    let record = doc.record;
    let title = Some(record.title.as_str()).filter(|title| !title.is_empty());
    let title = title.unwrap_or(UNTITLED);
    let mut out = Html::document(title);
    out.open("nav", &[]);
    out.open("a", &[("href", doc.index.as_str())])
        .text("All pages")
        .close("a");
    out.close("nav").line();
    out.open("article", &[]).open("header", &[]).open("h1", &[]);
    if let Some(icon) = &record.icon {
        out.text(icon.as_str()).text(" ");
    }
    out.text(title).close("h1");
    meta(&mut out, doc);
    out.close("header").line();
    match &record.content {
        PageContent::Whole { blocks } => {
            let mut writer = Writer {
                out: &mut out,
                doc,
                numbers: ListNumbers::default(),
                headings: Headings::of(blocks, doc),
            };
            writer.level(blocks);
        }
        PageContent::Damaged => {
            let note = crate::markdown::DAMAGED.trim_end();
            out.open("p", &[("class", "missing")]).text(note).close("p");
        }
    }
    out.close("article").line();
    below(&mut out, doc);
    out.end();
    out
}

/// The tags, and when the page was last edited.
fn meta(out: &mut Html, doc: &PageDoc<'_>) {
    out.open("p", &[("class", "meta")]);
    for tag in &doc.tags {
        let class = format!("c-{}", tag.color.as_str());
        out.open("span", &[("class", &class)]);
        out.text("#").text(tag.name.as_str()).close("span");
    }
    let at = OffsetDateTime::from(doc.record.updated_at);
    if let Ok(exact) = at.format(&Rfc3339) {
        out.open("time", &[("datetime", &exact)]);
        out.text(&at.date().to_string()).close("time");
    }
    out.close("p");
}

/// Links to the pages right below this one.
fn below(out: &mut Html, doc: &PageDoc<'_>) {
    if doc.below.is_empty() {
        return;
    }
    out.open("nav", &[]).open("ul", &[]);
    for page in &doc.below {
        let title = Some(page.title.as_str()).filter(|title| !title.is_empty());
        out.open("li", &[]);
        out.open("a", &[("href", page.address.as_str())]);
        out.text(title.unwrap_or(UNTITLED)).close("a").close("li");
    }
    out.close("ul").close("nav").line();
}

/// The lists that items are in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum List {
    Bulleted,
    Numbered,
    Todo,
}

impl List {
    fn of(content: &BlockContent) -> Option<Self> {
        match content.as_line()?.0 {
            TextKind::Bulleted => Some(Self::Bulleted),
            TextKind::Numbered => Some(Self::Numbered),
            TextKind::Todo => Some(Self::Todo),
            TextKind::Paragraph
            | TextKind::Heading
            | TextKind::Toggle
            | TextKind::Quote
            | TextKind::Callout
            | TextKind::LinkPreview
            | TextKind::Embed => None,
        }
    }

    const fn tag(self) -> &'static str {
        match self {
            Self::Bulleted | Self::Todo => "ul",
            Self::Numbered => "ol",
        }
    }
}

struct Writer<'a, 'b> {
    out: &'a mut Html,
    doc: &'a PageDoc<'b>,
    numbers: ListNumbers,
    headings: Headings,
}

impl Writer<'_, '_> {
    /// Blocks of one level, each with the deeper ones that follow it.
    fn level(&mut self, blocks: &[Block]) {
        let mut rest = blocks;
        let mut open = None;
        while let Some((block, after)) = rest.split_first() {
            let deeper = after.iter().take_while(|next| next.indent > block.indent);
            let (below, next) = after.split_at(deeper.count());
            let list = List::of(&block.content);
            if list != open {
                self.end_list(open);
                self.begin_list(list);
                open = list;
            }
            let number = self.numbers.next(block.indent, &block.content);
            self.block(block, below, number);
            self.out.line();
            rest = next;
        }
        self.end_list(open);
    }

    fn begin_list(&mut self, list: Option<List>) {
        let Some(list) = list else {
            return;
        };
        let class: &[(&str, &str)] = match list {
            List::Todo => &[("class", "todo")],
            List::Bulleted | List::Numbered => &[],
        };
        self.out.open(list.tag(), class);
    }

    fn end_list(&mut self, list: Option<List>) {
        if let Some(list) = list {
            self.out.close(list.tag()).line();
        }
    }

    fn block(&mut self, block: &Block, below: &[Block], number: Option<ListNumber>) {
        match &block.content {
            BlockContent::Paragraph { text } => self.plain("p", text, below),
            BlockContent::Heading { level, text } => {
                // The title of the page is the first heading.
                let tag = match level {
                    HeadingLevel::One => "h2",
                    HeadingLevel::Two => "h3",
                    HeadingLevel::Three => "h4",
                };
                let name = self.headings.name();
                let name: Vec<_> = name.iter().map(|name| ("id", name.as_str())).collect();
                self.out.open(tag, &name);
                line(self.out, self.doc, text);
                self.out.close(tag);
                self.below(below);
            }
            BlockContent::Bulleted { text } => self.item(&[], text, below),
            BlockContent::Numbered { text, .. } => {
                let number = number.map(|item| item.number.to_string());
                let value: Vec<_> = number.iter().map(|it| ("value", it.as_str())).collect();
                self.item(&value, text, below);
            }
            BlockContent::Todo { state, text } => self.todo(*state, text, below),
            BlockContent::Toggle { text } => {
                self.out
                    .open("details", &[("open", "")])
                    .open("summary", &[]);
                line(self.out, self.doc, text);
                self.out.close("summary");
                self.level(below);
                self.out.close("details");
            }
            BlockContent::Quote { text } => {
                self.out.open("blockquote", &[]);
                self.plain("p", text, &[]);
                self.level(below);
                self.out.close("blockquote");
            }
            BlockContent::Callout { icon, color, text } => {
                let class = format!("c-{}", color.as_str());
                self.callout(&class, icon.as_ref(), text, below);
            }
            BlockContent::Code {
                language,
                long_lines,
                text,
            } => {
                let language = language.as_ref().map(CodeLanguage::as_str);
                self.code(language, *long_lines, text);
                self.below(below);
            }
            // Its source, as code: what somebody wrote as HTML is never markup of this file.
            BlockContent::Html { text, .. } => {
                self.code(Some("html"), LongLines::Scroll, text);
                self.below(below);
            }
            BlockContent::Divider => {
                self.out.void("hr", &[]);
                self.below(below);
            }
            BlockContent::Contents => {
                self.headings.write(self.out);
                self.below(below);
            }
            BlockContent::Image {
                file_id,
                alt,
                width,
                align,
            } => {
                let target = file_id.map(|id| self.doc.file(id));
                let width = width.map(|width| format!("width: {}%", width.get()));
                self.image(target, alt, width.as_deref(), *align);
                self.below(below);
            }
            BlockContent::File { file_id, name } => {
                let target = file_id.map_or(Target::Outside, |id| self.doc.file(id));
                self.link("file", target, name);
                self.below(below);
            }
            BlockContent::PageLink { page_id } => {
                let title = self.doc.names.page(*page_id);
                self.link("page", self.doc.page(*page_id), title);
                self.below(below);
            }
            // A link to its page: what a table of rows would show is in the files of those.
            BlockContent::Database { page_id, .. } => {
                let title = self.doc.names.page(*page_id);
                self.link("database", self.doc.page(*page_id), title);
                self.below(below);
            }
            // Its line as somebody wrote it, and nothing that the other site has: no picture of it, and no frame.
            BlockContent::LinkPreview { text } | BlockContent::Embed { text } => {
                self.out.open("p", &[("class", "link")]);
                line(self.out, self.doc, text);
                self.out.close("p");
                self.below(below);
            }
            BlockContent::Table { rows } => {
                self.table(rows);
                self.below(below);
            }
            // As its text, like in Markdown. It is whole in the file for Zettel.
            BlockContent::Unsupported { text, .. } => {
                self.out.open("p", &[]).text(text).close("p");
                self.below(below);
            }
        }
    }

    /// Code as its letters. A diagram is its source too: nothing is drawn here.
    fn code(&mut self, language: Option<&str>, long_lines: LongLines, text: &str) {
        let class = match long_lines {
            LongLines::Scroll => None,
            LongLines::Wrap => Some(("class", "wrap")),
        };
        let attributes = language.map(|it| ("data-language", it)).into_iter();
        let attributes: Vec<_> = attributes.chain(class).collect();
        self.out.open("pre", &attributes).open("code", &[]);
        self.out.text(text).close("code").close("pre");
    }

    /// A line of text in a tag, and what is below it beside it, further in.
    fn plain(&mut self, tag: &'static str, text: &[Inline], below: &[Block]) {
        self.out.open(tag, &[]);
        line(self.out, self.doc, text);
        self.out.close(tag);
        self.below(below);
    }

    fn below(&mut self, below: &[Block]) {
        if below.is_empty() {
            return;
        }
        self.out.open("div", &[("class", "below")]).line();
        self.level(below);
        self.out.close("div");
    }

    fn item(&mut self, value: &[(&'static str, &str)], text: &[Inline], below: &[Block]) {
        self.out.open("li", value);
        line(self.out, self.doc, text);
        self.level(below);
        self.out.close("li");
    }

    fn todo(&mut self, state: TodoState, text: &[Inline], below: &[Block]) {
        let mut box_ = vec![("type", "checkbox"), ("disabled", "")];
        match state {
            TodoState::Done => box_.push(("checked", "")),
            TodoState::Open => {}
        }
        self.out.open("li", &[]).void("input", &box_).text(" ");
        line(self.out, self.doc, text);
        self.level(below);
        self.out.close("li");
    }

    fn callout(&mut self, class: &str, icon: Option<&Icon>, text: &[Inline], below: &[Block]) {
        self.out.open("aside", &[("class", class)]);
        if let Some(icon) = icon {
            self.out.open("span", &[]).text(icon.as_str()).close("span");
        }
        self.out.open("div", &[]);
        self.plain("p", text, &[]);
        self.level(below);
        self.out.close("div").close("aside");
    }

    fn image(
        &mut self,
        target: Option<Target<'_>>,
        alt: &str,
        width: Option<&str>,
        align: ImageAlign,
    ) {
        let place: &[_] = match align {
            ImageAlign::Start => &[],
            ImageAlign::Center => &[("class", "center")],
            ImageAlign::End => &[("class", "end")],
        };
        let what = if alt.is_empty() { "Picture" } else { alt };
        match target {
            Some(Target::File(address)) => {
                let mut attributes = vec![("src", address.as_str()), ("alt", alt)];
                attributes.extend(width.map(|width| ("style", width)));
                self.out
                    .open("figure", place)
                    .void("img", &attributes)
                    .close("figure");
            }
            // Never as a picture: it is a file that a browser runs, and is here as text.
            Some(inert @ Target::InertFile(_)) => self.link("file", inert, what),
            Some(Target::Page(_) | Target::Outside | Target::Web(_)) | None => {
                self.out
                    .open("p", &[("class", "missing")])
                    .text(what)
                    .close("p");
            }
        }
    }

    /// A link on a line of its own.
    fn link(&mut self, class: &'static str, target: Target<'_>, text: &str) {
        self.out.open("p", &[("class", class)]);
        let end = anchor(self.out, target);
        self.out.text(text).close(end).close("p");
    }

    fn table(&mut self, rows: &[TableRow]) {
        self.out.open("table", &[]);
        for row in rows {
            self.out.open("tr", &[]);
            for cell in &row.cells {
                let tag = match cell.kind {
                    CellKind::Header => "th",
                    CellKind::Data => "td",
                };
                let (columns, rows) = (cell.columns.get(), cell.rows.get());
                let (columns, rows) = (columns.to_string(), rows.to_string());
                let mut spans = Vec::new();
                spans.extend((columns != "1").then_some(("colspan", columns.as_str())));
                spans.extend((rows != "1").then_some(("rowspan", rows.as_str())));
                self.out.open(tag, &spans);
                line(self.out, self.doc, &cell.text);
                self.out.close(tag);
            }
            self.out.close("tr");
        }
        self.out.close("table");
    }
}
