//! What a page of Notion says of itself above its text: its title, its icon and its properties. A database has its table there.

use std::collections::HashSet;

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
    /// Where the links in the title lead on the web. A title here has none.
    pub(crate) title_links: Vec<String>,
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
            "h1" if dom.has_class(id, "page-title") => {
                head.title = text(dom, id);
                let links = dom.subtree(id).filter(|id| dom.tag(*id) == "a");
                let links = links.filter_map(|id| dom.attribute(id, "href"));
                let links = links.filter(|link| is_web(link) && !head.title.contains(*link));
                head.title_links = links.map(str::to_owned).collect();
            }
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
    text_but(dom, id, |_| false)
}

/// The words of a cell. Notion puts an `@` before a day, and that one is no part of it. Any other is.
fn text_of_cell(dom: &Dom, cell: NodeId) -> String {
    let days = dom.subtree(cell).filter(|id| dom.tag(*id) == "time");
    let signs = days.filter_map(|day| {
        let mut inner = dom.subtree(day);
        inner.find(|id| {
            matches!(
                dom.node(*id).map(|node| &node.data),
                Some(NodeData::Text(_))
            )
        })
    });
    let signs: HashSet<NodeId> = signs.collect();
    words(dom, cell, |_| false, |id| signs.contains(&id))
}

/// The words of an element without those of some that are in it.
pub(super) fn text_but(dom: &Dom, id: NodeId, is_other: impl Fn(NodeId) -> bool) -> String {
    words(dom, id, is_other, |_| false)
}

/// Whether this is how a formula looks, and its source stands beside it: as MathML, and once more as boxes. Only the source is what
/// somebody has written.
fn is_drawing(dom: &Dom, id: NodeId) -> bool {
    let Some(above) = dom.node(id).and_then(|node| dom.node(node.parent?)) else {
        return false;
    };
    let is_source = |id: NodeId| dom.tag(id) == "annotation";
    if let Some(last) = above.last_child.filter(|last| is_source(*last)) {
        return last != id;
    }
    let first = above
        .first_child
        .filter(|_| dom.has_class(id, "katex-html"));
    first.is_some_and(|first| first != id && dom.subtree(first).any(is_source))
}

fn words(
    dom: &Dom,
    id: NodeId,
    is_other: impl Fn(NodeId) -> bool,
    has_sign: impl Fn(NodeId) -> bool,
) -> String {
    let mut text = String::new();
    // The formula that the last words are of.
    let mut formula = None;
    let is_shown = |id: NodeId| {
        !matches!(dom.tag(id), "style" | "script" | "svg")
            && !dom.has_class(id, "property-icon")
            && !is_drawing(dom, id)
            && !is_other(id)
    };
    for inner in dom.subtree_pruned(id, is_shown) {
        match dom.node(inner).map(|node| &node.data) {
            // Notion puts it behind each formula.
            Some(NodeData::Text(piece)) if piece.trim_matches('\u{FEFF}').is_empty() => {}
            Some(NodeData::Text(piece)) => {
                let above = dom.node(inner).and_then(|node| node.parent);
                let now = above.filter(|above| dom.tag(*above) == "annotation");
                if now.is_some() && formula.is_some() && now != formula {
                    text.push(' ');
                }
                formula = now;
                let sign = piece.strip_prefix('@').filter(|_| has_sign(inner));
                text.push_str(sign.unwrap_or(piece));
            }
            Some(NodeData::Element { .. }) if dom.tag(inner) == "br" => text.push('\n'),
            _ => {}
        }
    }
    dom.work.charge(text.len());
    text.replace('\u{FEFF}', "").trim().to_owned()
}

/// What a cell says.
fn raw(dom: &Dom, cell: NodeId) -> Raw {
    if let Some(ticked) = ticked(dom, cell)
        && text(dom, cell).is_empty()
    {
        let text = if ticked { "Yes" } else { "No" };
        return Raw {
            text: text.to_owned(),
            ..Raw::default()
        };
    }
    let all = || dom.subtree(cell);
    let options = all().filter(|id| is_option(dom, *id));
    let options: Vec<(String, String)> = options.map(|id| option(dom, id)).collect();
    let links = all().filter(|id| dom.tag(*id) == "a");
    let links = links.filter_map(|id| dom.attribute(id, "href"));
    let links: Vec<String> = links.map(str::to_owned).collect();
    let names: Vec<&str> = options.iter().map(|(name, _)| &**name).collect();
    let mut words = match names.is_empty() {
        true => text_of_cell(dom, cell),
        false => names.join(", "),
    };
    // What somebody has written beside its options is a part of it, and then it is no list of options.
    let beside = match names.is_empty() {
        true => String::new(),
        false => text_but(dom, cell, |id| is_option(dom, id)),
    };
    let options = match beside.is_empty() {
        true => options,
        false => {
            words = format!("{words} {beside}");
            Vec::new()
        }
    };
    // A cell has no links in its text and no pictures, so the address of one on the web stands behind it.
    let pictures = all().filter(|id| dom.tag(*id) == "img" && !dom.has_any_class(*id, &ICONS));
    let pictures = pictures.filter_map(|id| dom.attribute(id, "src"));
    for link in links.iter().map(String::as_str).chain(pictures) {
        if is_web(link) && !words.contains(link) && in_address(link).is_none() {
            words.push_str(&format!(" ({link})"));
        }
    }
    Raw {
        text: words.trim().to_owned(),
        options,
        links,
        has_more: text_but(dom, cell, |id| dom.tag(id) == "a")
            .contains(|c: char| !c.is_whitespace() && c != ','),
    }
}

pub(super) fn is_web(link: &str) -> bool {
    link.starts_with("http://") || link.starts_with("https://")
}

/// The pictures that Notion puts beside a name.
const ICONS: [&str; 2] = ["icon", "user-icon"];

fn is_option(dom: &Dom, id: NodeId) -> bool {
    dom.has_any_class(id, &["selected-value", "status-value"])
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
