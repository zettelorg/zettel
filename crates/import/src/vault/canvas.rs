//! A canvas of Obsidian: what is written on its cards, in the order in which somebody reads them. A page draws no canvas.

use serde::Deserialize;

/// What a card takes in memory for each byte of the file, at most.
pub(super) const PER_BYTE: usize = 150;

/// Something on a canvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Card {
    /// Markdown.
    Text(String),
    /// A file of the vault, by its path.
    File(String),
    /// An address on the web.
    Link(String),
    /// What is written over a group of cards.
    Group(String),
}

/// The cards from the top down, and from left to right. `None` if it is something else.
pub(super) fn cards(json: &str) -> Option<Vec<Card>> {
    #[derive(Deserialize)]
    struct Canvas {
        #[serde(default)]
        nodes: Vec<Node>,
    }

    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Node {
        text: Option<String>,
        file: Option<String>,
        url: Option<String>,
        label: Option<String>,
        x: f64,
        y: f64,
    }

    if json.trim().is_empty() {
        return Some(Vec::new());
    }
    if !json.trim_start().starts_with('{') {
        return None;
    }
    let mut canvas: Canvas = serde_json::from_str(json).ok()?;
    let order =
        |one: &Node, other: &Node| one.y.total_cmp(&other.y).then(one.x.total_cmp(&other.x));
    canvas.nodes.sort_by(order);
    let cards = canvas.nodes.into_iter().filter_map(|node| {
        let text = node.text.map(Card::Text);
        let file = || node.file.map(Card::File);
        let link = || node.url.map(Card::Link);
        let group = || node.label.map(Card::Group);
        text.or_else(file).or_else(link).or_else(group)
    });
    Some(cards.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_are_read_from_the_top_down() {
        let json = r#"{"nodes":[
            {"id":"1","type":"text","text":"below","x":0,"y":300,"width":5},
            {"id":"2","type":"file","file":"a/b.md","x":200,"y":0},
            {"id":"3","type":"link","url":"https://example.org","x":-10,"y":0},
            {"id":"4","type":"group","label":"All","x":-50,"y":-50},
            {"id":"5","type":"group","x":0,"y":0}
        ],"edges":[{"id":"6","fromNode":"1","toNode":"2"}]}"#;
        let expected = [
            Card::Group("All".to_owned()),
            Card::Link("https://example.org".to_owned()),
            Card::File("a/b.md".to_owned()),
            Card::Text("below".to_owned()),
        ];
        assert_eq!(cards(json).as_deref(), Some(&expected[..]));
        assert_eq!(cards(""), Some(Vec::new()));
        assert_eq!(cards("[]"), None);
        assert_eq!(cards("{\"nodes\": 1}"), None);
    }
}
