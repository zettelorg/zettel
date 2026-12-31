//! How much Postgres reads for tags in a large workspace. Not how long it takes, which depends on the machine:
//! a statement that begins to look at every page is found here, whatever the planner knows about the tables.

use anyhow::{Context as _, Result, ensure};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use uuid::Uuid;
use zettel_api::{PageId, PartOf, TagEdit, TagId};
use zettel_db::Db;
use zettel_test_support::fixtures::Tags;
use zettel_test_support::until;

use super::{ids, new};
use crate::support::scope;
use crate::tree::support::{Stage, VIEW};

const PAGES: i32 = 20_000;

/// One connection, whose reading is counted.
struct Counter {
    pool: PgPool,
}

impl Counter {
    /// The rows of pages, and of tags on pages, that were read so far: in the tables and in their indexes.
    async fn read(&self) -> Result<i64> {
        sqlx::query("SELECT pg_stat_force_next_flush()")
            .execute(&self.pool)
            .await?;
        let read = sqlx::query_scalar(
            "SELECT (SELECT sum(seq_tup_read) FROM pg_stat_user_tables
                      WHERE relname IN ('pages', 'property_values'))::bigint
                  + (SELECT sum(idx_tup_read) FROM pg_stat_user_indexes
                      WHERE relname IN ('pages', 'property_values'))::bigint",
        );
        Ok(read.fetch_one(&self.pool).await?)
    }
}

/// Ends all other connections to the database. Each says what it has read when it ends, or else up to ten seconds
/// later, when it would be counted for something else.
async fn end_all_others(stage: &Stage, pool: &PgPool) -> Result<()> {
    stage.test_db.pool().close().await;
    until("the other connections have ended", async || {
        let others: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity
              WHERE datname = current_database() AND backend_type = 'client backend' AND pid <> pg_backend_pid()",
        )
        .fetch_one(pool)
        .await?;
        Ok(others == 0)
    })
    .await
}

/// Fills the space of the team, and puts one tag on all of its new pages, and another one on the last three.
async fn fill(stage: &Stage) -> Result<(TagId, TagId)> {
    let tags = Tags::new(&stage.test_db, &stage.world.a).await?;
    let color = zettel_api::BlockColor::Blue;
    let (common, rare) = (
        tags.tag("Common", color, &[]).await?,
        tags.tag("Rare", color, &[]).await?,
    );
    let pool = stage.test_db.pool();
    // What the planner knows does not change under the test.
    for table in [
        "ALTER TABLE pages SET (autovacuum_enabled = false)",
        "ALTER TABLE property_values SET (autovacuum_enabled = false)",
    ] {
        sqlx::query(table).execute(pool).await?;
    }
    sqlx::query(
        "WITH made AS (
           INSERT INTO pages (workspace_id, id, space_id, position, access_list_id)
           SELECT $1, uuidv7(), $2, 'd' || lpad(i::text, 6, '0'), $3 FROM generate_series(1, $4) i
           RETURNING id, position
         ) INSERT INTO property_values (workspace_id, page_id, property_id, slot, option_id)
           SELECT $1, made.id, $5, tag, tag FROM made, unnest(ARRAY[$6, $7]::uuid[]) tag
            WHERE tag = $6 OR made.position > 'd' || lpad(($4 - 3)::text, 6, '0')",
    )
    .bind(stage.world.a.id.0)
    .bind(stage.pages.team.id.0)
    .bind(stage.pages.team.list.0)
    .bind(PAGES)
    .bind(tags.property())
    .bind(common.0)
    .bind(rare.0)
    .execute(pool)
    .await?;
    Ok((common, rare))
}

#[tokio::test]
async fn only_what_is_shown_or_changed_is_read() -> Result<()> {
    let stage = Stage::new().await?;
    let (common, rare) = fill(&stage).await?;
    let pool = PgPoolOptions::new().max_connections(1);
    let pool = pool.connect(&stage.test_db.url()).await?;
    let (db, counter) = (Db::from_pool(pool.clone()), Counter { pool: pool.clone() });
    let (a, all) = (&stage.world.a, i64::from(PAGES));
    let owner = scope(&db, &a.owner, a.id).await?;
    let guest = scope(&db, &a.guest, a.id).await?;
    // One for each round: what the rounds before have left of a page counts as well, until Postgres clears it away, and
    // on a busy machine that is not before the end.
    let pages: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM pages WHERE position >= 'd010000' ORDER BY position LIMIT 14",
    )
    .fetch_all(&pool)
    .await?;
    let mut pages = pages.into_iter().map(PageId);
    end_all_others(&stage, &pool).await?;
    // Before the first `ANALYZE`, the ids of all pages with a tag are sorted.
    for (knows, part_of_many) in [("nothing", 2 * all), ("everything", 1000)] {
        if knows == "everything" {
            sqlx::query("ANALYZE").execute(&pool).await?;
        }
        // Postgres settles on a plan for all values after five times.
        for round in 0..7 {
            let middle = pages.next().context("too few pages")?;
            let mut before = counter.read().await?;
            let mut costs = async |what: &str, most: i64| {
                let now = counter.read().await?;
                let read = now - before;
                before = counter.read().await?;
                println!("{knows} {round} {what}: {read}");
                ensure!(
                    read <= most,
                    "{what} reads {read} rows, and may read {most}"
                );
                anyhow::Ok(())
            };
            costs("nothing", 0).await?;
            assert_eq!(db.tags(&owner).await?.len(), 2);
            costs("the tags for a member", 0).await?;
            // Whoever does not know all of them is asked about the pages, but about none again and again.
            assert_eq!(db.tags(&guest).await?.len(), 0);
            costs("the tags for a guest", 5 * all).await?;
            for after in [None, Some(middle)] {
                let part = db
                    .tagged_pages(&owner, common, PartOf::behind(after))
                    .await?;
                assert_eq!(part.items.len(), 100);
                costs("a part of the pages with a tag", part_of_many).await?;
            }
            assert_eq!(
                db.tagged_pages(&owner, rare, PartOf::default())
                    .await?
                    .items
                    .len(),
                3
            );
            costs("the few pages with a tag", 100).await?;
            // A few rows. Far from the 20,000 that a wrong statement reads.
            let access = db.page_access(&owner, middle, VIEW).await?;
            costs("the page", 25).await?;
            assert_eq!(ids(&db.tags_on_page(&access).await?), [common]);
            costs("the tags of a page", 15).await?;
            db.tag_page(&owner, middle, rare).await?;
            costs("tagging", 15).await?;
            db.untag_page(&owner, middle, rare).await?;
            costs("untagging", 20).await?;
            let name = new(&format!("Common {knows} {round}"))?.name;
            db.edit_tag(&owner, common, &TagEdit::Rename { name })
                .await?;
            // Which pages they are is written down, and none is changed. The versions of the rows from before are still
            // there, one more after each round.
            costs("renaming", 12 * all).await?;
            while db.read_again_step().await? {}
            costs("reading all of them again", (3 + 2 * round) * all).await?;
            // Postgres clears away what is left of the rows whenever it finds the time. Here it would sometimes be counted
            // among what the next round reads. Not before `ANALYZE`: this tells Postgres about the tables as well.
            if knows == "everything" {
                sqlx::query("VACUUM").execute(&pool).await?;
            }
        }
    }
    let mut left = counter.read().await?;
    db.delete_tag(&owner, common).await?;
    left = counter.read().await? - left;
    assert!(left <= 11 * all, "deleting reads {left} rows");
    db.close().await;
    stage.close().await.context("closing")
}
