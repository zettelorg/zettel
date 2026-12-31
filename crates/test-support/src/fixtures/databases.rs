//! Properties, values and databases, written with SQL alone.

use anyhow::ensure;
use sqlx::PgPool;
use sqlx::types::Uuid;
use zettel_api::{
    AccessLevel, AccessListId, BlockColor, Grantee, OptionId, PageId, ParentRef, PropertyId,
    RowGroup, UserId, ViewId, ViewLayout, ViewSetup, WorkspaceId,
};

use super::pages::{PageWorld, Tree, position};
use super::world::Fixture;
use crate::TestDb;

/// What a page has of a property, as it is stored.
#[derive(Debug, Clone, Copy)]
pub enum Stored<'a> {
    Text(&'a str),
    Number(f64),
    /// A checkbox that is ticked. One that is not has no row.
    Ticked,
    /// `2026-05-01`.
    Day(&'a str),
    /// The first day and the last.
    Span(&'a str, &'a str),
    Option(OptionId),
    Person(UserId),
    Page(PageId),
}

/// Makes the properties and databases of one workspace.
#[derive(Debug, Clone, Copy)]
pub struct Databases<'a> {
    pool: &'a PgPool,
    workspace: WorkspaceId,
}

impl<'a> Databases<'a> {
    #[must_use]
    pub fn new(db: &'a TestDb, workspace: &Fixture) -> Self {
        Self {
            pool: db.pool(),
            workspace: workspace.id,
        }
    }

    /// Makes a page a database: what is below it are its rows from then on.
    ///
    /// # Errors
    ///
    /// Fails if a statement does, like everything here.
    pub async fn database(&self, page: PageId) -> anyhow::Result<()> {
        sqlx::query("INSERT INTO databases (workspace_id, page_id) VALUES ($1, $2)")
            .bind(self.workspace.0)
            .bind(page.0)
            .execute(self.pool)
            .await?;
        Ok(())
    }

    /// A property of `kind`, as the column `type` says it. With a database it is its last column; without
    /// one it is a property of the workspace.
    ///
    /// # Errors
    ///
    /// Fails if its home has one with this name.
    pub async fn property(
        &self,
        home: Option<PageId>,
        name: &str,
        kind: &str,
    ) -> anyhow::Result<PropertyId> {
        let id = PropertyId::generate();
        sqlx::query(
            "INSERT INTO properties (workspace_id, id, name, type, database_id)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(self.workspace.0)
        .bind(id.0)
        .bind(name)
        .bind(kind)
        .bind(home.map(|page| page.0))
        .execute(self.pool)
        .await?;
        if let Some(database) = home {
            self.column(database, id).await?;
        }
        Ok(id)
    }

    /// Puts a property after the other columns of a database.
    ///
    /// # Errors
    ///
    /// Fails if it is a column there already, or a property of another database.
    pub async fn column(&self, database: PageId, property: PropertyId) -> anyhow::Result<()> {
        let others = self
            .count("SELECT count(*) FROM database_columns WHERE workspace_id = $1 AND database_id = $2", database.0)
            .await?;
        let made = sqlx::query(
            "INSERT INTO database_columns (workspace_id, database_id, property_id, home, position)
             SELECT $1, $2, id, home, $4 FROM properties WHERE workspace_id = $1 AND id = $3",
        )
        .bind(self.workspace.0)
        .bind(database.0)
        .bind(property.0)
        .bind(position(others))
        .execute(self.pool)
        .await?;
        ensure!(made.rows_affected() == 1, "no such property");
        Ok(())
    }

    /// Deletes a property as a person does: it is there for some days yet, and no column any more.
    ///
    /// # Errors
    ///
    /// Fails if a statement does.
    pub async fn delete(&self, property: PropertyId) -> anyhow::Result<()> {
        sqlx::query(
            "WITH gone AS (
               DELETE FROM database_columns WHERE workspace_id = $1 AND property_id = $2
             ) UPDATE properties SET deleted_at = now() - interval '1 day'
                WHERE workspace_id = $1 AND id = $2",
        )
        .bind(self.workspace.0)
        .bind(property.0)
        .execute(self.pool)
        .await?;
        Ok(())
    }

