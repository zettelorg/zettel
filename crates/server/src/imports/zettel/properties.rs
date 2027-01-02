//! What a page has of properties, and what a database is made of, as they are in another workspace.
//!
//! No id of the file gets out of here. A column gets a new one that is made of that of its database here and of its own in the
//! file, and a property of the workspace one that is made of the import: so every page of the export calls it by the same
//! id, whichever comes first, and the database finds out which property of the workspace it is by its name (`zettel_db::imports`).
//! Options and tags are called by their names.
//!
//! **What there can be no more of is cut before anything is made of it**, and counted: a short file can name many things often.
//!
//! **People stay out.** A name in a file does not say who that is here, and an id that somebody wrote into one could be that of
//! anybody. Only whoever imports it may be named by the file, as with what was said about a page.

use std::collections::{HashMap, HashSet};

use sha2::{Digest as _, Sha256};
use uuid::Uuid;
use zettel_api::{
    Database, GroupKey, IdText, ImportWarning as W, MAX_FILTERS, NewPropertyKind, OptionName,
    PageId, PageProperty, Property, PropertyHome, PropertyId, PropertyKind, PropertyRef,
    PropertyValue, RowField, RowGroup, RowTest, SaidValue, TagId, UserId, View, ViewId, ViewSetup,
};
use zettel_db::imports::{
    ImportedCell, ImportedColumn, ImportedDatabase, ImportedGroup, ImportedOption,
    ImportedProperties, ImportedProperty, ImportedValue, ImportedView, MOST_OPTIONS, Origin,
    ValueOf,
};
use zettel_import::{DatabasePieces, Foreign, Pieces};

use super::rewrite::{Rewrite, Where, view_here};

/// A name for something in the file that nothing else has: the same whenever the same thing is asked for.
fn made_of(ours: Uuid, theirs: Foreign<PropertyId>) -> PropertyId {
    let digest = Sha256::new()
        .chain_update(ours)
        .chain_update(theirs.to_translate().0)
        .finalize();
    let mut bytes = [0; 16];
    bytes
        .iter_mut()
        .zip(digest)
        .for_each(|(to, from)| *to = from);
    PropertyId(uuid::Builder::from_custom_bytes(bytes).into_uuid())
}

/// `None` for the tags, which nobody makes.
fn kind_to_make(kind: PropertyKind) -> Option<NewPropertyKind> {
    Some(match kind {
        PropertyKind::Text => NewPropertyKind::Text,
        PropertyKind::Number => NewPropertyKind::Number,
        PropertyKind::Checkbox => NewPropertyKind::Checkbox,
        PropertyKind::Date => NewPropertyKind::Date,
        PropertyKind::Select => NewPropertyKind::Select,
        PropertyKind::MultiSelect => NewPropertyKind::MultiSelect,
        PropertyKind::Person => NewPropertyKind::Person,
        PropertyKind::Relation => NewPropertyKind::Relation,
        PropertyKind::Url => NewPropertyKind::Url,
        PropertyKind::Tags => return None,
    })
}

fn option(option: zettel_api::PropertyOption) -> ImportedOption {
    ImportedOption {
        name: option.name,
        color: option.color,
    }
}

/// A column of the database that is written.
struct Column {
    /// What it is called now.
    called: PropertyId,
    kind: PropertyKind,
    /// What its options are called, by their ids in the file.
    options: HashMap<Uuid, OptionName>,
}

/// By their ids in the file.
type Columns = HashMap<PropertyId, Column>;

fn column<'c>(columns: &'c Columns, named: &PropertyRef) -> Option<&'c Column> {
    columns.get(&named.id()?)
}

