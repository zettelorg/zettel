//! What the server has sealed, by column. When its secret key is changed it goes through all of these
//! (`crates/server/src/sealing.rs`), and says then that the old key can go. A column that is not looked at would be lost with it.

use std::collections::BTreeSet;

use anyhow::Result;
use zettel_test_support::TestDb;

const KEYS: &str = include_str!("../../src/assistant/sealed.rs");
const ADDRESSES: &str = include_str!("../../src/public/address.rs");
const TOKENS: &str = include_str!("../../src/sso/asking/stored.rs");

/// Each column with sealed bytes: the function that reads all of it, the one that stores it again, and where they are.
const SEALED: [(&str, &str, &str, &str); 5] = [
    (
        "ai_connections.key_sealed",
        "sealed_ai_keys",
        "store_ai_key_again",
        KEYS,
    ),
    (
        "public_links.address_sealed",
        "inspect_link_addresses",
        "store_link_address_again",
        ADDRESSES,
    ),
    (
        "sso_app_sign_ins.refresh_sealed",
        "stored_refresh_tokens",
        "store_token_again",
        TOKENS,
    ),
    (
        "sso_pending_links.refresh_sealed",
        "stored_refresh_tokens",
        "store_token_again",
        TOKENS,
    ),
    (
        "sso_refresh_tokens.sealed",
        "stored_refresh_tokens",
        "store_token_again",
        TOKENS,
    ),
];

/// Every other column of bytes: hashes, pieces of files and of texts, and what is no secret. One with a secret that the server has
/// to read again belongs above.
const NOT_SEALED: [&str; 39] = [
    "api_tokens.token_sha256",
    "blob_chunks.data",
    "blobs.sha256",
    "done_changes.key_sha256",
    "done_changes.request_sha256",
    "instance_settings.setup_token_sha256",
    "invites.token_sha256",
    "link_previews.href_sha256",
    "meaning_done.made_by",
    "meaning_models.sample",
    "page_doc.snapshot",
    "page_doc.snapshot_sha256",
    "page_doc_damaged.snapshot",
    "page_doc_unseen.after_block_id",
    "page_doc_unseen.block_id",
    "page_doc_unseen.element",
    "page_doc_unseen.text",
    "page_doc_update.data",
    "page_meaning.made_by",
    "page_meaning.of_comments",
    "page_meaning.of_text",
    "page_projection.web_links",
    "password_resets.token_sha256",
    "public_links.secret_sha256",
    "scim_access.old_token_sha256",
    "scim_access.token_sha256",
    "secret_keys.id",
    "sessions.token_sha256",
    "sso_app_sign_ins.challenge",
    "sso_app_sign_ins.code_sha256",
    "sso_app_sign_ins.secret_sha256",
    "sso_app_sign_ins.state",
    "sso_attempts.app_challenge",
    "sso_attempts.app_state",
    "sso_attempts.invite_sha256",
    "sso_attempts.password_sha256",
    "sso_attempts.state_sha256",
    "sso_pending_links.password_sha256",
    "sso_pending_links.secret_sha256",
];

#[tokio::test]
async fn every_sealed_column_is_on_the_way_to_another_key() -> Result<()> {
    let db = TestDb::new().await?;
    let columns = "SELECT table_name || '.' || column_name FROM information_schema.columns
                    WHERE table_schema = 'public' AND udt_name IN ('bytea', '_bytea')
                      AND table_name <> '_sqlx_migrations'";
    let found = db.texts(columns, &[]).await?;
    let found: BTreeSet<String> = found.into_iter().flatten().collect();
    let sealed = SEALED.map(|(column, ..)| column);
    let listed = sealed.into_iter().chain(NOT_SEALED).map(str::to_owned);
    assert_eq!(found, listed.collect());
    for (column, reads, stores, source) in SEALED {
        let (table, name) = column.split_once('.').unwrap();
        for function in [reads, stores] {
            let (_, after) = source.split_once(&format!("fn {function}(")).unwrap();
            let body = after.split("\n    }\n").next().unwrap();
            assert!(
                body.contains(table) && body.contains(name),
                "{function} does not name {column}"
            );
        }
    }
    db.close().await
}
