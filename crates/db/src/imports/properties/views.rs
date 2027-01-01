//! The views of an imported database, with the ids that everything in them has here.

use std::collections::{BTreeSet, HashMap};

use zettel_api::{
    BlockColor, ColumnWidth, FilterGroup, GroupKey, ImportWarning, ItemOrdinal, MAX_FILTERS,
    OptionId, PageId, PropertyId, PropertyKind, PropertyRef, RowField, RowGroup, RowSort, RowTest,
    SaidValue, TagName, ViewId, ViewSetup,
};

use super::options::{Placed, Selects};
use super::{ImportedGroup, ImportedOption, ImportedProperty, ImportedView, Told};
use crate::DbError;
use crate::databases::{FIRST_VIEW, Subject, goes_together, insert_view};
use crate::tags::{NamesOfTags, TagsBefore, color_of};
use crate::tree::position::sequence;
use crate::write::WorkspaceTx;

/// What the columns of a database are here, by what its views call them.
#[derive(Debug, Default)]
pub(super) struct Columns {
    by_call: HashMap<PropertyId, (PropertyId, PropertyKind)>,
    colors: HashMap<(PropertyId, String), BlockColor>,
}

impl Columns {
    pub(super) fn has(&self, called: PropertyId) -> bool {
        self.by_call.contains_key(&called)
    }

    /// `said` is what the export says of it, if that is anything.
    pub(super) fn add(
        &mut self,
        called: PropertyId,
        is: (PropertyId, PropertyKind),
        said: Option<&ImportedProperty>,
    ) {
        self.by_call.insert(called, is);
        for option in said.iter().flat_map(|property| &property.options) {
            let name = option.name.as_str().to_owned();
            self.colors.insert((is.0, name), option.color);
        }
    }

    /// The option of a column that a view names, with the colour that it had.
    fn option(&self, property: PropertyId, name: &str) -> Option<ImportedOption> {
        let color = self.colors.get(&(property, name.to_owned())).copied();
        option(name, color)
    }

    fn find(&self, called: Option<PropertyId>) -> Option<(PropertyId, PropertyKind)> {
        self.by_call.get(&called?).copied()
    }

    fn named(&self, column: &PropertyRef) -> Option<(PropertyId, PropertyKind)> {
        self.find(column.id())
    }
}

/// A database with its page, its views, and what its columns are.
pub(super) type Database<'a> = (ItemOrdinal, PageId, &'a [ImportedView], Columns);

fn is_select(kind: PropertyKind) -> bool {
    matches!(kind, PropertyKind::Select | PropertyKind::MultiSelect)
}

fn tests(setup: &ViewSetup) -> impl Iterator<Item = &RowTest> {
    let inside = setup.filter_groups.iter().flat_map(|group| &group.filters);
    setup.filters.iter().chain(inside)
}

fn option(name: &str, color: Option<BlockColor>) -> Option<ImportedOption> {
    Some(ImportedOption {
        name: name.to_owned().try_into().ok()?,
        color: color.unwrap_or_else(|| color_of(name)),
    })
}

/// The words of the tests that name something of this kind.
fn words<'a>(
    databases: &'a [Database<'_>],
    is_wanted: fn(PropertyKind) -> bool,
) -> impl Iterator<Item = &'a String> {
    databases.iter().flat_map(move |(_, _, views, columns)| {
        let tests = views.iter().flat_map(|view| tests(&view.setup));
        let tests = tests.filter(move |test| {
            let column = test.property.as_ref().and_then(|it| columns.named(it));
            column.is_some_and(|(_, kind)| is_wanted(kind))
        });
        tests.flat_map(|test| {
            test.value
                .iter()
                .flat_map(|value| value.listed().unwrap_or(&[]))
        })
    })
}

/// Writes one view with the ids of this workspace.
struct Writing<'a> {
    columns: &'a Columns,
    options: &'a mut Selects,
    tags: &'a HashMap<String, zettel_api::TagId>,
    /// How much of the view names nothing here.
    lost: usize,
    added: usize,
}