impl<R> Rewrite<'_, R> {
    /// All that a page has of properties. `page` is the new one.
    pub(super) fn properties(
        &mut self,
        page: Option<PageId>,
        pieces: &mut Pieces,
    ) -> ImportedProperties {
        let none = Foreign::new(Vec::new());
        let properties = std::mem::replace(&mut pieces.properties, none).to_translate();
        self.tally
            .add(W::PropertiesLeftOut, pieces.properties_left_out);
        let mut values = Vec::with_capacity(properties.len());
        for property in properties {
            values.extend(self.value(property));
        }
        let database = page.zip(pieces.database.take());
        let database = database.map(|(page, database)| self.database(page, database));
        ImportedProperties { database, values }
    }

    /// The database of the export that a property belongs to, as it is called here.
    fn home(&self, property: PropertyId) -> Option<PageId> {
        self.find_page(self.export().home_of(Foreign::new(property))?)
    }

    fn id_in_the_workspace(&self, property: PropertyId) -> PropertyId {
        made_of(self.beside.import.0, Foreign::new(property))
    }

    /// What a property is, for whoever has to make it. `None` for the tags.
    fn property(&self, id: PropertyId, said: &Property) -> Option<ImportedProperty> {
        let kind = kind_to_make(said.kind)?;
        let options = match kind {
            NewPropertyKind::Select | NewPropertyKind::MultiSelect => said.options.clone(),
            NewPropertyKind::Text
            | NewPropertyKind::Number
            | NewPropertyKind::Checkbox
            | NewPropertyKind::Date
            | NewPropertyKind::Person
            | NewPropertyKind::Relation
            | NewPropertyKind::Url => None,
        };
        let relates_to = said
            .relates_to
            .filter(|_| kind == NewPropertyKind::Relation);
        Some(ImportedProperty {
            id,
            name: said.name.clone(),
            kind,
            options: options.into_iter().flatten().map(option).collect(),
            relates_to: relates_to.and_then(|page| self.find_page(Foreign::new(page))),
            origin: match self.export().stray(Foreign::new(said.id)) {
                Some(others) => Origin::Elsewhere { others },
                None => Origin::Workspace,
            },
        })
    }

    /// Shortens a list to what there can be of it, before anything is made of the rest, and counts that.
    fn cut<T>(&mut self, list: &mut Vec<T>, most: usize, word: W) {
        self.tally.add(word, list.len().saturating_sub(most));
        list.truncate(most);
    }

    fn value(&mut self, said: PageProperty) -> Option<ImportedValue> {
        let PageProperty {
            id,
            name,
            kind,
            options,
            relates_to,
            home,
            database_id,
            value,
        } = said;
        let value = value?;
        let cell = self.cell(kind, value)?;
        let property = Property {
            id,
            name,
            kind,
            options,
            relates_to,
            home,
            database_id,
        };
        let of = match self.home(id) {
            Some(database) => ValueOf::Column {
                id: made_of(database.0, Foreign::new(id)),
                database,
            },
            None => {
                let called = self.id_in_the_workspace(id);
                let property = self.property(called, &property)?;
                if matches!(property.origin, Origin::Elsewhere { .. }) {
                    self.tally.once(W::PropertyWithoutDatabase);
                }
                ValueOf::Shared(property)
            }
        };
        Some(ImportedValue { of, cell })
    }

    /// A value with the names that everything in it has here. `None` if nothing of it is left, or if it is about tags, which
    /// come along by another way.
    fn cell(&mut self, kind: PropertyKind, value: PropertyValue) -> Option<ImportedCell> {
        let most = SaidValue::MAX_IN_A_CELL;
        Some(match (kind, value) {
            (PropertyKind::Text, PropertyValue::Text { text }) => ImportedCell::Text(text),
            (PropertyKind::Url, PropertyValue::Url { url }) => {
                ImportedCell::Url(self.address(&url, (Where::BesideThePage, ""))?)
            }
            (PropertyKind::Number, PropertyValue::Number { number }) => {
                ImportedCell::Number(number)
            }
            (PropertyKind::Checkbox, PropertyValue::Checkbox { ticked }) => {
                return ticked.then_some(ImportedCell::Ticked);
            }
            (PropertyKind::Date, PropertyValue::Date { day, last_day })
                if last_day.is_none_or(|last| last >= day) =>
            {
                ImportedCell::Days(day, last_day.filter(|last| *last > day))
            }
            (PropertyKind::Select, PropertyValue::Select { option: one }) => {
                ImportedCell::Select(option(one))
            }
            (PropertyKind::MultiSelect, PropertyValue::MultiSelect { options }) => {
                let too_many = options.len().saturating_sub(most);
                self.tally.add(W::PropertiesLeftOut, too_many);
                let options: Vec<_> = options.into_iter().take(most).map(option).collect();
                return (!options.is_empty()).then_some(ImportedCell::MultiSelect(options));
            }
            (PropertyKind::Tags, PropertyValue::Tags { .. }) => return None,
            (PropertyKind::Person, PropertyValue::Person { people }) => {
                let people = people.iter().map(|person| person.user_id);
                return self.importer_among(people).map(ImportedCell::Importer);
            }
            (PropertyKind::Relation, PropertyValue::Relation { pages, has_hidden }) => {
                let count = pages.len();
                let pages = pages.into_iter().map(|page| Foreign::new(page.id));
                let mut pages: Vec<_> = pages.filter_map(|page| self.find_page(page)).collect();
                self.tally.add(
                    W::RelationsLeftOut,
                    count - pages.len() + usize::from(has_hidden),
                );
                self.tally
                    .add(W::PropertiesLeftOut, pages.len().saturating_sub(most));
                pages.truncate(most);
                return (!pages.is_empty()).then_some(ImportedCell::Pages(pages));
            }
            // A value of another kind than its property, or days that end before they begin.
            _ => {
                self.tally.once(W::PropertiesLeftOut);
                return None;
            }
        })
    }

    /// Whoever imports it, if the file says that they are one of these. The others are told of.
    fn importer_among(&mut self, people: impl Iterator<Item = UserId>) -> Option<UserId> {
        let (mut found, mut others) = (None, 0);
        for person in people {
            match self.is_importer(person) {
                true => found = self.beside.importer,
                false => others += 1,
            }
        }
        self.tally.add(W::PeopleInValuesLeftOut, others);
        found
    }

    fn database(&mut self, page: PageId, database: Foreign<DatabasePieces>) -> ImportedDatabase {
        let DatabasePieces {
            columns: said,
            mut views,
            left_out,
        } = database.to_translate();
        self.tally.add(W::PropertiesLeftOut, left_out);
        let mut columns = Columns::new();
        let mut order = Vec::with_capacity(said.len());
        for mut property in said {
            if let Some(options) = &mut property.options {
                self.cut(options, MOST_OPTIONS, W::PropertiesLeftOut);
            }
            let (id, is_own) = match property.home {
                PropertyHome::Database => (made_of(page.0, Foreign::new(property.id)), true),
                // Whoever made the export may not have been told that it is one of the workspace.
                PropertyHome::Workspace | PropertyHome::NotTold => {
                    (self.id_in_the_workspace(property.id), false)
                }
            };
            let column = match self.property(id, &property) {
                None => ImportedColumn::Tags(id),
                Some(property) if is_own => ImportedColumn::Own(property),
                Some(property) => ImportedColumn::Shared(property),
            };
            let relates_to = column_property(&column).and_then(|it| it.relates_to);
            let is_lost = property.relates_to.is_some() && relates_to.is_none();
            self.tally.add(W::RelationsLeftOut, usize::from(is_lost));
            order.push(column);
            let options = property.options.into_iter().flatten();
            let column = Column {
                called: id,
                kind: property.kind,
                options: options.map(|it| (it.id.0, it.name)).collect(),
            };
            columns.insert(property.id, column);
        }
        self.cut(&mut views, Database::MAX_VIEWS, W::PropertiesLeftOut);
        let mut named = HashSet::new();
        let views = views
            .into_iter()
            .map(|view| {
                // A file can say of two views that they are the same one. A text means the first.
                let theirs = Some(view.id).filter(|id| named.insert(*id));
                let id = theirs.map_or_else(ViewId::generate, |theirs| {
                    view_here(page, Foreign::new(theirs))
                });
                self.view(&columns, (id, view))
            })
            .collect();
        ImportedDatabase {
            columns: order,
            views,
        }
    }

    fn view(&mut self, columns: &Columns, (id, view): (ViewId, View)) -> ImportedView {
        let View {
            // It has another one here.
            id: _,
            version: _,
            // What was missing where it comes from is missing here as well.
            missing: _,
            name,
            layout,
            group_by,
            date_property,
            fits,
            mut filters,
            mut filter_groups,
            mut sorts,
            mut column_order,
            mut hidden,
            mut widths,
            mut folded,
            in_part,
        } = view;
        let word = W::ViewPartsLeftOut;
        self.cut(&mut filters, MAX_FILTERS, word);
        let mut room = MAX_FILTERS - filters.len();
        for group in &mut filter_groups {
            self.cut(&mut group.filters, room, word);
            room -= group.filters.len();
        }
        filter_groups.retain(|group| !group.filters.is_empty());
        self.cut(&mut sorts, ViewSetup::MAX_SORTS, word);
        self.cut(&mut column_order, ViewSetup::MAX_COLUMNS, word);
        self.cut(&mut hidden, ViewSetup::MAX_COLUMNS, word);
        // And the title.
        self.cut(&mut widths, ViewSetup::MAX_COLUMNS + 1, word);
        self.cut(&mut folded, ViewSetup::MAX_COLUMNS, word);
        let by = group_by.and_then(|id| columns.get(&id));
        let mut groups = Vec::with_capacity(folded.len());
        for key in folded {
            groups.extend(self.group(by, key));
        }
        let mut called = |id: PropertyId| match columns.get(&id) {
            Some(column) => Some(column.called),
            None => {
                self.tally.once(W::ViewPartsLeftOut);
                None
            }
        };
        let mut setup = ViewSetup {
            layout,
            group_by: group_by.and_then(&mut called),
            date_property: date_property.and_then(&mut called),
            fits,
            filters,
            filter_groups,
            sorts,
            column_order,
            hidden,
            widths,
            folded: Vec::new(),
        };
        let mut name_of = |named: &mut PropertyRef| match named.id().and_then(&mut called) {
            Some(id) => {
                *named = id.into();
                true
            }
            None => false,
        };
        let mut subject = |named: &mut Option<PropertyRef>| named.as_mut().is_none_or(&mut name_of);
        setup.sorts.retain_mut(|sort| subject(&mut sort.property));
        setup.widths.retain_mut(|one| subject(&mut one.property));
        setup.column_order.retain_mut(&mut name_of);
        setup.hidden.retain_mut(&mut name_of);
        // It names something that whoever made the export could not see, and does not say what.
        self.tally.add(W::ViewPartsLeftOut, usize::from(in_part));
        setup.filters.retain_mut(|test| self.test(columns, test));
        for group in &mut setup.filter_groups {
            group.filters.retain_mut(|test| self.test(columns, test));
        }
        ImportedView {
            id,
            name,
            setup,
            folded: groups,
        }
    }

    fn group(&mut self, by: Option<&Column>, key: GroupKey) -> Option<ImportedGroup> {
        let RowGroup::Thing(id) = key.group() else {
            return Some(ImportedGroup::Key(key));
        };
        let found = by.and_then(|column| match column.kind {
            PropertyKind::Person => {
                let person = self
                    .beside
                    .importer
                    .filter(|_| self.is_importer(UserId(id)));
                person.map(|person| ImportedGroup::Key(RowGroup::Thing(person.0).into()))
            }
            PropertyKind::Select => Some(ImportedGroup::Option(column.options.get(&id)?.clone())),
            PropertyKind::Text
            | PropertyKind::Number
            | PropertyKind::Checkbox
            | PropertyKind::Date
            | PropertyKind::MultiSelect
            | PropertyKind::Tags
            | PropertyKind::Relation
            | PropertyKind::Url => None,
        });
        if found.is_none() {
            self.tally.once(W::ViewPartsLeftOut);
        }
        found
    }

    /// Writes a test anew. Whether it stays.
    fn test(&mut self, columns: &Columns, test: &mut RowTest) -> bool {
        let stays = match (&mut test.property, test.field) {
            (Some(named), None) => match column(columns, named) {
                Some(column) => {
                    *named = column.called.into();
                    self.words(column, &mut test.value)
                }
                None => false,
            },
            (None, Some(RowField::CreatedBy)) => self.people_in(&mut test.value),
            (None, Some(RowField::Title | RowField::CreatedAt | RowField::UpdatedAt)) => true,
            (Some(_), Some(_)) | (None, None) => false,
        };
        if !stays {
            self.tally.once(W::ViewPartsLeftOut);
        }
        stays
    }

    /// What a test compares with, by the names that it has here. `false` if some of it is not here.
    fn words(&mut self, column: &Column, value: &mut Option<SaidValue>) -> bool {
        match column.kind {
            PropertyKind::Select | PropertyKind::MultiSelect => each_word(value, |word| {
                let option = column.options.get(&IdText::Id.read(word)?)?;
                Some(option.as_str().to_owned())
            }),
            PropertyKind::Tags => each_word(value, |word| {
                let tag = Foreign::new(TagId(IdText::Id.read(word)?));
                Some(self.export().tag(tag)?.as_str().to_owned())
            }),
            PropertyKind::Person => self.people_in(value),
            PropertyKind::Relation => {
                let mut lost = 0;
                let stays = each_word(value, |word| {
                    let page = PageId(IdText::IdOrAddress.read(word.trim())?);
                    let found = self.find_page(Foreign::new(page));
                    lost += usize::from(found.is_none());
                    Some(found?.0.to_string())
                });
                self.tally.add(W::RelationsLeftOut, lost);
                stays
            }
            PropertyKind::Text
            | PropertyKind::Number
            | PropertyKind::Checkbox
            | PropertyKind::Date
            | PropertyKind::Url => true,
        }
    }

    fn people_in(&mut self, value: &mut Option<SaidValue>) -> bool {
        let mut lost = 0;
        let importer = self.beside.importer;
        let stays = each_word(value, |word| {
            // It is whoever looks at the view.
            if word.trim().eq_ignore_ascii_case("me") {
                return Some("me".to_owned());
            }
            let is_importer = IdText::Id
                .read(word)
                .is_some_and(|id| self.is_importer(UserId(id)));
            lost += usize::from(!is_importer);
            Some(importer.filter(|_| is_importer)?.0.to_string())
        });
        self.tally.add(W::PeopleInValuesLeftOut, lost);
        stays
    }
}

fn column_property(column: &ImportedColumn) -> Option<&ImportedProperty> {
    match column {
        ImportedColumn::Tags(_) => None,
        ImportedColumn::Own(property) | ImportedColumn::Shared(property) => Some(property),
    }
}

/// Puts other words in the place of these. `false` if there is none for one of them: without it the test would ask for something
/// else, and show rows that it hid, or hide what it showed. Whatever is missing is asked for all the same, so that all of it is
/// counted.
fn each_word(
    value: &mut Option<SaidValue>,
    mut translate: impl FnMut(&str) -> Option<String>,
) -> bool {
    match value {
        Some(SaidValue::Text(word)) if !word.trim().is_empty() => match translate(word) {
            Some(new) => {
                *word = new;
                true
            }
            None => false,
        },
        Some(SaidValue::List(words)) if !words.is_empty() => {
            let count = words.len();
            *words = words.iter().filter_map(|word| translate(word)).collect();
            words.len() == count
        }
        // Whether the rest goes with its comparison is asked when it is stored.
        Some(_) | None => true,
    }
}
