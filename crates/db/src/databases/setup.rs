//! What a view shows, or a search for rows, with everything in it found: from what a request says, or from what is stored.
//!
//! A request that names what is not there is refused. What is stored was fine once: whatever of it is gone since is left out,
//! and so is what its reader does not know.

use sqlx::PgConnection;
use sqlx::types::Uuid;
use zettel_api::{
    ApiErrorCode, ColumnWidth, Direction, FilterGroup, GroupKey, MAX_FILTERS, MissingInView,
    Pixels, Property, PropertyId, PropertyKind, PropertyOrNone, PropertyRef, RowField, RowGroup,
    RowSort, RowSubject, RowTest, SaidRows, SaidSetup, ViewLayout, ViewSetup,
};

use super::row_test::{
    Compared, Operand, Subject, Test, Tests, compared, groups_rows, is_sorted_by,
};
use super::things::{KnownThings, Wanted};
use crate::properties::{KnownProperties, fold_names, knows_all};
use crate::public::Visitor;
use crate::{DbError, Named, Refusal, Scope};

pub(super) const fn wrong(message: &'static str) -> Refusal {
    Refusal::new(ApiErrorCode::BadRequest, message)
}

impl Refusal {
    const ONE_SUBJECT: Self = wrong("say what it is about, with one of `property` and `field`");
    const NOT_SORTED_BY: Self = wrong(
        "rows are not sorted by it: it has no order that people agree on. Sort by a text, a number, a date, a checkbox, a \
         select or an address",
    );
    const NOT_GROUPED_BY: Self = wrong(
        "rows are in groups by a `select`, a `person` or a `checkbox`, and this is another kind",
    );
    const NOT_BY_PEOPLE: Self = wrong(
        "you are not told who people are, so there are no groups by them: filter by `me`, `empty` or `filled`",
    )
    .in_field("group_by");
    const NO_DATE: Self = wrong("a calendar shows rows by a `date`, and this is another kind");
    const BOARD_NEEDS_GROUPS: Self =
        wrong("a board needs `group_by`: a select, a person or a checkbox").in_field("group_by");
    const CALENDAR_NEEDS_DATE: Self =
        wrong("a calendar needs `date_property`: a date").in_field("date_property");
    const NO_WIDTH: Self =
        wrong("a view has widths of its columns and, with `field`, of the `title`");
    const TOO_MANY_TESTS: Self =
        wrong("there are at most 50 filters, those in groups counted").in_field("filters");
}

/// A setup with everything in it found.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Resolved {
    pub(crate) layout: ViewLayout,
    pub(crate) group_by: Option<(PropertyId, PropertyKind)>,
    pub(crate) date_property: Option<PropertyId>,
    pub(crate) tests: Tests,
    pub(crate) groups: Vec<Tests>,
    pub(crate) sorts: Vec<(Subject, Direction)>,
    /// The columns that come first.
    pub(crate) column_order: Vec<PropertyId>,
    pub(crate) hidden: Vec<PropertyId>,
    pub(crate) widths: Vec<(Wide, Pixels)>,
    pub(crate) folded: Vec<GroupKey>,
    /// Whether something is left out that its reader does not know.
    pub(crate) in_part: bool,
}

/// What has a width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wide {
    Title,
    Column(PropertyId),
}

impl Resolved {
    /// What its layout cannot do without, and what it has not. Then it is shown as a table.
    pub(crate) fn missing(&self) -> Option<MissingInView> {
        match self.layout {
            ViewLayout::Board if self.group_by.is_none() => Some(MissingInView::GroupBy),
            ViewLayout::Calendar if self.date_property.is_none() => {
                Some(MissingInView::DateProperty)
            }
            ViewLayout::Table | ViewLayout::Board | ViewLayout::Calendar => None,
        }
    }

