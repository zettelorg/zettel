//! Very many pages, for what takes long with them.

use anyhow::ensure;
use zettel_api::PageId;

use super::pages::Tree;

/// Something of everything that is stored of a page with text. Nobody can read it: it is there to be removed.
const ON_EACH: [&str; 6] = [
    "INSERT INTO page_doc (workspace_id, page_id, snapshot, schema_version)
     SELECT workspace_id, id, decode(repeat(md5(id::text), 60), 'hex'), 1 FROM pages WHERE title LIKE 'Page %'",
    "INSERT INTO page_doc_update (workspace_id, page_id, generation, seq, data, writer)
     SELECT workspace_id, id, 1, n, sha256(id::text::bytea), uuidv7()
       FROM pages, generate_series(1, 5) n WHERE title LIKE 'Page %'",
    "INSERT INTO page_doc_client (workspace_id, page_id, generation, client_id, user_id)
     SELECT workspace_id, id, 1, n, created_by FROM pages, generate_series(1, 3) n WHERE title LIKE 'Page %'",
    "INSERT INTO page_projection (workspace_id, page_id, generation, seq, writer, projector_version, blocks,
                                  search_text)
     SELECT workspace_id, id, 1, 5, uuidv7(), 1, '[]', repeat('text ', 200) FROM pages WHERE title LIKE 'Page %'",
    "INSERT INTO page_revision (workspace_id, id, page_id, generation, seq, writer, schema_version, cause, title,
                                blocks, contributors)
     SELECT workspace_id, uuidv7(), id, 1, n, uuidv7(), 1, 'auto', title, '[]', '{}'
       FROM pages, generate_series(1, 2) n WHERE title LIKE 'Page %'",
    "INSERT INTO page_link (workspace_id, source_page_id, target_page_id)
     SELECT workspace_id, id, parent_id FROM pages WHERE title LIKE 'Page %'",
];

/// From now on no page can be deleted once there are only 60, in all workspaces together. So the removal of
/// many of them ends in the middle, always at the same place, and is counted there.
const STOP: &str = "
    CREATE SEQUENCE removals_stopped;
    CREATE FUNCTION stop_removing() RETURNS trigger LANGUAGE plpgsql AS $$
    BEGIN
        IF (SELECT count(*) FROM pages) <= 60 THEN
            PERFORM nextval('removals_stopped');
            RAISE 'the test stops here';
        END IF;
        RETURN NULL;
    END $$;
    CREATE TRIGGER stop_removing BEFORE DELETE ON pages FOR EACH STATEMENT EXECUTE FUNCTION stop_removing()";

impl Tree<'_> {
    /// Has whoever removes pages fail as soon as only 60 are left, in all workspaces together.
    ///
    /// # Errors
    ///
    /// Fails if it was called before.
    pub async fn stop_removing(&self) -> anyhow::Result<()> {
        sqlx::raw_sql(STOP).execute(self.pool).await?;
        Ok(())
    }

    /// How often a removal has ended there since [`Tree::stop_removing`]. A sequence counts them, which keeps its number
    /// when the removal is taken back.
    ///
    /// # Errors
    ///
    /// Fails if that was never called.
    pub async fn stopped(&self) -> anyhow::Result<i64> {
        let count = "SELECT CASE WHEN is_called THEN last_value ELSE 0 END FROM removals_stopped";
        Ok(sqlx::query_scalar(count).fetch_one(self.pool).await?)
    }

    /// Takes [`Tree::stop_removing`] back. What was counted stays.
    ///
    /// # Errors
    ///
    /// Fails if that was never called.
    pub async fn go_on_removing(&self) -> anyhow::Result<()> {
        sqlx::raw_sql("DROP FUNCTION stop_removing CASCADE")
            .execute(self.pool)
            .await?;
        Ok(())
    }

    /// So many pages below `top`, ten in each, called `Page 1` and so on.
    ///
    /// # Errors
    ///
    /// Fails if there is no such page.
    pub async fn many(&self, top: PageId, count: i32) -> anyhow::Result<()> {
        let made = sqlx::query(
            "WITH ids AS MATERIALIZED (SELECT n, uuidv7() AS id FROM generate_series(1, $3) AS n)
             INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title,
                                created_by)
             SELECT $1, it.id, t.space_id, coalesce(up.id, t.id), 'z' || lpad(it.n::text, 8, '0') || '1',
                    t.access_list_id, 'Page ' || it.n, $4
               FROM pages t CROSS JOIN ids it LEFT JOIN ids up ON it.n > 10 AND up.n = (it.n - 1) / 10
              WHERE t.workspace_id = $1 AND t.id = $2",
        )
        .bind(self.workspace.0)
        .bind(top.0)
        .bind(count)
        .bind(self.author.0)
        .execute(self.pool)
        .await?;
        ensure!(
            made.rows_affected() == u64::try_from(count)?,
            "no such page"
        );
        Ok(())
    }

    /// The same, and each of them has text, versions and a link.
    ///
    /// # Errors
    ///
    /// Fails if there is no such page, or there are such pages with text already.
    pub async fn many_with_text(&self, top: PageId, count: i32) -> anyhow::Result<()> {
        self.many(top, count).await?;
        for sql in ON_EACH {
            sqlx::query(sql).execute(self.pool).await?;
        }
        sqlx::query("ANALYZE").execute(self.pool).await?;
        Ok(())
    }
}
