//! The migrated template database every test clones.

use anyhow::Context as _;
use sqlx::migrate::Migrator;
use sqlx::postgres::PgConnectOptions;
use sqlx::{AssertSqlSafe, Connection as _, Executor as _, PgConnection};

use crate::DbName;

/// The workspace's `migrations/`, the same folder `zettel-db` embeds.
/// Embedded here too so this crate does not depend on the code it tests.
pub static MIGRATOR: Migrator = sqlx::migrate!("../../migrations");

/// The version of every migration, oldest first, and its checksum as `sha384sum` writes it.
pub fn migrations() -> impl Iterator<Item = (i64, String)> {
    let all = MIGRATOR.iter();
    all.map(|migration| (migration.version, hex::encode(&*migration.checksum)))
}

/// Name of the template database.
pub const TEMPLATE_DB: &str = "zettel_template";

/// (Re)creates [`TEMPLATE_DB`] from scratch, applies [`MIGRATOR`], and marks it
/// a template that nobody may connect to.
///
/// `admin` must point at a maintenance database (not the template) as a role
/// that may create databases.
///
/// # Errors
///
/// Fails if the server is unreachable, a migration fails, or the role lacks
/// the privileges.
pub async fn build_template(admin: &PgConnectOptions) -> anyhow::Result<()> {
    let template = DbName::new(TEMPLATE_DB).context("TEMPLATE_DB is a valid name")?;
    let mut conn = PgConnection::connect_with(admin)
        .await
        .context("connecting to the admin database")?;

    // A template cannot be dropped, so clear the flag first. Rebuilding every
    // run (rather than reusing a template whose migrations may be stale) costs
    // tens of milliseconds.
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)")
            .bind(template.as_str())
            .fetch_one(&mut conn)
            .await?;
    if exists {
        ddl(
            &mut conn,
            format!("ALTER DATABASE {template} WITH IS_TEMPLATE false"),
        )
        .await?;
        ddl(&mut conn, format!("DROP DATABASE {template} WITH (FORCE)")).await?;
    }
    ddl(&mut conn, format!("CREATE DATABASE {template}")).await?;

    let mut migrate_conn = PgConnection::connect_with(&admin.clone().database(template.as_str()))
        .await
        .context("connecting to the template database")?;
    MIGRATOR
        .run(&mut migrate_conn)
        .await
        .context("migrating the template database")?;
    migrate_conn.close().await?;

    // `CREATE DATABASE ... TEMPLATE` refuses a source with open connections.
    // Ours is closed; terminate any straggler, then forbid new ones for good.
    sqlx::query("SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = $1")
        .bind(template.as_str())
        .execute(&mut conn)
        .await?;
    ddl(
        &mut conn,
        format!("ALTER DATABASE {template} WITH ALLOW_CONNECTIONS false IS_TEMPLATE true"),
    )
    .await?;
    conn.close().await?;
    Ok(())
}

/// Runs one DDL statement built from a [`DbName`]. Such statements take no
/// bind parameters, and the name's charset makes formatting it in safe.
pub(crate) async fn ddl(conn: &mut PgConnection, sql: String) -> anyhow::Result<()> {
    conn.execute(sqlx::raw_sql(AssertSqlSafe(sql.clone())))
        .await
        .with_context(|| format!("running `{sql}`"))?;
    Ok(())
}