    /// The columns that it shows, of `all`: those that it names first, then the others in their order, a new one among them.
    pub(crate) fn columns<'c>(&self, all: &'c KnownProperties) -> Vec<&'c Property> {
        let first = self.column_order.iter().filter_map(|id| all.get(*id));
        let others = all.columns();
        let others = others.filter(|column| !self.column_order.contains(&column.id));
        let shown = first.chain(others);
        shown
            .filter(|column| !self.hidden.contains(&column.id))
            .collect()
    }

    /// As it is stored and shown, with ids.
    pub(crate) fn said(&self) -> ViewSetup {
        let tests = |tests: &Tests| tests.tests.iter().map(Test::said).collect::<Vec<_>>();
        let groups = self.groups.iter().map(|group| FilterGroup {
            fits: group.fits,
            filters: tests(group),
        });
        let sorts = self.sorts.iter().map(|(subject, direction)| {
            let (property, field) = subject.said();
            RowSort {
                property,
                field,
                direction: *direction,
            }
        });
        let widths = self.widths.iter().map(|(what, width)| {
            let (property, field) = match what {
                Wide::Title => (None, Some(RowField::Title)),
                Wide::Column(id) => (Some((*id).into()), None),
            };
            ColumnWidth {
                property,
                field,
                width: *width,
            }
        });
        let named = |ids: &[PropertyId]| ids.iter().map(|id| (*id).into()).collect();
        ViewSetup {
            // Without what it needs there is only a table.
            layout: self.missing().map_or(self.layout, |_| ViewLayout::Table),
            group_by: self.group_by.map(|(id, _)| id),
            date_property: self.date_property,
            fits: self.tests.fits,
            filters: tests(&self.tests),
            filter_groups: groups.collect(),
            sorts: sorts.collect(),
            column_order: named(&self.column_order),
            hidden: named(&self.hidden),
            widths: widths.collect(),
            folded: self.folded.clone(),
        }
    }

    /// Whether a test asks about this page in the relation `property`, or whether a row names any page there.
    pub(crate) fn asks_about(&self, property: PropertyId, page: Uuid) -> bool {
        let about =
            |test: &&Test| matches!(test.subject, Subject::Property(id, _) if id == property);
        self.all_tests().filter(about).any(|test| match &test.with {
            Operand::Presence => true,
            Operand::Things(things) => things.ids.contains(&page),
            Operand::Text(_) | Operand::Number(_) | Operand::Ticked(_) | Operand::Days(_) => false,
        })
    }

    /// Every test, those in groups too.
    pub(crate) fn all_tests(&self) -> impl Iterator<Item = &Test> {
        let inside = self.groups.iter().flat_map(|group| &group.tests);
        self.tests.tests.iter().chain(inside)
    }
}

/// How somebody hears about what is not there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reading {
    /// It is a request, and is refused in this field.
    Said(&'static str),
    /// It was stored, and is left out.
    Stored,
}

/// Who reads what a setup names.
#[derive(Debug, Clone, Copy)]
pub(super) enum Reader<'a> {
    Caller(&'a Scope),
    /// Somebody with a public link. Nobody tells them what a view asks of its rows, so nothing has to be left out here because they
    /// do not know it: what the rows have is read for them (`rows/visited.rs`), and a row that names something hidden has nothing.
    Visitor,
}

impl Reader<'_> {
    /// Whether they are told who people are.
    pub(super) fn names_people(self) -> bool {
        match self {
            Self::Caller(scope) => scope.names_people(),
            Self::Visitor => true,
        }
    }

    /// Whether whatever they do not know is gone.
    pub(super) fn knows_all(self) -> bool {
        match self {
            Self::Caller(scope) => knows_all(scope),
            Self::Visitor => true,
        }
    }
}

/// Finds what setups name, among the columns of their database, for one caller. Whatever has to be looked up for that is known
/// already: see `things.rs`.
pub(crate) struct Resolver<'a> {
    pub(super) reader: Reader<'a>,
    columns: &'a KnownProperties,
    pub(super) things: KnownThings,
}

pub(super) fn about(word: &str, field: &'static str, choices: Vec<String>) -> Named {
    Named::Said {
        words: format!("\"{word}\""),
        field,
        choices,
    }
}

impl<'a> Resolver<'a> {
    /// For setups that are stored.
    pub(crate) async fn of_stored(
        conn: &mut PgConnection,
        scope: &'a Scope,
        columns: &'a KnownProperties,
        setups: impl Iterator<Item = &ViewSetup> + Clone,
    ) -> Result<Self, DbError> {
        Self::find(conn, scope, columns, (setups, &SaidSetup::default())).await
    }

