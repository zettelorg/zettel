//! What an import brings of properties: databases with their columns and views, and what pages have values of.
//!
//! **Nothing that the workspace has is changed.** A property of the workspace is found by its name, as it is compared
//! everywhere, and an option by its name in its property. One that is there is used as it is. One that is not is made, and an
//! option comes after those that are there. A property that is there with another kind is another property: what the export
//! has of it stays out, but for one that belonged to a database which the export does not have ([`Origin::Elsewhere`]): it
//! gets a name of its own, such as "Status (2)", because it never was the property of that name.
//!
//! A property that comes with an import is told its id before. So whoever renames it while the import runs does not get
//! another one, and a page finds the columns of its database whichever of the two was made first.
//!
//! What names something that is still to come waits in the item of its page (`waiting.rs`): a relation to a page, and a value
//! on a page that comes before the database that the property belongs to.
//!
//! Whatever is left out is told of its note, by the word of the report for it.

mod databases;
mod needs;
mod options;
mod shared;
mod values;
mod views;
mod waiting;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use zettel_api::{
    BlockColor, CellNumber, CellText, Day, GroupKey, ImportWarning, ItemOrdinal, LinkHref,
    NewPropertyKind, OptionName, PageId, PropertyId, PropertyKind, PropertyName, UserId, ViewId,
    ViewName, ViewSetup, WarningCount, WorkspaceId,
};

pub use self::needs::Need;
pub(super) use self::needs::{Expected, expected};
use self::values::{Pending, put_values};
pub(super) use self::waiting::{Waiting, put_waiting, weight};
use super::ImportJob;
use crate::properties::{databases_showing, lists_showing};
use crate::write::WorkspaceTx;
use crate::{DbError, KnownTo, WorkspaceSignal};

/// What a page has of properties, and what it is made of if it is a database. No id of the export is in it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportedProperties {
    pub database: Option<ImportedDatabase>,
    pub values: Vec<ImportedValue>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportedDatabase {
    /// In their order.
    pub columns: Vec<ImportedColumn>,
    /// In their order.
    pub views: Vec<ImportedView>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ImportedColumn {
    /// The tags of the workspace, which the views call by this id.
    Tags(PropertyId),
    /// A property that belongs to the database.
    Own(ImportedProperty),
    /// One of the workspace.
    Shared(ImportedProperty),
}

impl ImportedColumn {
    fn property(&self) -> Option<&ImportedProperty> {
        match self {
            Self::Tags(_) => None,
            Self::Own(property) | Self::Shared(property) => Some(property),
        }
    }

    /// What the views call it.
    fn id(&self) -> PropertyId {
        match self {
            Self::Tags(id) => *id,
            Self::Own(property) | Self::Shared(property) => property.id,
        }
    }
}

/// A property as it was where it comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedProperty {
    /// What it is called by in the same import, and what it gets if it is made.
    pub id: PropertyId,
    pub name: PropertyName,
    pub kind: NewPropertyKind,
    /// In their order. None but for a select.
    pub options: Vec<ImportedOption>,
    /// `None` but for a relation.
    pub relates_to: Option<PageId>,
    pub origin: Origin,
}

