//! The markup of Notion, put into the words that the conversion knows.
//!
//! Notion writes a page as it draws it: a to-do is a `<div class="checkbox">`, a callout a `<figure>` with two boxes in it, and a colour
//! a class. Each of these becomes here what the same thing is in the markup that [`super::Converter`] reads, and what Notion adds only
//! for looks goes. Whatever is not known here stays as it is, so the rule for that holds: the text is kept, and it is reported.

use std::collections::HashMap;

use percent_encoding::percent_decode_str;
use zettel_api::Icon;

use super::dom::{DOCUMENT, Dom, NodeData, NodeId};
use super::kind::Kind;
use super::notion_head::{is_web, text, text_but};
use crate::notion::{id_of, in_address};
use crate::text::shorten;
use crate::tree::NoteId;
use crate::warning::Warning;

/// What says that a callout has looks of its own, and which ones.
pub(super) const CALLOUT: &str = "own-callout";
pub(super) const ICON: &str = "data-title";
pub(super) const COLOR: &str = "color";

/// What is as far to the right as what is below a paragraph.
pub(super) const BELOW: &str = "own-below";

/// A link that is a file, if it leads to one.
pub(super) const FILE: &str = "own-file";

/// Where the rows of a database stand in a page.
pub(super) const DATABASE: &str = "own-database";

/// What is around a page in its export.
pub(crate) trait Pages {
    /// Whether the title, the properties and the table of this page were read from its head. If not, they stay on the page.
    fn has_head(&self) -> bool;

    /// Where an address leads if it is that of a page of the export: as the address of a note there.
    fn address(&self, address: &str) -> Option<String>;

    /// The database whose rows a page shows, if the export has it.
    fn database(&self, shown: &ShownRows) -> Option<ShownDatabase>;
}

/// What a page says of the rows that it shows.
#[derive(Debug, Default)]
pub(crate) struct ShownRows {
    /// What stands above them.
    pub(crate) title: String,
    /// The ids that the table and its rows have, and the pages that these lead to.
    pub(crate) ids: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct ShownDatabase {
    pub(crate) id: NoteId,
    pub(crate) title: String,
    /// It is below this page. Any other one is shown by a view of its own, with filters that no export has.
    pub(crate) is_own: bool,
}

/// How many rows are asked which database they are of.
const MOST_ASKED: usize = 20;

/// The colours that Notion has for text, in the way of CSS.
const COLORS: [(&str, &str); 10] = [
    ("gray", "#8c8c8c"),
    ("brown", "#a5682a"),
    ("orange", "#d9730d"),
    ("yellow", "#dfab01"),
    ("green", "#0f7b6c"),
    ("teal", "#0f7b6c"),
    ("blue", "#0b6e99"),
    ("purple", "#6940a5"),
    ("pink", "#ad1a72"),
    ("red", "#e03e3e"),
];

/// The colour that Notion calls so, in the way of CSS. `None` for that of any text.
#[must_use]
pub fn color(name: &str) -> Option<&'static str> {
    let known = COLORS.iter().find(|(known, _)| *known == name);
    known.map(|(_, css)| *css)
}

struct Work<'d> {
    dom: &'d mut Dom,
    pages: &'d dyn Pages,
    lost: Vec<Warning>,
    /// The number that comes next in a list that can go on, by the list.
    lists: HashMap<NodeId, i64>,
}

/// Translates a whole page, and says what of it there is no place for here.
pub(super) fn translate(dom: &mut Dom, pages: &dyn Pages) -> Vec<Warning> {
    let all: Vec<NodeId> = dom.subtree(DOCUMENT).collect();
    let mut work = Work {
        dom,
        pages,
        lost: Vec::new(),
        lists: HashMap::new(),
    };
    for id in all {
        if work.dom.work.is_exceeded() {
            break;
        }
        // What was in something that is gone is gone as well.
        if work.dom.is_there(id) {
            work.node(id);
        }
    }
    work.lost
}