    /// For setups that are stored, and for what a request says.
    pub(crate) async fn find(
        conn: &mut PgConnection,
        scope: &'a Scope,
        columns: &'a KnownProperties,
        (setups, said): (impl Iterator<Item = &ViewSetup> + Clone, &SaidSetup),
    ) -> Result<Self, DbError> {
        let names = fold_names(&mut *conn, named_in(said)).await?;
        let things = KnownThings::with_names(names);
        let mut found = Self {
            reader: Reader::Caller(scope),
            columns,
            things,
        };
        let mut wanted = found.wanted_by(setups);
        let tests = said.rows.filters.iter().flatten();
        let groups = said.rows.filter_groups.iter().flatten();
        let inside = groups.flat_map(|group| &group.filters);
        for (tests, field) in [
            (tests.collect::<Vec<_>>(), "filters"),
            (inside.collect(), "filter_groups"),
        ] {
            for test in tests {
                found.wants(test, Reading::Said(field), &mut wanted);
            }
        }
        found.look_up(conn, scope, wanted).await?;
        Ok(found)
    }

    /// For setups that are stored, and somebody with a public link that shows them.
    pub(crate) async fn visited(
        conn: &mut PgConnection,
        visitor: &Visitor,
        columns: &'a KnownProperties,
        setups: impl Iterator<Item = &ViewSetup>,
    ) -> Result<Self, DbError> {
        let mut found = Self {
            reader: Reader::Visitor,
            columns,
            things: KnownThings::default(),
        };
        let wanted = found.wanted_by(setups);
        found.things = KnownThings::visited(conn, visitor, wanted).await?;
        Ok(found)
    }