    /// An option after the others of its property.
    ///
    /// # Errors
    ///
    /// Fails if the property has one with this name.
    pub async fn option(
        &self,
        property: PropertyId,
        name: &str,
        color: BlockColor,
    ) -> anyhow::Result<OptionId> {
        let others = self
            .count("SELECT count(*) FROM property_options WHERE workspace_id = $1 AND property_id = $2", property.0)
            .await?;
        let id = OptionId::generate();
        sqlx::query(
            "INSERT INTO property_options (workspace_id, property_id, id, name, color, position)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(self.workspace.0)
        .bind(property.0)
        .bind(id.0)
        .bind(name)
        .bind(color.as_str())
        .bind(position(others))
        .execute(self.pool)
        .await?;
        Ok(id)
    }

    /// An option that was deleted a day ago, and that this page had.
    ///
    /// # Errors
    ///
    /// Fails if a statement does.
    pub async fn scrap(
        &self,
        property: PropertyId,
        name: &str,
        page: PageId,
    ) -> anyhow::Result<OptionId> {
        let id = OptionId::generate();
        sqlx::query(
            "WITH gone AS (
               INSERT INTO deleted_options (workspace_id, id, property_id, name, color, deleted_at)
               VALUES ($1, $2, $3, $4, 'grey', now() - interval '1 day'))
             INSERT INTO deleted_option_pages (workspace_id, option_id, page_id) VALUES ($1, $2, $5)",
        )
        .bind(self.workspace.0)
        .bind(id.0)
        .bind(property.0)
        .bind(name)
        .bind(page.0)
        .execute(self.pool)
        .await?;
        Ok(id)
    }

    /// A view after the others of its database.
    ///
    /// # Errors
    ///
    /// Fails if a statement does.
    pub async fn view(
        &self,
        database: PageId,
        name: &str,
        setup: &ViewSetup,
    ) -> anyhow::Result<ViewId> {
        let others = self
            .count(
                "SELECT count(*) FROM database_views WHERE workspace_id = $1 AND database_id = $2",
                database.0,
            )
            .await?;
        let id = ViewId::generate();
        sqlx::query(
            "INSERT INTO database_views (workspace_id, id, database_id, name, position, setup, version)
             VALUES ($1, $2, $3, $4, $5, $6::jsonb, uuidv7())",
        )
        .bind(self.workspace.0)
        .bind(id.0)
        .bind(database.0)
        .bind(name)
        .bind(position(others))
        .bind(serde_json::to_string(setup)?)
        .execute(self.pool)
        .await?;
        Ok(id)
    }

    /// One value of a page. Of what can have several, such as people, one more.
    ///
    /// # Errors
    ///
    /// Fails if the value is not of the kind of the property, or the page has it already.
    pub async fn value(
        &self,
        page: PageId,
        property: PropertyId,
        value: Stored<'_>,
    ) -> anyhow::Result<()> {
        let (mut text, mut number, mut days, mut ids) = (None, None, (None, None), [None; 3]);
        match value {
            Stored::Text(words) => text = Some(words),
            Stored::Number(amount) => number = Some(amount),
            Stored::Ticked => {}
            Stored::Day(day) => days = (Some(day), None),
            Stored::Span(first, last) => days = (Some(first), Some(last)),
            Stored::Option(option) => ids[0] = Some(option.0),
            Stored::Person(user) => ids[1] = Some(user.0),
            Stored::Page(target) => ids[2] = Some(target.0),
        }
        let [option, person, target] = ids;
        let made = sqlx::query(
            "INSERT INTO property_values (workspace_id, page_id, property_id, slot, type, option_id,
                                          text_value, number_value, first_day, last_day, person_id,
                                          target_page_id)
             SELECT $1, $2, id,
                    CASE WHEN type IN ('multi_select', 'person', 'relation')
                         THEN coalesce($4, $9, $10) ELSE '00000000-0000-0000-0000-000000000000' END,
                    type, $4, $5, $6, $7::date, $8::date, $9, $10
               FROM properties WHERE workspace_id = $1 AND id = $3",
        )
        .bind(self.workspace.0)
        .bind(page.0)
        .bind(property.0)
        .bind(option)
        .bind(text)
        .bind(number)
        .bind(days.0)
        .bind(days.1)
        .bind(person)
        .bind(target)
        .execute(self.pool)
        .await?;
        ensure!(made.rows_affected() == 1, "no such property");
        Ok(())
    }

    async fn count(&self, sql: &'static str, of: Uuid) -> anyhow::Result<usize> {
        let count: i64 = sqlx::query_scalar(sql)
            .bind(self.workspace.0)
            .bind(of)
            .fetch_one(self.pool)
            .await?;
        Ok(count.try_into()?)
    }
}

