//! The schema as data, to compare the editor's with.

use std::collections::BTreeMap;

use serde::Serialize;
use zettel_api::TextKind;

use super::DOC_SCHEMA_VERSION;
use super::names::{MarkKind, NodeKind, attribute};

/// All of the schema. As JSON it is what the tests of the editor read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SchemaDescription {
    pub version: u32,
    /// By name. The document itself is `doc`.
    pub nodes: BTreeMap<&'static str, NodeDescription>,
    pub marks: BTreeMap<&'static str, MarkDescription>,
    /// The values of `kind` on a `textBlock`. An unknown one is shown as the first.
    pub text_kinds: Vec<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NodeDescription {
    pub group: Option<&'static str>,
    /// ProseMirror's expression for the children, empty for none.
    pub content: &'static str,
    /// Whether the text inside may have marks. An editor deletes a node that has them although it
    /// may not.
    pub marks: bool,
    pub attributes: BTreeMap<&'static str, AttributeDefault>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MarkDescription {
    pub attributes: BTreeMap<&'static str, AttributeDefault>,
    /// The marks that this one replaces when it is put on the same text. Usually only itself, and
    /// for a mark that can overlap itself, none.
    pub excludes: Vec<&'static str>,
}

/// The value of an attribute that is not there. It is never written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum AttributeDefault {
    Null,
    Number(u8),
    Text(&'static str),
}

type Attributes = Vec<(&'static str, AttributeDefault)>;

/// The schema of this version.
#[must_use]
pub fn describe() -> SchemaDescription {
    let root = NodeDescription {
        group: None,
        content: "block*",
        marks: false,
        attributes: BTreeMap::new(),
    };
    let nodes = NodeKind::ALL.iter().map(|kind| (kind.name(), node(*kind)));
    SchemaDescription {
        version: DOC_SCHEMA_VERSION,
        nodes: nodes.chain([("doc", root)]).collect(),
        marks: MarkKind::ALL
            .iter()
            .map(|kind| (kind.name(), mark(*kind)))
            .collect(),
        text_kinds: TextKind::ALL.iter().map(|kind| kind.as_str()).collect(),
    }
}

fn node(kind: NodeKind) -> NodeDescription {
    let (group, content) = match kind {
        NodeKind::TextBlock => (Some("block"), "inline*"),
        NodeKind::CodeBlock => (Some("block"), "text*"),
        NodeKind::Divider
        | NodeKind::Image
        | NodeKind::File
        | NodeKind::PageBlock
        | NodeKind::DatabaseBlock
        | NodeKind::Contents => (Some("block"), ""),
        NodeKind::Table => (Some("block"), "tableRow*"),
        NodeKind::TableRow => (None, "(tableCell | tableHeader)*"),
        NodeKind::TableCell | NodeKind::TableHeader => (None, "inline*"),
        NodeKind::HardBreak | NodeKind::Mention | NodeKind::PageLink => (Some("inline"), ""),
    };
    let mut attributes = own_attributes(kind);
    if group == Some("block") {
        attributes.push((attribute::ID, AttributeDefault::Null));
        attributes.push((attribute::INDENT, AttributeDefault::Number(0)));
    }
    NodeDescription {
        group,
        content,
        marks: content == "inline*",
        attributes: attributes.into_iter().collect(),
    }
}

/// The attributes of a node, without the id and the indent that every block has.
pub(crate) fn own_attribute_names(kind: NodeKind) -> Vec<&'static str> {
    let attributes = own_attributes(kind).into_iter();
    attributes.map(|(name, _)| name).collect()
}

fn own_attributes(kind: NodeKind) -> Attributes {
    let null = |name| (name, AttributeDefault::Null);
    match kind {
        NodeKind::TextBlock => {
            let paragraph = AttributeDefault::Text(TextKind::Paragraph.as_str());
            vec![
                (attribute::KIND, paragraph),
                null(attribute::LEVEL),
                null(attribute::CHECKED),
                null(attribute::ICON),
                null(attribute::COLOR),
                null(attribute::START),
            ]
        }
        NodeKind::CodeBlock => vec![
            null(attribute::LANGUAGE),
            null(attribute::LONG_LINES),
            null(attribute::VIEW),
            null(attribute::HEIGHT),
        ],
        NodeKind::Image => vec![
            null(attribute::FILE_ID),
            null(attribute::ALT),
            null(attribute::WIDTH),
            null(attribute::ALIGN),
            null(attribute::NATURAL_WIDTH),
            null(attribute::NATURAL_HEIGHT),
        ],
        NodeKind::File => vec![null(attribute::FILE_ID), null(attribute::NAME)],
        NodeKind::PageBlock | NodeKind::PageLink => vec![null(attribute::PAGE_ID)],
        NodeKind::DatabaseBlock => vec![null(attribute::PAGE_ID), null(attribute::VIEW_ID)],
        NodeKind::TableCell | NodeKind::TableHeader => vec![
            (attribute::COLUMNS, AttributeDefault::Number(1)),
            (attribute::ROWS, AttributeDefault::Number(1)),
            null(attribute::COLUMN_WIDTHS),
        ],
        NodeKind::Mention => vec![null(attribute::ID), null(attribute::USER_ID)],
        NodeKind::Divider
        | NodeKind::Table
        | NodeKind::TableRow
        | NodeKind::HardBreak
        | NodeKind::Contents => Vec::new(),
    }
}

