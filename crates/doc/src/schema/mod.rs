//! The shape of a page's document: which nodes, attributes and marks there are, and their names.
//!
//! A document is a flat list of blocks. A block's children are the blocks right after it with a
//! larger `indent`, so no block is inside another, and moving one never copies its children.
//!
//! The editor in the browser has the same schema in its own terms. [`describe()`] gives this one as
//! data, and a test there compares the two.

mod describe;
mod names;

pub(crate) use describe::own_attribute_names;
pub use describe::{
    AttributeDefault, MarkDescription, NodeDescription, SchemaDescription, describe,
};
pub(crate) use names::{AS_HTML, MarkKind, NodeKind, attribute};

use crate::engine::{Config, MarkHolders};

/// The version of the schema. A client with another version may not edit, because an editor deletes
/// what its schema does not have. Raise it with any change to [`describe()`].
pub const DOC_SCHEMA_VERSION: u32 = zettel_api::WIRE_LIMITS.doc_schema_version;

/// The nodes that contain an `XmlText` even when they are empty.
#[must_use]
pub fn text_holders() -> [&'static str; 4] {
    [
        NodeKind::TextBlock,
        NodeKind::CodeBlock,
        NodeKind::TableCell,
        NodeKind::TableHeader,
    ]
    .map(NodeKind::name)
}

/// The nodes whose text may have marks, as [`describe()`] says it of each.
fn mark_holders() -> MarkHolders {
    let nodes = describe().nodes;
    let with_marks = nodes.iter().filter(|(_, node)| node.marks);
    with_marks.map(|(name, _)| *name).collect()
}

/// How the engine has to be set up to hold a page.
#[must_use]
pub fn engine_config() -> Config {
    Config::new(text_holders()).with_marks_in(mark_holders())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Limits;

    #[test]
    fn the_nodes_with_text_are_the_text_holders() {
        let with_text: Vec<_> = describe()
            .nodes
            .into_iter()
            .filter(|(_, node)| matches!(node.content, "inline*" | "text*"))
            .map(|(name, _)| name)
            .collect();
        let mut holders = text_holders();
        holders.sort_unstable();
        assert_eq!(with_text, holders);
    }

    #[test]
    fn code_takes_no_marks_and_every_line_does() {
        let config = engine_config();
        let takes: Vec<_> = text_holders()
            .into_iter()
            .filter(|name| config.mark_holders.contains(name))
            .collect();
        assert_eq!(takes, ["textBlock", "tableCell", "tableHeader"]);
    }

    #[test]
    fn the_ui_is_told_the_limits_of_the_engine() {
        let limits = Limits::default();
        assert_eq!(zettel_api::WIRE_LIMITS.update_bytes, limits.update_bytes);
        assert_eq!(
            zettel_api::WIRE_LIMITS.document_bytes,
            limits.document_bytes
        );
        assert_eq!(
            zettel_api::WIRE_LIMITS.page_blocks,
            limits.document_children
        );
    }
}
