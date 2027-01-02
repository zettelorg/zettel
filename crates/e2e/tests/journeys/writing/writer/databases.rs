//! Databases with a column, their rows, and the numbers in them.

use serde_json::json;
use zettel_api::{
    ChangedValues, Database, MarkdownWrite, ParentRef, RowPage, WriteMarkdown, WrittenMarkdown,
};
use zettel_e2e::CallError;

use super::super::book::DatabaseChange;
use super::{Made, Writer};

impl Writer {
    pub(super) async fn send_database(
        &self,
        change: DatabaseChange,
    ) -> Result<Option<Made>, CallError> {
        let title = self.book.next_title();
        let effort = json!({ "Effort": self.book.next_effort() });
        match change {
            DatabaseChange::Make { below } => {
                let columns = json!([{ "name": "Effort", "kind": "number" }]);
                let mut new = json!({ "title": title, "columns": columns });
                match below.map(|page| self.book.id(page)) {
                    Some(page) => new["parent_page_id"] = json!(page),
                    None => {
                        let ParentRef::Space { space_id } = self.space.top() else {
                            return Ok(None);
                        };
                        new["space_id"] = json!(space_id);
                    }
                }
                let made = self.member.call("create_database", &[]).body(&new);
                let made: Database = made.get().await?;
                Ok(Some(Made::Page(made.id)))
            }
            DatabaseChange::AddRow { database } => {
                let database = self.book.id(database);
                let new = json!({ "title": title, "values": effort });
                let made = self.member.call("create_row", &[&database]).body(&new);
                let made: RowPage = made.get().await?;
                Ok(Some(Made::Page(made.id)))
            }
            DatabaseChange::Set(row) => {
                let row = self.book.id(row);
                let change = json!({ "values": effort });
                let change = self
                    .member
                    .call("change_page_properties", &[&row])
                    .body(&change);
                change.get::<ChangedValues>().await?;
                Ok(None)
            }
            DatabaseChange::Show { database, page } => {
                let database = self.book.id(database);
                let found = self.member.call("get_database", &[&database]);
                let found: Database = found.get().await?;
                let view = found.views[0].id;
                let rows = format!("[x](zettel:page/{} \"database {}\")", database.0, view.0);
                let page = self.book.id(page);
                let write = self.member.call("write_page", &[&page]);
                let write = write.body(&WriteMarkdown::from(MarkdownWrite::append(rows)));
                write.get::<WrittenMarkdown>().await?;
                Ok(None)
            }
        }
    }
}