/// A table that shows `columns`, and a board by `status`.
fn views(columns: &[PropertyId], status: PropertyId) -> (ViewSetup, ViewSetup) {
    let table = ViewSetup {
        column_order: columns.iter().map(|id| (*id).into()).collect(),
        ..ViewSetup::default()
    };
    let board = ViewSetup {
        layout: ViewLayout::Board,
        group_by: Some(status),
        folded: vec![RowGroup::None.into()],
        ..ViewSetup::default()
    };
    (table, board)
}

/// Databases on the pages of a [`PageWorld`], and properties of the workspace.
///
/// ```text
/// team
///   root
///     child
///       tasks          a database that everyone but the guest may edit
///         seeds        a row with a value of every column
///         beds         a row
///         payroll      a row that is restricted: the member alone, full
///         dropped      a row in the trash
///     extended         has a priority, which is a property of the workspace
///       reading        a database that the guest reads as well
///         novel        a row
/// closed
///   ledger             a database that the admin alone opens
///     entry            a row
/// ```
///
/// `tasks` has a column of every kind, in the order of the fields here, then `priority`, which belongs to the
/// workspace, and one that was deleted a day ago. It has a table and a board. `seeds` names `beds`, `payroll`
/// and `extended` in its relation, and the member as its person. `restricted` of the [`PageWorld`] has a
/// priority as well.
#[derive(Debug, Clone, Copy)]
pub struct DatabaseWorld {
    pub tasks: PageId,
    pub seeds: PageId,
    pub beds: PageId,
    pub payroll: PageId,
    pub payroll_list: AccessListId,
    pub dropped: PageId,
    pub reading: PageId,
    pub novel: PageId,
    pub ledger: PageId,
    pub entry: PageId,
    /// A select of `tasks`.
    pub status: PropertyId,
    pub doing: OptionId,
    pub waiting: OptionId,
    /// On `dropped` alone.
    pub finished: OptionId,
    /// Deleted a day ago. `beds` had it.
    pub scrapped: OptionId,
    /// Several of a list.
    pub kind: PropertyId,
    pub garden: OptionId,
    pub house: OptionId,
    pub estimate: PropertyId,
    pub ticked: PropertyId,
    pub due: PropertyId,
    pub notes: PropertyId,
    pub link: PropertyId,
    pub who: PropertyId,
    /// A relation that offers the rows of `tasks`.
    pub related: PropertyId,
    /// A text of `tasks` that was deleted, with a value on `seeds`.
    pub removed: PropertyId,
    /// A select of the workspace, and a column of `tasks` and `reading`.
    pub priority: PropertyId,
    pub high: OptionId,
    pub low: OptionId,
    /// A text of the workspace that no page has a value of.
    pub unused: PropertyId,
    /// A select of `reading`. One of its options was deleted a day ago.
    pub genre: PropertyId,
    pub fiction: OptionId,
    /// A number of `ledger`.
    pub amount: PropertyId,
    /// Of `tasks`.
    pub table: ViewId,
    pub board: ViewId,
    /// Of `reading`.
    pub shelf: ViewId,
    /// Of `ledger`.
    pub book: ViewId,
}

