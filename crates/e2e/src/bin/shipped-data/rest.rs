//! What no route and no fixture can leave in the database, written with SQL once the server is off. Each statement
//! says why nothing else can make its rows.

use anyhow::{Result, ensure};
use zettel_e2e::{Stage, shipped};
use zettel_test_support::fixtures::ISSUER;

use crate::things::DROPPED_FILE;

/// The data is read for years, and a session or a token that is over by then lets nobody in. No server gives one
/// that lasts so long.
const LASTING_SESSIONS: &str =
    "UPDATE sessions SET expires_at = '2100-01-01', last_seen_at = '2100-01-01'";
const LASTING_TOKENS: &str = "UPDATE api_tokens SET expires_at = '2100-01-01'";

/// A server makes the secret of a public link itself. The link without a name that the owner made gets the hash of
/// a secret that the test knows, and is the same link otherwise. What the server sealed is the address that it made,
/// which opens nothing any more: it goes, and the link is one whose address nobody kept, as every link was once.
const KNOWN_LINK: &str = "UPDATE public_links
        SET secret_sha256 = sha256(convert_to($1, 'UTF8')), address_sealed = NULL
      WHERE name IS NULL";

/// A file is taken away with its bytes still there, as a server leaves them that is killed between the two: it
/// deletes them a moment later, so no running one can be caught with them. The trigger of the schema notes the blob
/// that is gone, as it does for the server.
const DROPPED_FILE_ROW: &str = "DELETE FROM files WHERE name = $1";
const DROPPED_BLOB: &str = "DELETE FROM blobs b WHERE state = 'ready' AND NOT EXISTS
       (SELECT 1 FROM files f WHERE f.workspace_id = b.workspace_id AND f.blob_id = b.id)";

/// Runs all of it. A statement that changes nothing has lost what it was for.
pub(crate) async fn write(stage: &Stage) -> Result<()> {
    let db = &stage.db;
    let link = shipped::link();
    let changes: [(&'static str, &[&str]); 5] = [
        (LASTING_SESSIONS, &[]),
        (LASTING_TOKENS, &[]),
        (KNOWN_LINK, &[link.expose()]),
        (DROPPED_FILE_ROW, &[DROPPED_FILE]),
        (DROPPED_BLOB, &[]),
    ];
    for (sql, values) in changes {
        ensure!(db.run(sql, values).await? > 0, "it changed nothing: {sql}");
    }
    // An account that is connected to a provider elsewhere, and is in the middle of being connected once more:
    // the provider of this server is gone with it, and would have to be asked by a browser that stops halfway.
    let guest = &stage.world.a.guest;
    guest.connect(db.pool(), ISSUER, Some("admins")).await?;
    guest.began_at(db.pool(), ISSUER).await?;
    guest.is_connecting(db.pool(), ISSUER).await
}