impl Work<'_> {
    fn lost_layout(&mut self, layout: &str) {
        let layout = shorten(layout);
        self.lost.push(Warning::LayoutLost { layout });
    }

    fn node(&mut self, id: NodeId) {
        if let Some(NodeData::Text(text)) = self.dom.nodes.get_mut(id).map(|node| &mut node.data) {
            // Notion puts it behind each formula.
            if text.contains('\u{FEFF}') {
                *text = text.replace('\u{FEFF}', "");
            }
            return;
        }
        let tag = self.dom.tag(id).to_owned();
        let class = self.dom.class(id).to_owned();
        let has = |wanted: &str| class.split_ascii_whitespace().any(|own| own == wanted);
        match &*tag {
            // What draws formulas and colours code.
            "style" | "script" | "link" => return self.dom.cut_out(id),
            "header" => return self.header(id),
            "nav" if has("table_of_contents") => {
                self.lost_layout("table of contents");
                return self.dom.cut_out(id);
            }
            "img" if has("icon") || has("user-icon") => return self.dom.cut_out(id),
            "figure" if has("callout") => self.callout(id, &class),
            "figure" if has("equation") => self.equation(id),
            "span" if has("notion-text-equation-token") => self.formula(id),
            "span" if self.dom.style(id).contains("border-bottom") => {
                self.dom.set(id, "style", "text-decoration:underline");
            }
            // It stands at the end of every page.
            "span" if (has("sans") || has("serif") || has("mono")) && self.dom.is_blank(id) => {
                return self.dom.cut_out(id);
            }
            "div" if has("source") => self.file(id),
            "ul" if has("to-do-list") => self.dom.set(id, "class", "todo-list"),
            "ul" if has("toggle") => self.unlisted(id),
            "ol" => {
                // Before its items are moved to the list that they go on with.
                self.colors(id, &class);
                return self.numbered(id);
            }
            "summary" => self.summary(id),
            "a" => self.link(id, &class),
            "table" | "div" if has("collection-content") => self.rows(id),
            "h4" if has("collection-title") => self.dom.rename(id, "h3"),
            "p" => self.paragraph(id),
            "br" if self.is_behind_rows(id) => return self.dom.cut_out(id),
            "div" if has("checkbox") => self.checkbox(id, has("checkbox-on")),
            "div" if has("column-list") => self.lost_layout("columns"),
            "div" if has("indented") => self.below(id),
            "div"
                if self
                    .dom
                    .style(id)
                    .replace(' ', "")
                    .contains("display:contents") =>
            {
                self.unwrapped(id);
            }
            _ => {}
        }
        self.colors(id, &class);
    }

    /// The title, the icon and the properties of a page are known by now: see [`super::notion_head`]. Anything else is text, such as
    /// its description, or what Notion puts there some day.
    fn header(&mut self, id: NodeId) {
        if !self.pages.has_head() {
            return self.lost_layout("head of the page");
        }
        const KNOWN: [&str; 4] = [
            "page-title",
            "page-header-icon",
            "page-cover-image",
            "properties",
        ];
        for child in self.dom.all_children(id) {
            // Words where the icon should be are words.
            let is_odd =
                self.dom.has_class(child, "page-header-icon") && !is_icon(&text(self.dom, child));
            if is_odd {
                continue;
            }
            if self.dom.has_any_class(child, &KNOWN) || self.dom.is_blank(child) {
                self.dom.cut_out(child);
            }
        }
    }

    /// The table of a whole database is its rows here. Where a page shows rows, the database stands. If nobody can say which one
    /// it is, the table stays one.
    fn rows(&mut self, id: NodeId) {
        let parent = self.dom.node(id).and_then(|node| node.parent);
        if parent.is_some_and(|parent| self.dom.tag(parent) == "article") {
            if self.pages.has_head() {
                self.dom.cut_out(id);
            }
            return;
        }
        let shown = shown_rows(self.dom, id);
        let Some(database) = self.pages.database(&shown) else {
            return;
        };
        if !database.is_own {
            self.lost_layout("view of a database");
        }
        // What somebody has called this view of it stands above, as it did there.
        let is_rows = |it: NodeId| self.dom.tag(it) == "table";
        let called = text_but(self.dom, id, is_rows);
        if !called.is_empty() && called != database.title {
            // The heading itself, with its formulas and its links, if there is nothing else.
            let children = self.dom.all_children(id);
            let is_heading = |it: &NodeId| self.dom.has_class(*it, "collection-title");
            let own = children.into_iter().find(is_heading);
            let own = own.filter(|own| text(self.dom, *own) == called);
            let heading = own.unwrap_or_else(|| {
                let heading = self.dom.element("h3");
                let words = self.dom.words(called);
                self.dom.append(heading, words);
                heading
            });
            if own.is_some() {
                self.dom.cut_out(heading);
            }
            self.dom.put_behind(id, heading);
            self.dom.cut_out(id);
            self.dom.put_behind(heading, id);
        }
        self.dom.rename(id, "div");
        self.dom.say_only(id, database.title);
        self.dom.set(id, "class", DATABASE);
        self.dom.set(id, "value", database.id.as_str());
    }

    fn callout(&mut self, id: NodeId, class: &str) {
        let children = self.dom.all_children(id);
        let boxes: Vec<NodeId> = (children.iter().copied())
            .filter(|it| self.dom.tag(*it) == "div")
            .collect();
        // The first box has the icon and nothing else, if there is one.
        if let [icon, _, ..] = boxes.as_slice() {
            let sign = text(self.dom, *icon);
            if is_icon(&sign) {
                self.dom.set(id, ICON, &sign);
                self.dom.cut_out(*icon);
            }
        }
        if let Some((name, _)) = of_block(class) {
            self.dom.set(id, COLOR, color(name).unwrap_or_default());
        }
        self.dom.rename(id, "aside");
        self.dom.set(id, "class", CALLOUT);
    }

    /// What somebody has written as a formula.
    fn source(&self, id: NodeId) -> Option<String> {
        let dom = &*self.dom;
        let mut inner = dom.subtree(id);
        let source = inner.find(|inner| dom.tag(*inner) == "annotation")?;
        Some(text(dom, source))
    }

    /// A formula in a line is one here. Its words are its source.
    fn formula(&mut self, id: NodeId) {
        if let Some(source) = self.source(id) {
            self.dom.say_only(id, source);
            self.dom.unset(id, "style");
            self.dom.set(id, "class", "math-tex");
        }
    }

    /// Words of a block that has no place for them become a paragraph behind it.
    fn say_behind(&mut self, id: NodeId, words: String) {
        if words.is_empty() {
            return;
        }
        let paragraph = self.dom.element("p");
        let words = self.dom.words(words);
        self.dom.append(paragraph, words);
        self.dom.put_behind(id, paragraph);
    }

    /// One that stands alone is a block of its own, as from Markdown.
    fn equation(&mut self, id: NodeId) {
        if let Some(source) = self.source(id) {
            let dom = &*self.dom;
            let beside = text_but(dom, id, |it| {
                dom.has_any_class(it, &["notion-text-equation-token", "katex"])
            });
            self.say_behind(id, beside);
            self.dom.say_only(id, source);
            self.dom.rename(id, "pre");
            self.dom.set(id, "class", "language-math");
        }
    }

    /// A file on a line of its own, whose address says its name.
    fn file(&mut self, id: NodeId) {
        for child in self.dom.all_children(id) {
            if self.dom.tag(child) == "a" {
                let address = self.dom.attribute(child, "href").unwrap_or_default();
                let name = percent_decode_str(address).decode_utf8_lossy().into_owned();
                let words = text(self.dom, child);
                // Where that is on the web, the link stays one, with its words.
                let is_said = name.contains(&words) || address.contains(&words);
                if !is_said && !is_web(address) {
                    self.say_behind(id, words);
                }
                self.dom.set(child, "class", FILE);
            }
        }
    }

    fn checkbox(&mut self, id: NodeId, is_on: bool) {
        let parent = self.dom.node(id).and_then(|node| node.parent);
        if parent.is_some_and(|parent| self.dom.tag(parent) == "li") {
            self.dom.rename(id, "input");
            self.dom.set(id, "type", "checkbox");
            if is_on {
                self.dom.set(id, "checked", "");
            }
            return;
        }
        // In a table there is none, so it is a sign.
        let sign = if is_on { "☑" } else { "☐" };
        self.dom.rename(id, "span");
        self.dom.say_only(id, sign.to_owned());
    }

    /// A toggle is an item of a list there, and a block of its own here.
    fn unlisted(&mut self, id: NodeId) {
        self.dom.rename(id, "div");
        for child in self.dom.all_children(id) {
            if self.dom.tag(child) == "li" {
                self.dom.rename(child, "div");
            }
        }
    }

    /// Takes the children of a box that is none out of it.
    fn unwrapped(&mut self, id: NodeId) {
        let mut before = id;
        for child in self.dom.all_children(id) {
            self.dom.cut_out(child);
            self.dom.put_behind(before, child);
            before = child;
        }
        self.dom.cut_out(id);
    }

    /// Notion writes a list for every item of one, and says in each at which number it begins.
    fn numbered(&mut self, id: NodeId) {
        // Letters and Roman numbers are only how Notion draws a list in another one.
        self.dom.unset(id, "type");
        let start = self
            .dom
            .attribute(id, "start")
            .and_then(|it| it.trim().parse().ok());
        let start: i64 = start.unwrap_or(1);
        let items = self.dom.all_children(id);
        let count = i64::try_from(items.len()).unwrap_or(i64::MAX);
        let next = start.saturating_add(count);
        let before = self.dom.node(id).and_then(|node| node.previous);
        match before.filter(|before| self.lists.get(before) == Some(&start)) {
            Some(before) => {
                for item in items {
                    self.dom.cut_out(item);
                    self.dom.append(before, item);
                }
                self.dom.cut_out(id);
                self.lists.insert(before, next);
            }
            None => {
                self.lists.insert(id, next);
            }
        }
    }

    /// A heading that can be folded is a toggle here, without the size of its letters.
    fn summary(&mut self, id: NodeId) {
        if self.dom.style(id).contains("font-size") {
            self.dom.unset(id, "style");
            self.lost.push(Warning::FormattingLost {
                formatting: "heading of a toggle".to_owned(),
            });
        }
    }

    fn link(&mut self, id: NodeId, class: &str) {
        let Some(address) = self.dom.attribute(id, "href").map(str::to_owned) else {
            return;
        };
        if let Some(address) = self.pages.address(&address) {
            self.dom.set(id, "href", &address);
            // Its words are the title, and the icon of the page before it.
            let parent = self.dom.node(id).and_then(|node| node.parent);
            let is_title = parent.is_some_and(|parent| self.dom.has_class(parent, "link-to-page"));
            for child in self.dom.all_children(id) {
                if self.dom.has_class(child, "icon") {
                    self.dom.cut_out(child);
                }
            }
            if is_title {
                self.dom.set(id, "class", "reference-link");
            }
            return;
        }
        if class.split_ascii_whitespace().any(|own| own == "bookmark") {
            return self.bookmark(id, &address);
        }
        // A picture is in a link to itself.
        let children = self.dom.all_children(id);
        if let [picture] = children.as_slice()
            && self.dom.tag(*picture) == "img"
            && self.dom.attribute(*picture, "src") == Some(address.as_str())
        {
            self.dom.rename(id, "span");
            self.dom.unset(id, "href");
        }
    }

    /// The card of a web page: its title is a link, and what the page says of itself stands below.
    fn bookmark(&mut self, id: NodeId, address: &str) {
        let of = |class: &str| {
            let mut inner = self.dom.subtree(id);
            let found = inner.find(|inner| self.dom.has_class(*inner, class));
            found.map(|found| text(self.dom, found)).unwrap_or_default()
        };
        let (title, about) = (of("bookmark-title"), of("bookmark-description"));
        const KNOWN: [&str; 3] = ["bookmark-title", "bookmark-description", "bookmark-href"];
        let beside = text_but(self.dom, id, |it| self.dom.has_any_class(it, &KNOWN));
        let shown = of("bookmark-href");
        let title = if title.is_empty() {
            address.to_owned()
        } else {
            title
        };
        self.dom.say_only(id, title);
        self.dom.unset(id, "class");
        // Each comes directly behind it, so the last one is first. The address is shown there as well.
        self.say_behind(id, beside);
        if !address.contains(shown.trim_end_matches('…')) {
            self.say_behind(id, shown);
        }
        self.say_behind(id, about);
    }

    /// Notion puts empty lines there.
    fn is_behind_rows(&self, id: NodeId) -> bool {
        let before = self.dom.node(id).and_then(|node| node.previous);
        before.is_some_and(|before| {
            self.dom
                .has_any_class(before, &["collection-content", DATABASE])
        })
    }

    /// The parser ends a paragraph where a box begins that is in it, and makes an empty one of its end.
    fn paragraph(&mut self, id: NodeId) {
        let node = self.dom.node(id);
        let Some(before) = node
            .filter(|it| it.first_child.is_none())
            .and_then(|it| it.previous)
        else {
            return;
        };
        let is_bare = matches!(node.map(|node| &node.data),
            Some(NodeData::Element { attributes, .. }) if attributes.is_empty());
        if is_bare && self.dom.has_any_class(before, &["indented", BELOW]) {
            self.dom.cut_out(id);
        }
    }

    /// What is further to the right than the paragraph before it is below that.
    fn below(&mut self, id: NodeId) {
        let before = self.dom.node(id).and_then(|node| node.previous);
        if before.is_some_and(|before| self.dom.tag(before) == "p") {
            self.dom.set(id, "class", BELOW);
        }
    }

    /// A colour of the text or behind it, which is a class.
    fn colors(&mut self, id: NodeId, class: &str) {
        let marked = class.split_ascii_whitespace();
        let marked = marked
            .filter_map(|class| class.strip_prefix("highlight-"))
            .next();
        if self.dom.tag(id) == "mark" || marked.is_some() {
            let css = marked.and_then(css);
            self.dom.rename(id, "span");
            self.dom.set(id, "style", &css.unwrap_or_default());
            return;
        }
        if self.dom.has_class(id, CALLOUT) {
            return;
        }
        let Some(css) = of_block(class).and_then(|(name, is_behind)| said(name, is_behind)) else {
            return;
        };
        // Only the line of a block has the colour, and not what is below it.
        let children = self.dom.all_children(id);
        let is_line = |it: &NodeId| !Kind::is_block(self.dom.tag(*it));
        let parts: Vec<NodeId> = match self.dom.tag(id) {
            "ul" | "ol" => {
                for item in children {
                    self.dom.set(item, "class", class);
                    self.colors(item, class);
                }
                return;
            }
            // The box of a to-do is still a `div` here, and stands before its line.
            _ => (children.iter().copied())
                .skip_while(|it| self.dom.has_class(*it, "checkbox"))
                .take_while(is_line)
                .collect(),
        };
        let Some(first) = parts.first().copied() else {
            return;
        };
        let span = self.dom.element("span");
        self.dom.set(span, "style", &css);
        self.dom.put_behind(first, span);
        for part in parts {
            self.dom.cut_out(part);
            self.dom.append(span, part);
        }
    }
}

