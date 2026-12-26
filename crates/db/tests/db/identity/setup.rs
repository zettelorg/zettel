//! Claiming the server.

use anyhow::Result;
use zettel_api::SetupToken;
use zettel_db::{SecretHash, SetupState};
use zettel_test_support::TestDb;

use crate::support::handle;

#[tokio::test]
async fn a_new_setup_token_replaces_the_old_one_until_somebody_claims_the_server() -> Result<()> {
    let test_db = TestDb::new().await?;
    let db = handle(&test_db);
    let stored = "SELECT encode(setup_token_sha256, 'hex') FROM instance_settings";
    let mut seen = Vec::new();
    for random in [[1; 32], [2; 32]] {
        let token = SecretHash::of(&SetupToken::from_bytes(&random));
        assert_eq!(db.replace_setup_token(&token).await?, SetupState::Unclaimed);
        seen.extend(test_db.texts(stored, &[]).await?);
    }
    seen.dedup();
    assert_eq!(seen.len(), 2, "{seen:?}");

    let claim = "UPDATE instance_settings SET claimed_at = now(), setup_token_sha256 = NULL";
    test_db.run(claim, &[]).await?;
    let late = SecretHash::of(&SetupToken::from_bytes(&[3; 32]));
    assert_eq!(db.replace_setup_token(&late).await?, SetupState::Claimed);
    assert_eq!(test_db.texts(stored, &[]).await?, [None]);
    test_db.close().await
}
