//! What no route and no fixture can leave in the database, written with SQL once the server is off. Each statement
//! says why nothing else can make its rows.

use anyhow::{Result, ensure};
use zettel_e2e::{Stage, shipped};
use zettel_test_support::fixtures::ISSUER;

use crate::people::FINN;
use crate::things::DROPPED_FILE;

/// The data is read for years, and a session or a token that is over by then lets nobody in. No server gives one
/// that lasts so long.
const LASTING_SESSIONS: &str =
    "UPDATE sessions SET expires_at = '2100-01-01', last_seen_at = '2100-01-01'";
const LASTING_TOKENS: &str = "UPDATE api_tokens SET expires_at = '2100-01-01'";

/// A server deletes a notification after 180 days, and the test looks for these for longer.
const LASTING_NOTIFICATIONS: &str = "UPDATE notifications SET created_at = '2100-01-01'";

/// An option that was deleted, and what somebody took out of a value, can be put back for 30 days, and what programs did is
/// listed for 90. The test looks for these for longer.
const LASTING_OPTIONS: &str = "UPDATE deleted_options SET deleted_at = '2100-01-01'";
const LASTING_TAKEN: &str = "UPDATE taken_values SET taken_at = '2100-01-01'";
const LASTING_ACTIVITY: &str = "UPDATE token_activity SET at = '2100-01-01'";

/// What a deleted account left behind goes for good after 30 days: what is in the trash of its private space, and the workspace
/// that had nobody else in it.
const LASTING_PRIVATE: &str = "UPDATE spaces SET goes_at = '2100-01-01' WHERE goes_at IS NOT NULL";
const LASTING_ALONE: &str =
    "UPDATE workspaces SET goes_at = '2100-01-01' WHERE goes_at IS NOT NULL";

/// The guest is mentioned in the plan, which is closed to them. For a week the server waits for somebody to let them in, and
/// here it waits for longer.
const LASTING_MENTIONS: &str =
    "UPDATE page_mentions SET due_at = '2100-01-01', waits_until = '2100-01-01'
      WHERE state = 'waiting' AND stands";

/// A tag was given another name, and search is to read its pages again: the server does that a moment later, and was killed
/// between the two. No running one can be caught with it.
const SEARCHED_AGAIN: &str = "INSERT INTO search_again (workspace_id, pages)
       SELECT v.workspace_id, array_agg(v.page_id) FROM property_values v
         JOIN property_options o ON o.workspace_id = v.workspace_id AND o.id = v.option_id AND o.name = $1
        GROUP BY v.workspace_id";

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

/// Somebody connects the account that they have always had, where the list of the provider had made another one for
/// them (`crates/db/src/sso/given_up.rs`). That one is disabled at once, and leaves its workspaces a moment later: the
/// server was killed between the two.
const GIVEN_UP: &str = "WITH unused AS (UPDATE users SET disabled_at = now() WHERE email = $1 RETURNING id),
       own AS (SELECT id FROM users WHERE email = $2),
       moved AS (UPDATE identities SET user_id = (SELECT id FROM own), name = NULL, made_by_list = FALSE
                  WHERE user_id = (SELECT id FROM unused))
       INSERT INTO sso_given_up (user_id, for_user_id) SELECT unused.id, own.id FROM unused, own";

/// A thread about words of a page was deleted, and its mark is still in the text: the server takes it off a moment
/// later, and was killed before. Here the words are gone as well, so the next server finds nothing to take off.
const MARK_LEFT: &str =
    "INSERT INTO comment_marks_left (workspace_id, page_id, thread_id, deleted_by)
       SELECT workspace_id, page_id, uuidv7(), $2::uuid FROM page_doc WHERE page_id = $1::uuid";

/// A server that has this data goes on with the pages that the model of the admin has not read. Where that model was, another
/// program of this machine can be by then, so it is where none ever is.
const NOBODY_THERE: &str = "UPDATE ai_connections
        SET address = replace(address, origin, 'http://127.0.0.1:9'), origin = 'http://127.0.0.1:9' WHERE name = $1";

/// Runs all of it. A statement that changes nothing has lost what it was for.
pub(crate) async fn write(stage: &Stage) -> Result<()> {
    let db = &stage.db;
    let link = shipped::link();
    let plan = stage.pages.root.0.to_string();
    let (owner, member) = (stage.world.a.owner.id.0.to_string(), &stage.world.a.member);
    let changes: [(&'static str, &[&str]); 16] = [
        (LASTING_SESSIONS, &[]),
        (LASTING_TOKENS, &[]),
        (LASTING_NOTIFICATIONS, &[]),
        (LASTING_OPTIONS, &[]),
        (LASTING_TAKEN, &[]),
        (LASTING_ACTIVITY, &[]),
        (LASTING_PRIVATE, &[]),
        (LASTING_ALONE, &[]),
        (LASTING_MENTIONS, &[]),
        (SEARCHED_AGAIN, &[shipped::TAG]),
        (KNOWN_LINK, &[link.expose()]),
        (DROPPED_FILE_ROW, &[DROPPED_FILE]),
        (DROPPED_BLOB, &[]),
        (GIVEN_UP, &[FINN, &member.email]),
        (MARK_LEFT, &[&plan, &owner]),
        (NOBODY_THERE, &[shipped::AT_HOME]),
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