impl Writing<'_> {
    fn column(&mut self, column: Option<PropertyId>) -> Option<PropertyId> {
        let found = self.columns.find(column);
        self.lost += usize::from(column.is_some() && found.is_none());
        found.map(|(id, _)| id)
    }

    fn all_columns(&mut self, columns: &[PropertyRef]) -> Vec<PropertyRef> {
        let mut found: Vec<PropertyRef> = Vec::with_capacity(columns.len());
        for column in columns {
            found.extend(self.column(column.id()).map(PropertyRef::from));
        }
        found.truncate(ViewSetup::MAX_COLUMNS);
        found
    }

    fn option(
        &mut self,
        property: PropertyId,
        option: &ImportedOption,
    ) -> Result<Option<OptionId>, DbError> {
        let placed = self.options.find_or_add(property, option)?;
        self.added += usize::from(matches!(placed, Placed::Added(_)));
        Ok(placed.id())
    }

    /// The subject of a test, a sort or a width. `None` if it is not here.
    fn subject(
        &mut self,
        property: Option<&PropertyRef>,
        field: Option<RowField>,
    ) -> Option<Subject> {
        let subject = match (property, field) {
            (Some(property), None) => {
                let found = self.columns.named(property);
                found.map(|(id, kind)| Subject::Property(id, kind))
            }
            (None, Some(field)) => Some(Subject::Field(field)),
            (Some(_), Some(_)) | (None, None) => None,
        };
        self.lost += usize::from(subject.is_none());
        subject
    }

    /// What a test names, as it is called here.
    fn word(&mut self, subject: Subject, word: &str) -> Result<Option<String>, DbError> {
        let Subject::Property(property, kind) = subject else {
            return Ok(Some(word.to_owned()));
        };
        Ok(match kind {
            PropertyKind::Select | PropertyKind::MultiSelect => {
                match self.columns.option(property, word) {
                    Some(option) => self.option(property, &option)?.map(|id| id.0.to_string()),
                    None => None,
                }
            }
            PropertyKind::Tags => self.tags.get(word).map(|tag| tag.0.to_string()),
            // These have the ids of this server already.
            PropertyKind::Person
            | PropertyKind::Relation
            | PropertyKind::Text
            | PropertyKind::Number
            | PropertyKind::Checkbox
            | PropertyKind::Date
            | PropertyKind::Url => Some(word.to_owned()),
        })
    }

    fn test(&mut self, test: &RowTest) -> Result<Option<RowTest>, DbError> {
        let Some(subject) = self.subject(test.property.as_ref(), test.field) else {
            return Ok(None);
        };
        let value = match &test.value {
            Some(SaidValue::Text(word)) if !word.trim().is_empty() => {
                self.word(subject, word)?.map(SaidValue::Text)
            }
            Some(SaidValue::List(words)) if !words.is_empty() => {
                let mut found = Vec::with_capacity(words.len());
                for word in words {
                    found.extend(self.word(subject, word)?);
                }
                // Without one of them it would ask for something else, and show rows that it hid.
                (found.len() == words.len()).then_some(SaidValue::List(found))
            }
            other => other.clone(),
        };
        let (property, field) = subject.said();
        let test = RowTest {
            property,
            field,
            is: test.is,
            value,
        };
        // Of what is stored, nobody hears that it is wrong.
        let is_right = goes_together(subject, &test);
        self.lost += usize::from(!is_right);
        Ok(is_right.then_some(test))
    }

    fn tests(&mut self, tests: &[RowTest]) -> Result<Vec<RowTest>, DbError> {
        let mut found = Vec::with_capacity(tests.len());
        for test in tests {
            found.extend(self.test(test)?);
        }
        Ok(found)
    }

    fn sorts(&mut self, sorts: &[RowSort]) -> Vec<RowSort> {
        let mut found = Vec::with_capacity(sorts.len());
        for sort in sorts {
            if let Some(subject) = self.subject(sort.property.as_ref(), sort.field) {
                let (property, field) = subject.said();
                found.push(RowSort {
                    property,
                    field,
                    direction: sort.direction,
                });
            }
        }
        self.lost += found.len().saturating_sub(ViewSetup::MAX_SORTS);
        found.truncate(ViewSetup::MAX_SORTS);
        found
    }

    fn widths(&mut self, widths: &[ColumnWidth]) -> Vec<ColumnWidth> {
        let mut found = Vec::with_capacity(widths.len());
        for one in widths {
            if let Some(subject) = self.subject(one.property.as_ref(), one.field) {
                let (property, field) = subject.said();
                found.push(ColumnWidth {
                    property,
                    field,
                    width: one.width,
                });
            }
        }
        // And the title.
        found.truncate(ViewSetup::MAX_COLUMNS + 1);
        found
    }

    fn folded(
        &mut self,
        group_by: Option<PropertyId>,
        groups: &[ImportedGroup],
    ) -> Result<Vec<GroupKey>, DbError> {
        let by = self.columns.find(group_by);
        let mut found = Vec::with_capacity(groups.len());
        for group in groups {
            match (group, by) {
                (ImportedGroup::Key(key), _) => found.push(*key),
                (ImportedGroup::Option(name), Some((property, PropertyKind::Select))) => {
                    let Some(option) = self.columns.option(property, name.as_str()) else {
                        continue;
                    };
                    let id = self.option(property, &option)?;
                    found.extend(id.map(|id| GroupKey::from(RowGroup::Thing(id.0))));
                }
                // By nothing: there is no such group.
                (ImportedGroup::Option(_), _) => {}
            }
        }
        found.truncate(ViewSetup::MAX_COLUMNS);
        Ok(found)
    }

    fn setup(&mut self, view: &ImportedView) -> Result<ViewSetup, DbError> {
        let ViewSetup {
            layout,
            group_by,
            date_property,
            fits,
            filters,
            filter_groups,
            sorts,
            column_order,
            hidden,
            widths,
            // It is beside the setup.
            folded: _,
        } = &view.setup;
        let mut filters = self.tests(filters)?;
        self.lost += filters.len().saturating_sub(MAX_FILTERS);
        filters.truncate(MAX_FILTERS);
        let mut groups = Vec::with_capacity(filter_groups.len());
        let mut room = MAX_FILTERS - filters.len();
        for group in filter_groups {
            let mut filters = self.tests(&group.filters)?;
            self.lost += filters.len().saturating_sub(room);
            filters.truncate(room);
            room -= filters.len();
            // Without a test it asks for nothing.
            if !filters.is_empty() {
                groups.push(FilterGroup {
                    fits: group.fits,
                    filters,
                });
            }
        }
        Ok(ViewSetup {
            layout: *layout,
            folded: self.folded(*group_by, &view.folded)?,
            group_by: self.column(*group_by),
            date_property: self.column(*date_property),
            fits: *fits,
            filters,
            filter_groups: groups,
            sorts: self.sorts(sorts),
            column_order: self.all_columns(column_order),
            hidden: self.all_columns(hidden),
            widths: self.widths(widths),
        })
    }
}

