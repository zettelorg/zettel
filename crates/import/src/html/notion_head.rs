//! What a page of Notion says of itself above its text: its title, its icon and its properties. A database has its table there.

use std::collections::HashSet;

use super::dom::{DOCUMENT, Dom, Node, NodeData, NodeId};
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
    /// How much memory all of it takes, about.
    pub(crate) bytes: usize,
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
    /// Nobody can read it, or it takes more work than it may.
    TooComplex,
    NoRoom,
}

/// How much memory a head takes by now. It is counted with each cell, because tables in each other can say the same text very often.
struct Taken<'d> {
    dom: &'d Dom,
    bytes: usize,
    most: usize,
}

impl Taken<'_> {
    /// Counts what was read last. An error if that is too much, or if the work is: then some of it was not read.
    fn add(&mut self, bytes: usize) -> Result<(), NoHead> {
        self.bytes = self.bytes.saturating_add(bytes);
        match (self.dom.work.is_exceeded(), self.bytes > self.most) {
            (true, _) => Err(NoHead::TooComplex),
            (false, true) => Err(NoHead::NoRoom),
            (false, false) => Ok(()),
        }
    }
}

pub(crate) fn page_head(html: &str, room: usize) -> Result<PageHead, NoHead> {
    let head = html.find(BODY).and_then(|end| html.get(..end));
    let (head, room) =
        instructions::keep_words(head.unwrap_or(html), room).ok_or(NoHead::NoRoom)?;
    let dom = parse::parse(&Hoisted::new(&head), room).map_err(|error| match error {
        NoDom::TooComplex => NoHead::TooComplex,
        NoDom::NoRoom => NoHead::NoRoom,
    })?;
    let nodes = dom.nodes.len().saturating_mul(size_of::<Node>());
    read(&dom, room.saturating_sub(nodes))
}

fn read(dom: &Dom, most: usize) -> Result<PageHead, NoHead> {
    let mut head = PageHead::default();
    let mut taken = Taken {
        dom,
        bytes: 0,
        most,
    };
    for id in dom.subtree(DOCUMENT) {
        match dom.tag(id) {
            "article" => head.id = dom.attribute(id, "id").and_then(id_of),
            // That of the file, if there is no better one.
            "title" if head.title.is_empty() => head.title = text(dom, id),
            "h1" if dom.has_class(id, "page-title") => {
                head.title = text(dom, id);
                let links = unsaid(dom, id).into_iter();
                head.title_links = links.map(str::to_owned).collect();
                let links = head.title_links.iter().map(|link| link.len() + 32);
                taken.add(head.title.len() + links.sum::<usize>())?;
            }
            "div" if dom.has_class(id, "page-header-icon") => {
                let sign = text(dom, id);
                taken.add(sign.len())?;
                head.icon = Some(sign).filter(|sign| !sign.is_empty());
            }
            "table" if dom.has_class(id, "properties") => {
                for row in dom.subtree(id).filter(|id| dom.tag(*id) == "tr") {
                    if let Some((name, class, value)) = property(dom, row) {
                        taken.add(name.len() + class.len() + 96 + value.bytes())?;
                        head.properties.push((name, class, value));
                    }
                }
            }
            "table" if dom.has_class(id, "collection-content") && head.table.is_none() => {
                head.table = Some(table(dom, id, &mut taken)?);
            }
            _ => {}
        }
    }
    taken.add(0)?;
    head.bytes = taken.bytes;
    Ok(head)
}

fn child(dom: &Dom, id: NodeId, tag: &str) -> Option<NodeId> {
    dom.children(id).find(|child| dom.tag(*child) == tag)
}

fn property(dom: &Dom, row: NodeId) -> Option<(String, String, Raw)> {
    let name = text(dom, child(dom, row, "th")?);
    let value = raw(dom, child(dom, row, "td")?);
    Some((name, dom.class(row).to_owned(), value))
}

