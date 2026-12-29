//! A row that goes takes along whatever points at it, or is refused for it. Postgres looks for those rows by the
//! columns of the foreign key, once for each row that goes, and reads the whole table if no index finds them.

use anyhow::Result;
use sqlx::PgPool;

/// Keys of older tables that no index finds, as `table.key`, each with why that is borne so far. A new key gets
/// its index, not a line here.
const READ_WHOLE: [&str; 3] = [
    // No store is ever deleted or changed, so nobody looks for its blobs by it.
    "blobs.blobs_store_id_fkey",
    "dropped_blobs.dropped_blobs_store_id_fkey",
    // Its index is for private spaces alone. Only those have an owner, but Postgres does not conclude that from
    // the check, so it reads all spaces when a member leaves. There are few of them.
    "spaces.spaces_owner_fkey",
];

/// Foreign keys whose rows no index finds. An index finds them if it begins with all columns of the key, in any
/// order, or with one of them that is not `workspace_id`, which alone says little, or with `workspace_id` and one
/// of the others (`ai_sources_turn_fkey`: its rows are found by their turn, in the primary key). And it has to
/// hold every row that can point somewhere: all rows, or all in which a column of the key is not null. An index
/// for the rows that are not deleted, for one, does not find the others.
pub(crate) async fn key_without_index(pool: &PgPool) -> Result<Vec<String>> {
    let keys: Vec<(String, String)> = sqlx::query_as(
        "SELECT k.conrelid::regclass::text, k.conname::text
           FROM pg_constraint k
          WHERE k.contype = 'f' AND k.connamespace = 'public'::regnamespace
            AND NOT EXISTS (
              SELECT 1 FROM pg_index i
               WHERE i.indrelid = k.conrelid AND i.indisvalid
                 AND ((i.indkey::int2[])[0:cardinality(k.conkey) - 1] @> k.conkey
                      OR (i.indnkeyatts >= 2 AND i.indkey[0] = ANY (k.conkey) AND i.indkey[1] = ANY (k.conkey))
                      OR EXISTS (
                        SELECT 1 FROM pg_attribute a
                         WHERE a.attrelid = k.conrelid AND a.attnum = i.indkey[0]
                           AND a.attnum = ANY (k.conkey) AND a.attname <> 'workspace_id'))
                 AND (i.indpred IS NULL OR EXISTS (
                        SELECT 1 FROM pg_attribute a
                         WHERE a.attrelid = k.conrelid AND a.attnum = ANY (k.conkey)
                           AND pg_get_expr(i.indpred, i.indrelid) = format('(%I IS NOT NULL)', a.attname))))
          ORDER BY 1, 2",
    )
    .fetch_all(pool)
    .await?;
    let mut problems = Vec::new();
    let mut borne = Vec::new();
    for (table, key) in keys {
        let name = format!("{table}.{key}");
        if READ_WHOLE.contains(&name.as_str()) {
            borne.push(name);
        } else {
            problems.push(format!("{table}: no index finds the rows of {key}"));
        }
    }
    let found = READ_WHOLE
        .iter()
        .filter(|key| !borne.iter().any(|it| it == *key));
    problems.extend(
        found.map(|key| format!("{key}: an index finds its rows now, so take it off the list")),
    );
    Ok(problems)
}
