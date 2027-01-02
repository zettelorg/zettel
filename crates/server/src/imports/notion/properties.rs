//! What a page of Notion has of properties, and what a database is made of.
//!
//! A column has no id in any export, so it is known by its name: whoever imports a later export of the same database gets the values of
//! its new rows into the columns that are there.

use zettel_api::{
    BlockColor, CellNumber, ImportWarning as W, ItemOrdinal, NewPropertyKind, PageId, PropertyId,
};
use zettel_db::imports::{
    ImportedCell, ImportedColumn, ImportedDatabase, ImportedOption, ImportedProperties,
    ImportedProperty, ImportedValue, Origin, ValueOf,
};
use zettel_import::{
    CellValue, Choice, Color, Column, ColumnKind, NotionExport, NotionKind, NotionTable as Table,
    NotionTableDamage as TableDamage, notion_color,
};

use super::super::blocks::nearest_color;
use super::super::session::index;
use super::super::source::Beside;
use super::super::tally::Tally;
use super::super::types::{ordinal, property_id};

/// What a column of the database on this page is called in the import.
fn called(database: PageId, column: &Column) -> PropertyId {
    property_id(database.0, column.name.as_str().as_bytes())
}

/// The colour that an option had. Markdown does not say any, and then it is one that goes with the name.
fn color(choice: &Choice) -> BlockColor {
    const ANY: [BlockColor; 5] = [
        BlockColor::Blue,
        BlockColor::Green,
        BlockColor::Amber,
        BlockColor::Rose,
        BlockColor::Violet,
    ];
    if choice.color.is_empty() {
        let sum = choice
            .name
            .as_str()
            .bytes()
            .fold(0, |sum: usize, byte| sum + usize::from(byte));
        return ANY
            .get(sum % ANY.len())
            .copied()
            .unwrap_or(BlockColor::Grey);
    }
    let css = notion_color(&choice.color).and_then(Color::from_css);
    css.and_then(nearest_color).unwrap_or(BlockColor::Grey)
}

fn kind(kind: ColumnKind) -> NewPropertyKind {
    match kind {
        ColumnKind::Text => NewPropertyKind::Text,
        ColumnKind::Number => NewPropertyKind::Number,
        ColumnKind::Checkbox => NewPropertyKind::Checkbox,
        ColumnKind::Date => NewPropertyKind::Date,
        ColumnKind::Select => NewPropertyKind::Select,
        ColumnKind::MultiSelect => NewPropertyKind::MultiSelect,
        ColumnKind::Url => NewPropertyKind::Url,
        ColumnKind::Relation => NewPropertyKind::Relation,
    }
}

/// All that a page has of properties, and what goes on the page instead, with the name of its column.
pub(super) fn of<R>(
    export: &NotionExport<R>,
    note: ItemOrdinal,
    beside: Beside<'_>,
    tally: &mut Tally,
) -> (ImportedProperties, Vec<(String, String)>) {
    let sheet = export.sheet(index(note));
    let says = sheet.map(|sheet| sheet.says.clone()).unwrap_or_default();
    for (name, _) in &says {
        tally.tell(W::PropertyAsText, name, 1);
    }
    let (properties, rest) = in_database(export, note, beside, tally);
    let title = sheet.and_then(|sheet| sheet.long_title.clone());
    let title = title.map(|title| ("Title".to_owned(), title));
    let links = sheet.map(|sheet| sheet.title_links.join(" "));
    let links = links.filter(|links| !links.is_empty());
    let links = links.map(|links| ("Link in the title".to_owned(), links));
    let on_page = title.into_iter().chain(links).chain(says).chain(rest);
    (properties, on_page.collect())
}

fn in_database<R>(
    export: &NotionExport<R>,
    note: ItemOrdinal,
    beside: Beside<'_>,
    tally: &mut Tally,
) -> (ImportedProperties, Vec<(String, String)>) {
    let mut properties = ImportedProperties::default();
    let kind = export.sheet(index(note)).map(|sheet| sheet.kind);
    let Some(page) = beside.places.page(note) else {
        return (properties, Vec::new());
    };
    match kind {
        Some(NotionKind::Database(table)) => {
            if let Some(table) = export.tables().get(table) {
                properties.database = Some(database(export, (page, table), beside, tally));
            }
            (properties, Vec::new())
        }
        Some(NotionKind::Row(table, row)) => {
            let note = export.tree().notes().get(index(note));
            let above = note.and_then(|note| export.tree().place(note.parent.as_ref()?));
            let above = above.and_then(|above| beside.places.page(ordinal(above)));
            let columns = export
                .tables()
                .get(table)
                .map(|table| table.columns.as_slice());
            let Some((database, columns)) = above.zip(columns) else {
                return (properties, Vec::new());
            };
            let says = export.row(table, row);
            for (name, _) in &says.rest {
                tally.tell(W::PropertyAsText, name, 1);
            }
            for (at, value) in says.values {
                let column = columns.get(at);
                if let Some((name, pages)) = gone(&value, column, beside) {
                    tally.tell(W::RelationsLeftOut, name, pages);
                }
                let cell = cell(value, column, beside);
                match column.zip(cell) {
                    Some((column, cell)) => properties.values.push(ImportedValue {
                        of: ValueOf::Column {
                            id: called(database, column),
                            database,
                        },
                        cell,
                    }),
                    None => tally.once(W::PropertiesLeftOut),
                }
            }
            (properties, says.rest)
        }
        Some(NotionKind::Page | NotionKind::Folder | NotionKind::Files) | None => {
            (properties, Vec::new())
        }
    }
}