fn table(dom: &Dom, id: NodeId, taken: &mut Taken<'_>) -> Result<HeadTable, NoHead> {
    let mut table = HeadTable::default();
    for row in dom.subtree(id).filter(|id| dom.tag(*id) == "tr") {
        let mut cells = Vec::new();
        for cell in dom.children(row) {
            match dom.tag(cell) {
                "th" => {
                    let sign = dom.subtree(cell).find(|id| dom.tag(*id) == "svg");
                    let class = sign.map(|sign| dom.class(sign).to_owned());
                    let (name, class) = (text(dom, cell), class.unwrap_or_default());
                    taken.add(name.len() + class.len() + 48)?;
                    table.columns.push((name, class));
                }
                "td" => {
                    let cell = raw(dom, cell);
                    taken.add(cell.bytes())?;
                    cells.push(cell);
                }
                _ => {}
            }
        }
        if !cells.is_empty() {
            taken.add(96)?;
            table
                .rows
                .push((dom.attribute(row, "id").and_then(id_of), cells));
        }
    }
    Ok(table)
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
            Some(NodeData::Text(piece)) if piece.trim_start_matches('\u{FEFF}').is_empty() => {
                dom.work.charge(piece.len());
            }
            Some(NodeData::Text(piece)) => {
                dom.work.charge(piece.len());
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
    // One in another one is a part of its name.
    let options = dom.subtree_pruned(cell, |id| !is_option(dom, id));
    let options = options.filter(|id| is_option(dom, *id));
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
    for link in unsaid(dom, cell) {
        if in_address(link).is_none() {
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

/// Where the links and the pictures in an element are on the web, each once, and without those whose own words say it. There can be very
/// many, so none is looked for in all that stands there.
fn unsaid(dom: &Dom, id: NodeId) -> Vec<&str> {
    let mut known = HashSet::new();
    let mut unsaid = Vec::new();
    for inner in dom.subtree(id) {
        let address = match dom.tag(inner) {
            "a" => dom.attribute(inner, "href"),
            "img" if !dom.has_any_class(inner, &ICONS) => dom.attribute(inner, "src"),
            _ => None,
        };
        let Some(address) = address.filter(|address| is_web(address)) else {
            continue;
        };
        if known.insert(address) && !text(dom, inner).contains(address) {
            unsaid.push(address);
        }
    }
    unsaid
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

#[cfg(test)]
mod tests {
    use super::*;

    fn dom(html: &str) -> Dom {
        let Ok(dom) = parse::parse(&Hoisted::new(html), usize::MAX) else {
            panic!("it can be parsed: {html:.80}");
        };
        dom
    }

    /// The work that reading the head of this takes for each byte of it.
    fn work(html: &str) -> usize {
        let dom = dom(html);
        let before = dom.work.left();
        assert!(read(&dom, usize::MAX).is_ok(), "{html:.80}");
        (before - dom.work.left()) / html.len()
    }

    /// Each of very many cells has its share of the work, so a large database is read, and there is some left.
    #[test]
    fn a_large_table_is_read() {
        let of = |cell: &str, count: usize| {
            let row = format!(
                "<tr id=\"a0000000-0000-0000-0000-000000000001\"><td class=\"cell-title\"><a href=\"x\">x</a></td>{}</tr>",
                cell.repeat(10)
            );
            format!(
                "<table class=\"collection-content\">{}</table>",
                row.repeat(count)
            )
        };
        let option = "<td class=\"cell-b\"><span class=\"selected-value select-value-color-red\">a</span></td>";
        let link = "<td class=\"cell-c\"><a href=\"https://example.org/a\" class=\"url-value\">https://example.org/a</a></td>";
        let head = read(&dom(&of(link, 1_000)), usize::MAX).unwrap();
        let rows = head.table.unwrap().rows;
        assert!(rows.len() == 1_000 && rows.iter().all(|(_, cells)| cells.len() == 11));
        for cell in [
            "<td></td>",
            "<td>1</td>",
            "<td class=\"cell-a\">1</td>",
            option,
            link,
        ] {
            let (few, many) = (work(&of(cell, 1_000)), work(&of(cell, 4_000)));
            assert!(few == many && many <= 8, "{cell}: {few} {many}");
        }
    }

    /// Tables in each other would say one long text again and again.
    #[test]
    fn tables_in_each_other_stop_at_the_limit() {
        let text = "word ".repeat(400_000);
        for (begin, end) in [
            (
                "<table class=\"properties\"><tr><th>a</th><td>",
                "</td></tr></table>",
            ),
            (
                "<table class=\"collection-content\"><tr><td>",
                "</td></tr></table>",
            ),
            (
                "<table class=\"properties\"><tr><th>a</th><td><span class=\"selected-value\">",
                "</span></td></tr></table>",
            ),
        ] {
            let html = format!("{}{text}{}", begin.repeat(20), end.repeat(20));
            let room = 24 << 20;
            let mut found = None;
            let taken = allocation_counter::measure(|| found = Some(page_head(&html, room)));
            let found = found.unwrap();
            assert!(found.is_err(), "{begin}");
            assert!(taken.bytes_max < 64 << 20, "{begin}: {}", taken.bytes_max);
        }
    }

    /// The second cell is one too many, and no further one is read.
    #[test]
    fn a_cell_counts_while_the_others_are_to_come() {
        let (begin, end) = (
            "<table class=\"properties\"><tr><th>a</th><td>",
            "</td></tr></table>",
        );
        let html = format!(
            "{}{}{}",
            begin.repeat(2),
            "x".repeat(300_000),
            end.repeat(2)
        );
        assert_eq!(page_head(&html, 500_000).err(), Some(NoHead::NoRoom));
        assert!(page_head(&html, 1 << 30).is_ok());
    }

    /// The addresses of a cell are all there, and twice as many take twice the work.
    #[test]
    fn very_many_links_take_their_share() {
        let links = |count: usize| {
            let links = (0..count).map(|n| format!("<a href=\"https://a.org/{n}\">x</a>"));
            links.collect::<String>()
        };
        let cell = |count| {
            format!(
                "<table class=\"properties\"><tr><th>a</th><td>{}</td></tr></table>",
                links(count)
            )
        };
        let title = |count| format!("<h1 class=\"page-title\">{}</h1>", links(count));
        let head = read(&dom(&cell(50_000)), usize::MAX).unwrap();
        let (_, _, value) = &head.properties[0];
        assert!(value.text.contains("(https://a.org/0) (https://a.org/1)"));
        assert!(value.text.ends_with("(https://a.org/49999)"));
        let head = read(&dom(&title(50_000)), usize::MAX).unwrap();
        assert_eq!(head.title_links.len(), 50_000);
        for (few, many) in [(cell(10_000), cell(40_000)), (title(10_000), title(40_000))] {
            assert!(work(&many) <= work(&few), "{few:.60}");
        }
    }

    #[test]
    fn an_address_stands_behind_a_cell_once() {
        let html = "<table class=\"properties\"><tr><th>a</th><td><a href=\"https://a.org\">https://a.org</a> \
            <a href=\"https://a.org\">x</a> <a href=\"https://b.org\">y</a> <a href=\"https://b.org\">z</a>\
            <span class=\"selected-value\">o<span class=\"selected-value\">p</span></span></td></tr></table>";
        let head = read(&dom(html), usize::MAX).unwrap();
        let (_, _, value) = &head.properties[0];
        assert!(
            value.text.ends_with("x y z (https://b.org)"),
            "{}",
            value.text
        );
        assert!(value.text.starts_with("op "), "{}", value.text);
    }

    #[test]
    fn the_text_of_an_icon_is_counted_as_memory() {
        let sign = "x".repeat(200_000);
        let html = format!(
            "<article><header><div class=\"page-header-icon\">{sign}</div></header></article>"
        );
        let head = page_head(&html, 1 << 30).ok().unwrap();
        assert_eq!(head.icon.map(|icon| icon.len()), Some(sign.len()));
        assert!(head.bytes >= sign.len(), "{}", head.bytes);
    }
}