impl DatabaseWorld {
    /// Puts databases on the pages of a workspace.
    ///
    /// # Errors
    ///
    /// Fails if a statement does.
    pub async fn create(
        db: &TestDb,
        workspace: &Fixture,
        pages: &PageWorld,
    ) -> anyhow::Result<Self> {
        let (tree, make) = (Tree::new(db, workspace), Databases::new(db, workspace));
        let below = |page_id| ParentRef::Page { page_id };
        let member = &workspace.member;

        let tasks = tree.page(below(pages.child), "Tasks").await?;
        make.database(tasks).await?;
        let seeds = tree.page(below(tasks), "Order seeds").await?;
        let beds = tree.page(below(tasks), "Dig the beds").await?;
        let payroll = tree.page(below(tasks), "Payroll").await?;
        let payroll_list = tree.restrict(payroll).await?;
        let alone = Grantee::User { user_id: member.id };
        tree.grant(payroll_list, alone, AccessLevel::Full).await?;
        let dropped = tree.page(below(tasks), "Buy a greenhouse").await?;

        let in_tasks = Some(tasks);
        let status = make.property(in_tasks, "Status", "select").await?;
        let doing = make.option(status, "Doing", BlockColor::Blue).await?;
        let waiting = make.option(status, "Waiting", BlockColor::Amber).await?;
        let finished = make.option(status, "Finished", BlockColor::Green).await?;
        let kind = make.property(in_tasks, "Kind", "multi_select").await?;
        let garden = make.option(kind, "Orchard", BlockColor::Green).await?;
        let house = make.option(kind, "House", BlockColor::Grey).await?;
        let estimate = make.property(in_tasks, "Estimate", "number").await?;
        let ticked = make.property(in_tasks, "Paid", "checkbox").await?;
        let due = make.property(in_tasks, "Due", "date").await?;
        let notes = make.property(in_tasks, "Remarks", "text").await?;
        let link = make.property(in_tasks, "Shop", "url").await?;
        let who = make.property(in_tasks, "Who", "person").await?;
        let related = make.property(in_tasks, "Goes with", "relation").await?;
        let priority = make.property(None, "Priority", "select").await?;
        make.column(tasks, priority).await?;
        let high = make.option(priority, "High", BlockColor::Rose).await?;
        let low = make.option(priority, "Low", BlockColor::Grey).await?;
        let removed = make.property(in_tasks, "Aisle", "text").await?;
        let unused = make.property(None, "Motto", "text").await?;

        for (page, property, value) in [
            (seeds, status, Stored::Option(doing)),
            (seeds, kind, Stored::Option(garden)),
            (seeds, kind, Stored::Option(house)),
            (seeds, estimate, Stored::Number(2.5)),
            (seeds, ticked, Stored::Ticked),
            (seeds, due, Stored::Span("2026-05-01", "2026-05-03")),
            (seeds, notes, Stored::Text("Ask Ana first")),
            (seeds, link, Stored::Text("https://example.org/seeds")),
            (seeds, who, Stored::Person(member.id)),
            (seeds, related, Stored::Page(beds)),
            (seeds, related, Stored::Page(payroll)),
            (seeds, related, Stored::Page(pages.extended)),
            (seeds, priority, Stored::Option(high)),
            (seeds, removed, Stored::Text("Seven")),
            (beds, status, Stored::Option(waiting)),
            (beds, kind, Stored::Option(garden)),
            (beds, due, Stored::Day("2026-05-02")),
            (payroll, status, Stored::Option(doing)),
            (payroll, notes, Stored::Text("A raise in May")),
            (dropped, status, Stored::Option(finished)),
            (pages.extended, priority, Stored::Option(low)),
            (pages.restricted, priority, Stored::Option(high)),
        ] {
            make.value(page, property, value).await?;
        }
        make.delete(removed).await?;
        let scrapped = make.scrap(status, "Scrapped", beds).await?;
        tree.by(member).trash(dropped).await?;
        sqlx::query("UPDATE properties SET points_at = $2 WHERE workspace_id = $1 AND id = $3")
            .bind(workspace.id.0)
            .bind(tasks.0)
            .bind(related.0)
            .execute(db.pool())
            .await?;
        let columns = [
            status, kind, estimate, ticked, due, notes, link, who, related, priority,
        ];
        let (all, by_status) = views(&columns, status);
        let table = make.view(tasks, "All tasks", &all).await?;
        let board = make.view(tasks, "By status", &by_status).await?;

        let reading = tree.page(below(pages.extended), "Reading list").await?;
        make.database(reading).await?;
        let novel = tree.page(below(reading), "A long novel").await?;
        let genre = make.property(Some(reading), "Genre", "select").await?;
        let fiction = make.option(genre, "Fiction", BlockColor::Violet).await?;
        make.column(reading, priority).await?;
        make.value(novel, genre, Stored::Option(fiction)).await?;
        make.scrap(genre, "Poetry", novel).await?;
        make.value(novel, priority, Stored::Option(low)).await?;
        let (all, _) = views(&[genre, priority], genre);
        let shelf = make.view(reading, "Shelf", &all).await?;

        let ledger = tree.page(pages.closed.top(), "Ledger").await?;
        make.database(ledger).await?;
        let entry = tree.page(below(ledger), "Rent").await?;
        let amount = make.property(Some(ledger), "Amount", "number").await?;
        make.value(entry, amount, Stored::Number(12.5)).await?;
        let (all, _) = views(&[amount], amount);
        let book = make.view(ledger, "Entries", &all).await?;

        Ok(Self {
            tasks,
            seeds,
            beds,
            payroll,
            payroll_list,
            dropped,
            reading,
            novel,
            ledger,
            entry,
            status,
            doing,
            waiting,
            finished,
            scrapped,
            kind,
            garden,
            house,
            estimate,
            ticked,
            due,
            notes,
            link,
            who,
            related,
            removed,
            priority,
            high,
            low,
            unused,
            genre,
            fiction,
            amount,
            table,
            board,
            shelf,
            book,
        })
    }
}
