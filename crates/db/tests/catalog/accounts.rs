//! What goes with an account. The row of a deleted one stays, so nothing goes by a foreign key: somebody has to decide about
//! each table, and `crates/db/src/identity/deleting.rs` does what is said here.

use anyhow::Result;
use zettel_test_support::TestDb;

/// Every key that would delete rows with an account.
const DECIDED: [&str; 12] = [
    // Numbers of days, which a clean-up takes.
    "ai_usage.user_id",
    // The names of changes, which are hashes and go after a day.
    "done_changes.user_id",
    "identities.user_id: deleted",
    "link_preview_use.user_id",
    "password_resets.user_id: deleted",
    // Somebody else's page says that it is about them. It shows a deleted person.
    "property_values.person_id",
    "public_links.kept_by: deleted",
    "sessions.user_id: deleted",
    "sso_attempts.user_id: deleted",
    // As long as the list of the provider has the person, who would get a new account otherwise.
    "sso_disconnected.user_id: deleted",
    "sso_given_up.user_id: deleted",
    "sso_pending_links.user_id: deleted",
];

#[tokio::test]
async fn what_goes_with_an_account_is_decided() -> Result<()> {
    let db = TestDb::new().await?;
    let found: Vec<String> = sqlx::query_scalar(
        "SELECT k.conrelid::regclass::text || '.' || a.attname
           FROM pg_constraint k JOIN pg_attribute a ON a.attrelid = k.conrelid AND a.attnum = k.conkey[1]
          WHERE k.contype = 'f' AND k.confrelid = 'users'::regclass AND k.confdeltype = 'c' ORDER BY 1",
    )
    .fetch_all(db.pool())
    .await?;
    let decided = DECIDED.map(|it| it.split(':').next().unwrap_or(it));
    assert_eq!(found, decided);
    db.close().await
}