/// The pages of a relation that are not imported, and what the column is called.
fn gone<'c>(
    value: &CellValue,
    column: Option<&'c Column>,
    beside: Beside<'_>,
) -> Option<(&'c str, usize)> {
    let CellValue::Pages(pages) = value else {
        return None;
    };
    let is_gone = |page: &&usize| beside.places.page(ordinal(**page)).is_none();
    let gone = pages.iter().filter(is_gone).count();
    (gone > 0).then_some((column?.name.as_str(), gone))
}

fn option(choice: &Choice) -> ImportedOption {
    ImportedOption {
        name: choice.name.clone(),
        color: color(choice),
    }
}

fn database<R>(
    export: &NotionExport<R>,
    (page, table): (PageId, &Table),
    beside: Beside<'_>,
    tally: &mut Tally,
) -> ImportedDatabase {
    let columns = table.columns.iter().map(|column| {
        if column.was_other {
            tally.tell(W::PropertyAsText, column.name.as_str(), 1);
        }
        if let Some(name) = &column.was_called {
            tally.tell(W::TitleShortened, name, 1);
        }
        // The database that it leads to, if the export has it: that of the first page that it names.
        let leads_to = column.leads_to.and_then(|place| {
            let sheet = export.sheet(place)?;
            let note = export.tree().notes().get(place)?;
            let above = export.tree().place(note.parent.as_ref()?)?;
            let is_row = matches!(sheet.kind, NotionKind::Row(..));
            beside.places.page(ordinal(above)).filter(|_| is_row)
        });
        ImportedColumn::Own(ImportedProperty {
            id: called(page, column),
            name: column.name.clone(),
            kind: kind(column.kind),
            options: column.options.iter().map(option).collect(),
            relates_to: leads_to,
            origin: Origin::Workspace,
        })
    });
    let columns = columns.collect();
    if table.is_guessed {
        tally.add(W::PropertyKindGuessed, table.columns.len());
    }
    if let Some(name) = &table.titles {
        tally.tell(W::LayoutLost, &format!("the name of the titles: {name}"), 1);
    }
    match table.damage {
        TableDamage::None => {}
        TableDamage::Letters => tally.once(W::InvalidUtf8),
        TableDamage::Lost => tally.once(W::DamagedContent),
    }
    tally.add(W::PropertiesLeftOut, table.left_out);
    for (column, values) in &table.unclear {
        tally.tell(W::PropertiesLeftOut, column, *values);
    }
    ImportedDatabase {
        columns,
        // It gets the first one that any database has.
        views: Vec::new(),
    }
}

fn cell(value: CellValue, column: Option<&Column>, beside: Beside<'_>) -> Option<ImportedCell> {
    let option_of = |name| {
        let known = column?.options.iter().find(|choice| choice.name == name);
        Some(known.map_or_else(
            || ImportedOption {
                name,
                color: BlockColor::Grey,
            },
            option,
        ))
    };
    Some(match value {
        CellValue::Text(text) => ImportedCell::Text(text),
        CellValue::Url(url) => ImportedCell::Url(url),
        CellValue::Number(number) => ImportedCell::Number(CellNumber::try_from(number).ok()?),
        CellValue::Ticked => ImportedCell::Ticked,
        CellValue::Days(first, last) => ImportedCell::Days(first.into(), last.map(Into::into)),
        CellValue::Select(name) => ImportedCell::Select(option_of(name)?),
        CellValue::MultiSelect(names) => {
            ImportedCell::MultiSelect(names.into_iter().filter_map(option_of).collect())
        }
        CellValue::Pages(places) => {
            let pages = places.into_iter();
            let pages = pages.filter_map(|place| beside.places.page(ordinal(place)));
            ImportedCell::Pages(pages.collect())
        }
    })
}