    /// What has to be looked up for setups that are stored.
    fn wanted_by<'s>(&self, setups: impl Iterator<Item = &'s ViewSetup>) -> Wanted {
        let mut wanted = Wanted::default();
        for setup in setups {
            let tests = setup.filter_groups.iter().flat_map(|group| &group.filters);
            for test in setup.filters.iter().chain(tests) {
                self.wants(test, Reading::Stored, &mut wanted);
            }
        }
        wanted
    }

    /// Notes what a test names. Whatever is wrong about it is said when it is read.
    fn wants(&self, test: &RowTest, how: Reading, wanted: &mut Wanted) {
        let subject = self.subject((test.property.as_ref(), test.field), how);
        if let Ok(Some((subject, _))) = subject
            && let Ok(Compared::WithThings(words)) = compared(subject, test.is, test.value.as_ref())
        {
            wanted.add(subject, words, how);
        }
    }

    /// `base` with whatever a request says in the place of what it has. What is not said is kept as it is, and what is said
    /// is found, or refused.
    pub(crate) fn said(&self, base: Resolved, said: &SaidSetup) -> Result<Resolved, DbError> {
        let mut now = self.said_rows(base, &said.rows)?;
        now.layout = said.layout.unwrap_or(now.layout);
        if let Some(columns) = &said.column_order {
            now.column_order = self.named(columns, Reading::Said("column_order"))?;
        }
        if let Some(columns) = &said.hidden {
            now.hidden = self.named(columns, Reading::Said("hidden"))?;
        }
        if let Some(widths) = &said.widths {
            now.widths = self.widths(widths, Reading::Said("widths"))?;
        }
        if let Some(folded) = &said.folded {
            now.folded.clone_from(folded);
        }
        // One that has lost something is still what it is. Whoever says something about that has to say all of it.
        let is_about_it = said.layout.is_some()
            || said.rows.group_by.is_some()
            || said.rows.date_property.is_some();
        match now.missing().filter(|_| is_about_it) {
            None => Ok(now),
            Some(MissingInView::GroupBy) => Err(Refusal::BOARD_NEEDS_GROUPS.into()),
            Some(MissingInView::DateProperty) => Err(Refusal::CALENDAR_NEEDS_DATE.into()),
        }
    }

    /// The same for what a request says about which rows there are.
    pub(crate) fn said_rows(&self, base: Resolved, said: &SaidRows) -> Result<Resolved, DbError> {
        let mut now = base;
        if let Some(property) = &said.group_by {
            now.group_by = match self.one(property, "group_by")? {
                None => None,
                Some(found) if !self.may_group_by(found) => {
                    return Err(Refusal::NOT_BY_PEOPLE.into());
                }
                Some(found) if groups_rows(found.kind) => Some((found.id, found.kind)),
                Some(found) => {
                    let named = about(found.name.as_str(), "group_by", Vec::new());
                    return Err(Refusal::NOT_GROUPED_BY.about(named));
                }
            };
        }
        if let Some(property) = &said.date_property {
            now.date_property = match self.one(property, "date_property")? {
                None => None,
                Some(found) if found.kind == PropertyKind::Date => Some(found.id),
                Some(found) => {
                    let named = about(found.name.as_str(), "date_property", Vec::new());
                    return Err(Refusal::NO_DATE.about(named));
                }
            };
        }
        now.tests.fits = said.fits.unwrap_or(now.tests.fits);
        if let Some(filters) = &said.filters {
            now.tests.tests = self.tests(filters, Reading::Said("filters"))?.0;
        }
        if let Some(groups) = &said.filter_groups {
            now.groups = self.groups(groups, Reading::Said("filter_groups"))?.0;
        }
        if now.all_tests().count() > MAX_FILTERS {
            return Err(Refusal::TOO_MANY_TESTS.into());
        }
        if let Some(sorts) = &said.sorts {
            now.sorts = self.sorts(sorts, Reading::Said("sorts"))?;
        }
        Ok(now)
    }

    /// What is stored, without whatever of it is gone or unknown to the caller.
    pub(crate) fn stored(&self, setup: &ViewSetup) -> Resolved {
        let how = Reading::Stored;
        // Only what a request says is refused.
        let (tests, hides) = self.tests(&setup.filters, how).unwrap_or_default();
        let groups = self.groups(&setup.filter_groups, how);
        let (groups, hides_too) = groups.unwrap_or_default();
        let group_by = setup.group_by.and_then(|id| self.columns.get(id));
        let group_by = group_by.filter(|property| self.may_group_by(property));
        let date = setup.date_property.and_then(|id| self.columns.get(id));
        let is_there = |key: &GroupKey| match key.group() {
            RowGroup::None | RowGroup::Ticked | RowGroup::Unticked => true,
            RowGroup::Thing(id) => group_by.is_some_and(|property| match &property.options {
                Some(options) => options.iter().any(|option| option.id.0 == id),
                None => property.kind == PropertyKind::Person,
            }),
        };
        Resolved {
            layout: setup.layout,
            group_by: group_by.map(|property| (property.id, property.kind)),
            date_property: date.map(|property| property.id),
            tests: Tests {
                fits: setup.fits,
                tests,
            },
            groups,
            sorts: self.sorts(&setup.sorts, how).unwrap_or_default(),
            column_order: self.named(&setup.column_order, how).unwrap_or_default(),
            hidden: self.named(&setup.hidden, how).unwrap_or_default(),
            widths: self.widths(&setup.widths, how).unwrap_or_default(),
            folded: setup.folded.iter().copied().filter(is_there).collect(),
            in_part: hides || hides_too,
        }
    }

    /// A group of the rows of one person is called by who that is, which not everybody is told.
    fn may_group_by(&self, property: &Property) -> bool {
        property.kind != PropertyKind::Person || self.reader.names_people()
    }

    /// The property that is meant, or none if none is wanted.
    fn one(
        &self,
        property: &PropertyOrNone,
        field: &'static str,
    ) -> Result<Option<&'a Property>, DbError> {
        let Some(property) = property.property() else {
            return Ok(None);
        };
        self.property(property, Reading::Said(field))
    }

    fn property(
        &self,
        property: &PropertyRef,
        how: Reading,
    ) -> Result<Option<&'a Property>, DbError> {
        match how {
            // Whatever is stored names it by its id.
            Reading::Stored => Ok(property.id().and_then(|id| self.columns.get(id))),
            Reading::Said(field) => {
                let folded = self.things.names.get(property.as_str());
                let folded = folded.map_or("", String::as_str);
                self.columns.meant((property, folded, field)).map(Some)
            }
        }
    }

    /// Each of these columns once.
    pub(crate) fn named(
        &self,
        columns: &[PropertyRef],
        how: Reading,
    ) -> Result<Vec<PropertyId>, DbError> {
        let mut found: Vec<PropertyId> = Vec::new();
        for column in columns {
            let property = self.property(column, how)?;
            found.extend(property.map(|it| it.id).filter(|id| !found.contains(id)));
        }
        Ok(found)
    }

    fn widths(&self, widths: &[ColumnWidth], how: Reading) -> Result<Vec<(Wide, Pixels)>, DbError> {
        let mut found: Vec<(Wide, Pixels)> = Vec::new();
        for one in widths {
            let subject = self.subject((one.property.as_ref(), one.field), how)?;
            let what = match (subject, how) {
                (Some((Subject::Property(id, _), _)), _) => Wide::Column(id),
                (Some((Subject::Field(RowField::Title), _)), _) => Wide::Title,
                (Some(_), Reading::Said(field)) => {
                    return Err(Refusal::NO_WIDTH.in_field(field).into());
                }
                (None, _) | (Some(_), Reading::Stored) => continue,
            };
            // The last one counts, as in a map.
            found.retain(|(there, _)| *there != what);
            found.push((what, one.width));
        }
        Ok(found)
    }

    fn subject(
        &self,
        (property, field): (Option<&PropertyRef>, Option<RowField>),
        how: Reading,
    ) -> Result<Option<(Subject, Option<&'a Property>)>, DbError> {
        let subject = match (RowSubject::read(property, field), how) {
            (Some(subject), _) => subject,
            (None, Reading::Stored) => return Ok(None),
            (None, Reading::Said(field)) => {
                return Err(Refusal::ONE_SUBJECT.in_field(field).into());
            }
        };
        Ok(match subject {
            RowSubject::Field(field) => Some((Subject::Field(field), None)),
            RowSubject::Property(property) => {
                let found = self.property(&property, how)?;
                found.map(|it| (Subject::Property(it.id, it.kind), Some(it)))
            }
        })
    }

    fn groups(&self, groups: &[FilterGroup], how: Reading) -> Result<(Vec<Tests>, bool), DbError> {
        let (mut all, mut hides) = (Vec::new(), false);
        for group in groups {
            let (tests, hides_some) = self.tests(&group.filters, how)?;
            hides |= hides_some;
            // Without a test it asks for nothing.
            if !tests.is_empty() {
                all.push(Tests {
                    fits: group.fits,
                    tests,
                });
            }
        }
        Ok((all, hides))
    }

    /// The tests, and whether something in one of them is left out that the caller does not know.
    fn tests(&self, tests: &[RowTest], how: Reading) -> Result<(Vec<Test>, bool), DbError> {
        let (mut found, mut hides) = (Vec::new(), false);
        for test in tests {
            let subject = (test.property.as_ref(), test.field);
            let Some((subject, property)) = self.subject(subject, how)? else {
                continue;
            };
            let with = match (compared(subject, test.is, test.value.as_ref()), how) {
                (Ok(Compared::With(with)), _) => with,
                (Ok(Compared::WithThings(words)), _) => {
                    let named = self.meant((subject, property), words, how)?;
                    hides |= named.hides;
                    if named.are_gone {
                        continue;
                    }
                    Operand::Things(named.things)
                }
                (Err(_), Reading::Stored) => continue,
                (Err(refusal), Reading::Said(field)) => {
                    let word = property.map_or("field", |property| property.name.as_str());
                    return Err(refusal.about(about(word, field, Vec::new())));
                }
            };
            found.push(Test {
                subject,
                is: test.is,
                with,
            });
        }
        Ok((found, hides))
    }

    fn sorts(&self, sorts: &[RowSort], how: Reading) -> Result<Vec<(Subject, Direction)>, DbError> {
        let mut found = Vec::new();
        for sort in sorts {
            let subject = (sort.property.as_ref(), sort.field);
            let Some((subject, property)) = self.subject(subject, how)? else {
                continue;
            };
            match (is_sorted_by(subject), how) {
                (true, _) => found.push((subject, sort.direction)),
                (false, Reading::Stored) => {}
                (false, Reading::Said(field)) => {
                    let word = property.map_or("created_by", |property| property.name.as_str());
                    return Err(Refusal::NOT_SORTED_BY.about(about(word, field, Vec::new())));
                }
            }
        }
        Ok(found)
    }
}

/// Every property that a request names somewhere in a setup.
fn named_in(said: &SaidSetup) -> impl Iterator<Item = &PropertyRef> {
    let rows = &said.rows;
    let by = rows.group_by.iter().chain(&rows.date_property);
    let by = by.filter_map(PropertyOrNone::property);
    let groups = rows.filter_groups.iter().flatten();
    let tests = groups.flat_map(|group| &group.filters);
    let tests = rows.filters.iter().flatten().chain(tests);
    let sorts = rows.sorts.iter().flatten();
    let widths = said.widths.iter().flatten();
    by.chain(tests.filter_map(|test| test.property.as_ref()))
        .chain(sorts.filter_map(|sort| sort.property.as_ref()))
        .chain(said.column_order.iter().flatten())
        .chain(said.hidden.iter().flatten())
        .chain(widths.filter_map(|width| width.property.as_ref()))
}