/// Whether a page or a callout can have this before it, or there is nothing at all.
fn is_icon(sign: &str) -> bool {
    sign.is_empty() || Icon::try_from(sign.to_owned()).is_ok()
}

fn shown_rows(dom: &Dom, id: NodeId) -> ShownRows {
    let mut shown = ShownRows::default();
    for inner in dom.subtree(id) {
        if dom.has_class(inner, "collection-title") {
            shown.title = text(dom, inner);
        }
        let is_table = dom.has_class(inner, "collection-content") || dom.tag(inner) == "tr";
        if is_table && shown.ids.len() < 2 * MOST_ASKED {
            shown.ids.extend(dom.attribute(inner, "id").and_then(id_of));
        }
        if dom.has_class(inner, "cell-title") && shown.ids.len() < 2 * MOST_ASKED {
            let mut links = dom.subtree(inner).filter(|it| dom.tag(*it) == "a");
            let address = links.find_map(|it| dom.attribute(it, "href"));
            shown
                .ids
                .extend(address.and_then(|it| in_address(&it.replace("%20", " "))));
        }
    }
    shown
}

/// The colour that a class gives a whole block, and whether it is behind the text.
fn of_block(class: &str) -> Option<(&str, bool)> {
    let mut names = class.split_ascii_whitespace();
    let name = names.find_map(|class| class.strip_prefix("block-color-"))?;
    match name.strip_suffix("_background") {
        Some(name) => Some((name, true)),
        None => Some((name, false)),
    }
}

fn css(name: &str) -> Option<String> {
    match name.strip_suffix("_background") {
        Some(name) => said(name, true),
        None => said(name, false),
    }
}

fn said(name: &str, is_behind: bool) -> Option<String> {
    let property = if is_behind {
        "background-color"
    } else {
        "color"
    };
    Some(format!("{property}:{}", color(name)?))
}