/// Whose property it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    /// One of the workspace that the export is of.
    Workspace,
    /// One of a database that the export does not have, of which only values are left.
    Elsewhere {
        /// How many properties of the same export are to have its name before it.
        others: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedOption {
    pub name: OptionName,
    /// What it gets if it is made.
    pub color: BlockColor,
}

/// A view. Its setup names the columns by the ids that they have in this import, options and tags by their names, and pages
/// and people by their ids here.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedView {
    /// What it is called from now on. No other one has it.
    pub id: ViewId,
    pub name: ViewName,
    /// Without what is folded.
    pub setup: ViewSetup,
    pub folded: Vec<ImportedGroup>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportedGroup {
    Key(GroupKey),
    Option(OptionName),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportedValue {
    pub of: ValueOf,
    pub cell: ImportedCell,
}

/// The property that a value is of.
#[derive(Debug, Clone, PartialEq)]
pub enum ValueOf {
    /// A property of a database of the same export.
    Column { id: PropertyId, database: PageId },
    /// One of the workspace.
    Shared(ImportedProperty),
}

/// What a page has of one property.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportedCell {
    Text(CellText),
    Url(LinkHref),
    Number(CellNumber),
    Ticked,
    Days(Day, Option<Day>),
    Select(ImportedOption),
    MultiSelect(Vec<ImportedOption>),
    /// Whoever imports it. No file can say who anybody else is here.
    Importer(UserId),
    Pages(Vec<PageId>),
}

impl ImportedCell {
    fn kind(&self) -> PropertyKind {
        match self {
            Self::Text(_) => PropertyKind::Text,
            Self::Url(_) => PropertyKind::Url,
            Self::Number(_) => PropertyKind::Number,
            Self::Ticked => PropertyKind::Checkbox,
            Self::Days(..) => PropertyKind::Date,
            Self::Select(_) => PropertyKind::Select,
            Self::MultiSelect(_) => PropertyKind::MultiSelect,
            Self::Importer(_) => PropertyKind::Person,
            Self::Pages(_) => PropertyKind::Relation,
        }
    }

    fn options(&self) -> &[ImportedOption] {
        match self {
            Self::Select(option) => std::slice::from_ref(option),
            Self::MultiSelect(options) => options,
            Self::Text(_)
            | Self::Url(_)
            | Self::Number(_)
            | Self::Ticked
            | Self::Days(..)
            | Self::Importer(_)
            | Self::Pages(_) => &[],
        }
    }

    fn text_bytes(&self) -> usize {
        match self {
            Self::Text(text) => text.as_str().len(),
            Self::Url(url) => url.as_str().len(),
            Self::Number(_)
            | Self::Ticked
            | Self::Days(..)
            | Self::Select(_)
            | Self::MultiSelect(_)
            | Self::Importer(_)
            | Self::Pages(_) => 0,
        }
    }

    fn person(&self) -> Option<UserId> {
        match self {
            Self::Importer(person) => Some(*person),
            Self::Text(_)
            | Self::Url(_)
            | Self::Number(_)
            | Self::Ticked
            | Self::Days(..)
            | Self::Select(_)
            | Self::MultiSelect(_)
            | Self::Pages(_) => None,
        }
    }

    fn pages(&self) -> &[PageId] {
        match self {
            Self::Pages(pages) => pages,
            Self::Text(_)
            | Self::Url(_)
            | Self::Number(_)
            | Self::Ticked
            | Self::Days(..)
            | Self::Select(_)
            | Self::MultiSelect(_)
            | Self::Importer(_) => &[],
        }
    }
}

impl ImportedProperties {
    /// How many rows it becomes, about, and how many bytes it takes in memory.
    #[must_use]
    pub fn weight(&self) -> (usize, usize) {
        let mut rows = self.values.len();
        let mut bytes = size_of_val(&*self.values);
        let of = self.values.iter().filter_map(|value| match &value.of {
            ValueOf::Shared(property) => Some(property),
            ValueOf::Column { .. } => None,
        });
        let database = self.database.iter();
        let columns = database.clone().flat_map(|it| &it.columns);
        let columns = columns.filter_map(ImportedColumn::property);
        for property in of.chain(columns) {
            rows += 1 + property.options.len();
            bytes += size_of::<ImportedProperty>() + size_of_val(&*property.options);
            bytes += property
                .options
                .iter()
                .map(|it| it.name.as_str().len())
                .sum::<usize>();
        }
        for value in &self.values {
            rows += value.cell.pages().len() + value.cell.options().len();
            bytes += size_of_val(value.cell.pages()) + size_of_val(value.cell.options());
            bytes += value.cell.text_bytes();
        }
        for view in database.flat_map(|it| &it.views) {
            // Each part of it is a text or two.
            let parts = view.setup.tests() + view.setup.hidden.len() + view.setup.widths.len();
            let parts = parts + view.setup.column_order.len() + view.folded.len();
            rows += 1;
            bytes += size_of::<ImportedView>() + parts * size_of::<zettel_api::RowTest>();
        }
        (rows, bytes)
    }
}

/// What gets lost or becomes something else, by the notes that it is about.
#[derive(Debug, Default)]
pub(super) struct Told(HashMap<ItemOrdinal, BTreeMap<ImportWarning, u32>>);

impl Told {
    fn tell(&mut self, note: ItemOrdinal, warning: ImportWarning, times: usize) {
        if times == 0 {
            return;
        }
        let of_note = self.0.entry(note).or_default();
        let count = of_note.entry(warning).or_default();
        *count = count.saturating_add(u32::try_from(times).unwrap_or(u32::MAX));
    }

    /// Adds it to what is known of a note.
    pub(super) fn add_to(&self, note: ItemOrdinal, known: &mut Vec<WarningCount>) {
        for (warning, count) in self.0.get(&note).into_iter().flatten() {
            match known.iter_mut().find(|it| it.warning == *warning) {
                Some(there) => there.count = there.count.saturating_add(*count),
                None => known.push(WarningCount {
                    warning: *warning,
                    count: *count,
                }),
            }
        }
        known.sort_by_key(|it| it.warning);
    }
}

/// What became of a property.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Settled {
    There {
        id: PropertyId,
        kind: PropertyKind,
        /// Whether it was made for this import a moment ago.
        is_new: bool,
    },
    /// There is none, and this says why.
    Lost(ImportWarning),
}