/// The tags that the views name, by their names. One that the workspace does not have is not made for it: which tags come along
/// is for whoever imports to choose.
async fn tags_in(
    tx: &mut WorkspaceTx,
    databases: &[Database<'_>],
) -> Result<HashMap<String, zettel_api::TagId>, DbError> {
    let names = words(databases, |kind| kind == PropertyKind::Tags);
    let names = names.filter_map(|name| TagName::try_from(name.clone()).ok());
    let names: Vec<TagName> = names.collect();
    if names.is_empty() {
        return Ok(HashMap::new());
    }
    let known = NamesOfTags::new(tx, TagsBefore::NotAsked).await?;
    let mut found = HashMap::new();
    for name in names {
        let meant = known.meant_by(std::slice::from_ref(&name));
        if let Some(tag) = meant.first() {
            found.insert(name.as_str().to_owned(), tag.id);
        }
    }
    Ok(found)
}

/// Gives databases their views. A database always has one. Says which properties have got an option by that.
pub(super) async fn make_views(
    tx: &mut WorkspaceTx,
    databases: &[Database<'_>],
    told: &mut Told,
) -> Result<BTreeSet<PropertyId>, DbError> {
    let workspace = tx.scope().workspace_id();
    let tags = tags_in(tx, databases).await?;
    let mut named: Vec<ImportedOption> = words(databases, is_select)
        .filter_map(|word| option(word, None))
        .collect();
    let folded = databases.iter().flat_map(|(_, _, views, _)| *views);
    let folded = folded.flat_map(|view| &view.folded);
    named.extend(folded.filter_map(|group| match group {
        ImportedGroup::Option(name) => option(name.as_str(), None),
        ImportedGroup::Key(_) => None,
    }));
    let columns = databases
        .iter()
        .flat_map(|(.., columns)| columns.by_call.values());
    let selects = columns.filter(|(_, kind)| is_select(*kind));
    let selects: Vec<_> = selects.map(|(id, _)| id.0).collect();
    let mut options = Selects::read(
        (tx.conn(), workspace),
        &selects,
        &named.iter().collect::<Vec<_>>(),
    )
    .await?;
    let mut made = Vec::new();
    for (note, page, views, columns) in databases {
        for (view, position) in views.iter().zip(sequence(views.len())?) {
            let mut writing = Writing {
                columns,
                options: &mut options,
                tags: &tags,
                lost: 0,
                added: 0,
            };
            let setup = writing.setup(view)?;
            told.tell(*note, ImportWarning::ViewPartsLeftOut, writing.lost);
            told.tell(*note, ImportWarning::OptionAdded, writing.added);
            made.push((*page, view.name.as_str(), setup, position));
        }
        if views.is_empty() {
            made.extend(
                sequence(1)?
                    .into_iter()
                    .map(|position| (*page, FIRST_VIEW, ViewSetup::default(), position)),
            );
        }
    }
    let added = options.store(tx.conn(), workspace).await?;
    for (page, name, setup, position) in &made {
        let (id, position) = (ViewId::generate(), position.as_str());
        insert_view(tx, *page, (id, name), (setup, position)).await?;
    }
    Ok(added)
}