fn mark(kind: MarkKind) -> MarkDescription {
    let names: &[&str] = match kind {
        MarkKind::Bold
        | MarkKind::Italic
        | MarkKind::Underline
        | MarkKind::Strike
        | MarkKind::Code
        | MarkKind::Math => &[],
        MarkKind::Link => &[attribute::HREF],
        MarkKind::Color => &[attribute::TEXT, attribute::BACKGROUND],
        MarkKind::Comment => &[attribute::THREAD_ID],
    };
    MarkDescription {
        attributes: names
            .iter()
            .map(|name| (*name, AttributeDefault::Null))
            .collect(),
        excludes: match kind {
            MarkKind::Bold
            | MarkKind::Italic
            | MarkKind::Underline
            | MarkKind::Strike
            | MarkKind::Code
            | MarkKind::Math
            | MarkKind::Link
            | MarkKind::Color => vec![kind.name()],
            MarkKind::Comment => Vec::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use sha2::{Digest as _, Sha256};

    use super::*;

    /// The hash of the description of each version. **Never change a row that has shipped**: a
    /// changed description is a new version, with a new row.
    const FROZEN: [(u32, &str); 7] = [
        (
            1,
            "2743ee528cc06ed855c887c1fb60ce6d4ef11ce8208ddb8d1479c49e028c35c8",
        ),
        // A picture says how large it is, so that its place is kept before it has loaded.
        (
            2,
            "9a07e8b730d596d8a66321029a346a40ac10de4fec55c13ecaeaa3678c55ff29",
        ),
        // A block of code can be shown as what it makes, and says how high.
        (
            3,
            "d711322f5a562ac67d009ab87fe088cc0c951866f3db60b32883ef618d7ac931",
        ),
        // A line that is one link can be shown as a preview of where it leads, or as a player.
        (
            4,
            "6097a695ef1007a9792ed3c4996fa34fc19a0d57ea8faec024605890838dcef0",
        ),
        // Long lines of code can be broken, and a picture can be in the middle or at the far side.
        (
            5,
            "4185be79eed81f001120b9b9d411297120bb1c751df928c0019afb806ed69425",
        ),
        // A block lists the headings of its page, and words can be a formula.
        (
            6,
            "479fd806abd876c49cf1454e5dd2e337aa5402e4eb5b388d8b0731c8ffdad2db",
        ),
        // A page shows the rows of a database.
        (
            7,
            "fb788355d3ae33dc4afe25d660b363f991f74d1abcb0c3ff8c621a3c11b0c46b",
        ),
    ];

    #[test]
    fn a_changed_schema_has_a_new_version() {
        let json = serde_json::to_vec(&describe()).unwrap();
        let hash: String = Sha256::digest(&json)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(FROZEN.last(), Some(&(DOC_SCHEMA_VERSION, hash.as_str())));
        assert!(FROZEN.is_sorted_by_key(|(version, _)| *version));
    }

    #[test]
    fn the_description_reads_like_a_prosemirror_schema() {
        let json = serde_json::to_value(describe()).unwrap();
        assert_eq!(json["version"], 7);
        assert_eq!(
            json["nodes"]["textBlock"],
            json!({
                "group": "block",
                "content": "inline*",
                "marks": true,
                "attributes": {
                    "id": null, "indent": 0, "kind": "paragraph", "level": null, "checked": null,
                    "icon": null, "color": null, "start": null,
                },
            })
        );
        assert_eq!(json["nodes"]["codeBlock"]["marks"], false);
        assert_eq!(json["nodes"]["doc"]["content"], "block*");
        assert_eq!(
            json["marks"]["comment"],
            json!({ "attributes": { "threadId": null }, "excludes": [] })
        );
        assert_eq!(json["marks"]["bold"]["excludes"], json!(["bold"]));
        assert_eq!(json["text_kinds"][0], "paragraph");
    }
}
