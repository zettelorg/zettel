//! What a page of Notion says of itself above its text: its title, its icon and its properties. A database has its table there.

use super::dom::{DOCUMENT, Dom, NodeData, NodeId};
use super::hoist::Hoisted;
use super::instructions;
use super::parse::{self, NoDom};
use crate::notion::{Raw, id_of, in_address};

/// Where the text of a page begins.
const BODY: &str = "<div class=\"page-body\"";

/// The head of a page.
#[derive(Debug, Default)]
pub(crate) struct PageHead {
    pub(crate) id: Option<String>,
    pub(crate) title: String,
    pub(crate) icon: Option<String>,
    /// Each with its name, and the class that says its kind.
    pub(crate) properties: Vec<(String, String, Raw)>,
    pub(crate) table: Option<HeadTable>,
}

#[derive(Debug, Default)]
pub(crate) struct HeadTable {
    /// The names of the columns, and the classes that say their kinds.
    pub(crate) columns: Vec<(String, String)>,
    /// Each with the id of its page and with its cells, one for each column.
    pub(crate) rows: Vec<(Option<String>, Vec<Raw>)>,
}

/// Why there is no head.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoHead {
    /// Nobody can read it.
    TooComplex,
    NoRoom,
}

pub(crate) fn page_head(html: &str, room: usize) -> Result<PageHead, NoHead> {
    let head = html.find(BODY).and_then(|end| html.get(..end));
    let (head, room) =
        instructions::keep_words(head.unwrap_or(html), room).ok_or(NoHead::NoRoom)?;
    let dom = parse::parse(&Hoisted::new(&head), room).map_err(|error| match error {
        NoDom::TooComplex => NoHead::TooComplex,
        NoDom::NoRoom => NoHead::NoRoom,
    })?;
    Ok(read(&dom))
}

fn read(dom: &Dom) -> PageHead {
    let mut head = PageHead::default();
    for id in dom.subtree(DOCUMENT) {
        match dom.tag(id) {
            "article" => head.id = dom.attribute(id, "id").and_then(id_of),
            // That of the file, if there is no better one.
            "title" if head.title.is_empty() => head.title = text(dom, id),
            "h1" if dom.has_class(id, "page-title") => head.title = text(dom, id),
            "div" if dom.has_class(id, "page-header-icon") => {
                let sign = text(dom, id);
                head.icon = Some(sign).filter(|sign| !sign.is_empty());
            }
            "table" if dom.has_class(id, "properties") => {
                let rows = dom.subtree(id).filter(|id| dom.tag(*id) == "tr");
                head.properties
                    .extend(rows.filter_map(|row| property(dom, row)));
            }
            "table" if dom.has_class(id, "collection-content") && head.table.is_none() => {
                head.table = Some(table(dom, id));
            }
            _ => {}
        }
    }
    head
}

fn child(dom: &Dom, id: NodeId, tag: &str) -> Option<NodeId> {
    dom.children(id).find(|child| dom.tag(*child) == tag)
}

fn property(dom: &Dom, row: NodeId) -> Option<(String, String, Raw)> {
    let name = text(dom, child(dom, row, "th")?);
    let value = raw(dom, child(dom, row, "td")?);
    Some((name, dom.class(row).to_owned(), value))
}

fn table(dom: &Dom, id: NodeId) -> HeadTable {
    let mut table = HeadTable::default();
    for row in dom.subtree(id).filter(|id| dom.tag(*id) == "tr") {
        let mut cells = Vec::new();
        for cell in dom.children(row) {
            match dom.tag(cell) {
                "th" => {
                    let sign = dom.subtree(cell).find(|id| dom.tag(*id) == "svg");
                    let class = sign.map(|sign| dom.class(sign).to_owned());
                    let name = text(dom, cell);
                    table.columns.push((name, class.unwrap_or_default()));
                }
                "td" => cells.push(raw(dom, cell)),
                _ => {}
            }
        }
        if !cells.is_empty() {
            table
                .rows
                .push((dom.attribute(row, "id").and_then(id_of), cells));
        }
    }
    table
}

/// The words of an element, without signs that Notion draws itself.
pub(super) fn text(dom: &Dom, id: NodeId) -> String {
    let mut text = String::new();
    let is_shown = |id: NodeId| {
        !matches!(dom.tag(id), "style" | "script" | "svg") && !dom.has_class(id, "property-icon")
    };
    for inner in dom.subtree_pruned(id, is_shown) {
        match dom.node(inner).map(|node| &node.data) {
            Some(NodeData::Text(piece)) => text.push_str(piece),
            Some(NodeData::Element { .. }) if dom.tag(inner) == "br" => text.push('\n'),
            _ => {}
        }
    }
    dom.work.charge(text.len());
    text.replace('\u{FEFF}', "").trim().to_owned()
}

/// What a cell says.
fn raw(dom: &Dom, cell: NodeId) -> Raw {
    if let Some(ticked) = ticked(dom, cell) {
        let text = if ticked { "Yes" } else { "No" };
        return Raw {
            text: text.to_owned(),
            ..Raw::default()
        };
    }
    let all = || dom.subtree(cell);
    let options = all().filter(|id| dom.has_any_class(*id, &["selected-value", "status-value"]));
    let options: Vec<(String, String)> = options.map(|id| option(dom, id)).collect();
    let links = all().filter(|id| dom.tag(*id) == "a");
    let links = links.filter_map(|id| dom.attribute(id, "href"));
    let links: Vec<String> = links.map(str::to_owned).collect();
    let names: Vec<&str> = options.iter().map(|(name, _)| &**name).collect();
    let mut words = match names.is_empty() {
        true => text(dom, cell),
        false => names.join(", "),
    };
    if all().any(|id| dom.tag(id) == "time") {
        words = words.replace('@', "");
    }
    // A cell has no links in its text, so the address of one on the web stands behind it.
    for link in &links {
        let is_web = link.starts_with("http://") || link.starts_with("https://");
        if is_web && !words.contains(&**link) && in_address(link).is_none() {
            words.push_str(&format!(" ({link})"));
        }
    }
    Raw {
        text: words,
        options,
        links,
    }
}

/// Whether the checkbox in a cell is ticked, if there is one.
fn ticked(dom: &Dom, cell: NodeId) -> Option<bool> {
    dom.subtree(cell).find_map(|id| {
        let is_on = dom.has_class(id, "checkbox-on");
        (is_on || dom.has_class(id, "checkbox-off")).then_some(is_on)
    })
}

/// An option, with the name of its colour.
fn option(dom: &Dom, id: NodeId) -> (String, String) {
    let mut classes = dom.class(id).split_ascii_whitespace();
    let color = classes.find_map(|class| class.strip_prefix("select-value-color-"));
    (text(dom, id), color.unwrap_or_default().to_owned())
}
