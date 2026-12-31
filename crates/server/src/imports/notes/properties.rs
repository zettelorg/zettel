//! What stands at the top of a note.
//!
//! **This is the one place that says what becomes of it.** A page has its title, its other names, its tags and its times from
//! there already, and here comes everything else. As long as a page has no properties of its own, that is a table at its top, which
//! everybody can read and change. When an import can give a page properties, they are made here of the same [`Front`].

use zettel_api::{
    Block, BlockContent, CellKind, CellSpan, CodeLanguage, ImportWarning, Inline, LongLines,
    TableCell, TableRow,
};
use zettel_import::{Front, Property};

use super::super::blocks::with_id;
use super::around::Around;
use super::line;

pub(super) fn shown<R>(front: &Front, around: &mut Around<'_, R>) -> Option<Block> {
    let content = match front {
        Front::None => return None,
        Front::Source { language, text } => {
            around.tally.once(ImportWarning::FrontMatterAsCode);
            BlockContent::Code {
                language: CodeLanguage::try_from((*language).to_owned()).ok(),
                long_lines: LongLines::default(),
                text: text.clone(),
            }
        }
        Front::Properties(properties) => {
            around.tally.once(ImportWarning::PropertiesAsTable);
            let rows = properties.iter().map(|property| row(property, around));
            BlockContent::Table {
                rows: rows.collect(),
            }
        }
    };
    Some(with_id(content, 0))
}

fn row<R>(property: &Property, around: &mut Around<'_, R>) -> TableRow {
    let mut value: Vec<Inline> = Vec::new();
    for text in property.value.texts() {
        if !value.is_empty() {
            value.push(Inline::LineBreak);
        }
        value.extend(line(text, around));
    }
    let cell = |kind, text| TableCell {
        kind,
        columns: CellSpan::MIN,
        rows: CellSpan::MIN,
        text,
    };
    let name = Inline::Text {
        text: property.name.clone(),
        marks: Vec::new(),
    };
    TableRow {
        cells: vec![
            cell(CellKind::Header, vec![name]),
            cell(CellKind::Data, value),
        ],
    }
}