/// A property without a word about why: there was no room for it, or it cannot be read.
const LEFT_OUT: Settled = Settled::Lost(ImportWarning::PropertiesLeftOut);

/// What the properties of an import have become, by the ids that they have in it.
type SettledProperties = HashMap<PropertyId, Settled>;

/// What is to be stored of the values, with the properties of this workspace.
fn pending(
    notes: &[(ItemOrdinal, PageId, &ImportedProperties)],
    shared: &SettledProperties,
    told: &mut Told,
) -> Vec<Pending> {
    let values = notes
        .iter()
        .flat_map(|(note, page, has)| has.values.iter().map(move |value| (*note, *page, value)));
    let mut pending = Vec::new();
    for (note, page, value) in values {
        let (property, home) = match &value.of {
            ValueOf::Column { id, database } => (*id, Some(*database)),
            ValueOf::Shared(property) => match shared.get(&property.id).unwrap_or(&LEFT_OUT) {
                Settled::There { id, .. } => (*id, None),
                Settled::Lost(why) => {
                    told.tell(note, *why, 1);
                    continue;
                }
            },
        };
        pending.push(Pending {
            note,
            page,
            property,
            home,
            cell: value.cell.clone(),
        });
    }
    pending
}

/// Tells whoever has something open that shows one of these properties: each has an option more, which they can read nowhere else.
async fn new_options(
    (conn, workspace): (&mut PgConnection, WorkspaceId),
    properties: &BTreeSet<PropertyId>,
    known: KnownTo,
) -> Result<WorkspaceSignal, DbError> {
    let (mut lists, mut databases) = (BTreeSet::new(), BTreeMap::new());
    for property in properties {
        lists.extend(lists_showing(&mut *conn, workspace, *property).await?);
        databases.extend(databases_showing(&mut *conn, workspace, *property).await?);
    }
    Ok(WorkspaceSignal::PropertiesChanged {
        known,
        lists: lists.into_iter().collect(),
        databases: databases.into_iter().collect(),
    })
}

/// Gives new pages what the import has of properties. The pages are there, and so are those that they are in. Says what waits
/// for something that is still to come, by the note.
pub(super) async fn put_properties(
    tx: &mut WorkspaceTx,
    job: &ImportJob,
    notes: &[(ItemOrdinal, PageId, &ImportedProperties)],
    told: &mut Told,
) -> Result<HashMap<ItemOrdinal, Vec<Waiting>>, DbError> {
    let databases = notes.iter().filter_map(|(note, page, has)| {
        let database = has.database.as_ref()?;
        Some((*note, *page, database))
    });
    let databases: Vec<_> = databases.collect();
    let shared = notes.iter().flat_map(|(_, _, has)| {
        let columns = has.database.iter().flat_map(|it| &it.columns);
        let columns = columns.filter_map(|column| match column {
            ImportedColumn::Shared(property) => Some(property),
            ImportedColumn::Tags(_) | ImportedColumn::Own(_) => None,
        });
        columns.chain(has.values.iter().filter_map(|value| match &value.of {
            ValueOf::Shared(property) => Some(property),
            ValueOf::Column { .. } => None,
        }))
    });
    let shared = shared::settle(tx, shared.collect()).await?;
    let mut added = databases::make(tx, &databases, &shared, told).await?;
    let mut waiting = databases::point_relations(tx, notes, &shared, told).await?;
    let pending = pending(notes, &shared, told);
    let workspace = tx.scope().workspace_id();
    let mut open = values::made_by(tx.conn(), job, &pending).await?;
    values::may_edit(tx, &pending, &mut open).await?;
    let stored = put_values((tx.conn(), workspace), (pending, &open), told).await?;
    waiting.extend(stored.waiting);
    added.extend(stored.added);
    let is_new = |it: &Settled| matches!(it, Settled::There { is_new: true, .. });
    if shared.values().any(is_new) || !added.is_empty() {
        let signal = new_options((tx.conn(), workspace), &added, KnownTo::Members).await?;
        tx.signal(signal);
    }
    let mut by_note: HashMap<ItemOrdinal, Vec<Waiting>> = HashMap::new();
    for (note, one) in waiting {
        by_note.entry(note).or_default().push(one);
    }
    Ok(by_note)
}
