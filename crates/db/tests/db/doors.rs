//! There is one way to a transaction for what somebody asks for, and it asks in whose name (`Open::begin`). Rust cannot hold everybody to it:
//! whoever has the pool can begin a transaction, change something without one, or say that there is nobody. So
//! this reads the sources and has a list of each. Adding a line is a decision that a review sees.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context as _, Result};

/// The files of Rust below `root` without their tests, by their path below `named_from`. One is left out only
/// if it is certainly a test: one more that is read is a test that fails, one fewer is a rule with a hole.
fn sources_below(root: &Path, named_from: &Path) -> Result<Vec<(String, String)>> {
    let mut open = vec![root.to_path_buf()];
    let mut found = Vec::new();
    while let Some(at) = open.pop() {
        for entry in fs::read_dir(&at)? {
            let path = entry?.path();
            let name = path
                .strip_prefix(named_from)?
                .to_string_lossy()
                .into_owned();
            if path.is_dir() {
                open.push(path);
            } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
                let text = fs::read_to_string(&path).with_context(|| name.clone())?;
                let code = text.split("\nmod tests {").next().unwrap_or_default();
                let code = code
                    .lines()
                    .filter(|line| !line.trim_start().starts_with("//"));
                found.push((name, code.collect::<Vec<_>>().join("\n")));
            }
        }
    }
    Ok(found)
}

/// The files of this crate without their tests, by their path in `src/`.
pub(crate) fn sources() -> Result<Vec<(String, String)>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let found = sources_below(&root, &root)?;
    assert!(found.len() > 60, "too few files: {}", found.len());
    Ok(found)
}

/// The same of every crate, by their path in `crates/`. The tests of a crate that are beside its `src/` are
/// not among them.
pub(crate) fn sources_of_all() -> Result<Vec<(String, String)>> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .context("a crate is in a folder")?;
    let mut found = Vec::new();
    for entry in fs::read_dir(crates)? {
        let src = entry?.path().join("src");
        if src.is_dir() {
            found.extend(sources_below(&src, crates)?);
        }
    }
    assert!(found.len() > 600, "too few files: {}", found.len());
    Ok(found)
}

/// Each function of a file by its name, up to where the next one begins.
fn functions(code: &str) -> impl Iterator<Item = (&str, &str)> {
    code.split("fn ").skip(1).map(|text| {
        let end = text.find(|c: char| !c.is_alphanumeric() && c != '_');
        (&text[..end.unwrap_or(text.len())], text)
    })
}

fn set<const N: usize>(lines: [&str; N]) -> BTreeSet<String> {
    lines.map(str::to_owned).into()
}

#[test]
fn a_transaction_begins_in_one_place() -> Result<()> {
    let begins = |code: &str| {
        let ways = [
            ".begin(",
            ".begin_with(",
            ".try_begin(",
            "\"BEGIN",
            "\"START TRANSACTION",
        ];
        ways.iter().any(|way| code.contains(way))
    };
    let mut found = BTreeSet::new();
    for (name, code) in sources()? {
        for (function, _) in functions(&code).filter(|(_, text)| begins(text)) {
            found.insert(format!("{name}: {function}"));
        }
    }
    let listed = set([
        "write/commit.rs: begin",
        // Only reads.
        "one_moment.rs: one_moment",
        // What is on pages, by the server itself: it stores what a room has taken, or what follows from it.
        // Nobody asks for one of these by a request. The names of edits are stored with them: see `once/edits.rs`.
        "body/cleanup.rs: clean_log",
        "body/looking.rs: begin_with_nothing_typed",
        "body/revisions.rs: capture_revision_now",
        "body/revisions.rs: forget_revision",
        "body/save.rs: write_batches",
        "body/sessions.rs: require_sessions",
        "body/snapshot.rs: store_snapshot_now",
        "body/start_over.rs: keep_damaged",
        "body/thinning.rs: thin_versions",
        "body/writer.rs: announce",
        // Removes what somebody has deleted before, in a transaction of `Db::write_in`.
        "removal.rs: step",
    ]);
    assert_eq!(found, listed, "use `Db::write` or `Db::write_in`");
    Ok(())
}

/// What such a transaction stores can be lost with the machine of the database, although its `COMMIT` was answered. So it
/// has nothing in it that somebody has typed or was told is saved.
#[test]
fn whatever_does_not_wait_for_the_copies_of_the_database_is_listed() -> Result<()> {
    let mut found = BTreeSet::new();
    for (name, code) in sources()? {
        for (function, text) in functions(&code) {
            let ways = ["begin_with_nothing_typed(&", "waits_for_nothing!()"];
            if ways.iter().any(|way| text.contains(way)) {
                found.insert(format!("{name}: {function}"));
            }
        }
        let is_elsewhere = code.contains("synchronous_commit");
        if is_elsewhere {
            found.insert(format!("{name}: synchronous_commit"));
        }
    }
    let listed = set([
        // Opening a page: a lock, an empty document, and what the server would find out again.
        "body/damage.rs: mark_damaged",
        "body/open.rs: lock_settled",
        "body/open.rs: make_row",
        "body/open.rs: raise_schema",
        // Notes about who was here, and what programs have read or tried.
        "last_used.rs: write_note",
        "personal.rs: record_visit_once",
        "public/opened.rs: add_opened",
        "tenancy/activity.rs: add_token_reads",
        "tenancy/activity.rs: begin_activity",
        "tenancy/activity.rs: count_refusal",
        "tenancy/activity.rs: forget_activity",
        "tenancy/activity.rs: name_activity",
        "tenancy/activity.rs: store_outcome",
        // The bytes of a file, before the change that makes a file of them. That one waits for them too.
        "files/pg_chunks.rs: insert",
        // Where it is said, and that it is on for everything else.
        "body/looking.rs: synchronous_commit",
        "body/sessions.rs: synchronous_commit",
        "connect.rs: synchronous_commit",
        "write/lasting.rs: synchronous_commit",
    ]);
    assert_eq!(found, listed);
    Ok(())
}

/// Whoever has a `Scope`, a `SessionPrincipal` or an `InstanceAdmin` passes it on instead.
#[test]
fn whoever_says_that_there_is_nobody_is_listed() -> Result<()> {
    let mut found = BTreeSet::new();
    for (name, code) in sources()? {
        for text in code.split("Unnamed::").skip(1) {
            let end = text.find(|c: char| !c.is_alphanumeric());
            found.insert(format!("{name}: {}", &text[..end.unwrap_or(text.len())]));
        }
    }
    let listed = set([
        "identity/resets.rs: Machine",
        "identity/sessions.rs: SigningIn",
        "identity/sessions.rs: SigningOut",
        "imports/job.rs: Machine",
        "imports/links.rs: Machine",
        "imports/over.rs: Machine",
        // Whoever is mentioned in the text of a page is told of it a while after it was written.
        "inbox/telling.rs: Machine",
        "previews/work.rs: Machine",
        "public/ends.rs: Machine",
        "search/again.rs: Machine",
        // Which secret key a server has, at its start.
        "secret_keys.rs: Machine",
        "sso/app.rs: SigningIn",
        "sso/asking/answer.rs: Machine",
        "sso/asking/turn_away.rs: Machine",
        "sso/asking/watch.rs: Machine",
        "sso/attempts.rs: SigningIn",
        "sso/invites.rs: SigningIn",
        "sso/issuer.rs: Machine",
        "sso/links.rs: SigningIn",
        "sso/logout.rs: Machine",
        "sso/rules/apply.rs: SigningIn",
        "sso/rules/give_back.rs: Disconnecting",
        // A program of the provider, with a secret of its own.
        "sso/scim/access.rs: Machine",
        "sso/settle.rs: Machine",
        "sso/sign_in.rs: SigningIn",
        // An account that was deleted, or that nobody has ever used, leaves what it is in.
        "tenancy/leaving.rs: Machine",
        "write/apart.rs: Machine",
    ]);
    assert_eq!(found, listed);
    Ok(())
}

/// Such a transaction must not be the change that somebody asks for, or that one can happen twice.
#[test]
fn whatever_comes_before_a_change_is_listed() -> Result<()> {
    let sources = sources()?.into_iter();
    let found = sources.filter(|(_, code)| code.contains(".beforehand()"));
    let found: BTreeSet<_> = found.map(|(name, _)| name).collect();
    assert_eq!(
        found,
        set([
            // Asking while a provider writes whether help with a text may go on: its beginning was the change.
            "assistant/helping.rs",
            // Asking before each call to a provider, for a question whose beginning was the change.
            "assistant/turns.rs",
            // The thread of a comment about words, which is not there until its mark is stored: that is the
            // change, and the transaction that stores the mark stores its name.
            "comments/place.rs",
            "files/upload.rs",
            "imports/upload.rs",
        ])
    );
    Ok(())
}

/// Such a change has no name, so it has to leave the same behind when it is made twice.
#[test]
fn whatever_is_changed_without_a_transaction_is_listed() -> Result<()> {
    let mut found = BTreeSet::new();
    for (name, code) in sources()? {
        for (function, text) in functions(&code) {
            let on_the_pool = |call: &str| {
                text.split(call).skip(1).any(|after| {
                    let given = after.split(')').next().unwrap_or_default();
                    given.starts_with('&') && given.ends_with("pool")
                })
            };
            let writes = ["INSERT INTO ", "UPDATE ", "DELETE FROM "];
            let writes = writes.iter().any(|verb| text.contains(verb));
            let reads = ["fetch_one(", "fetch_optional(", "fetch_all("];
            if on_the_pool("execute(") || (writes && reads.iter().any(|call| on_the_pool(call))) {
                found.insert(format!("{name}: {function}"));
            }
        }
    }
    let listed = set([
        // The server seals with its present key what one from before has sealed. Each statement names the bytes that it has
        // read: the second one finds others.
        "assistant/sealed.rs: store_ai_key_again",
        "public/address.rs: store_link_address_again",
        "sso/asking/stored.rs: store_token_again",
        // The server ends a question that somebody asked: one statement that finds it running, and the second
        // one finds it ended, whichever of the two it was. At its start it says the same of all that a server
        // before it left running.
        "assistant/turns.rs: end_ai_turn",
        "assistant/turns.rs: fail_ai_turn",
        "assistant/turns.rs: interrupt_ai_turns",
        // What a call to a provider took beforehand is put right once, by a value that only that call has.
        "assistant/usage.rs: settle_ai_usage",
        // That the mark of a deleted thread is off the text of its page, which its room has stored: the second
        // time finds nothing written down.
        "comments/gone.rs: mark_taken_off",
        // A thread about words that were never marked: nobody could read it, and the second time finds none.
        "comments/place.rs: tidy_placings",
        "comments/place.rs: withdraw_thread",
        // The bytes of a file on its way, or of one that is gone. They count for nothing before
        // `finish_upload`, which is the change and has its name.
        "files/incoming.rs: give_up",
        "files/pg_chunks.rs: delete_part",
        "files/pg_chunks.rs: insert",
        // The server at its start, before anybody can ask it for something.
        "identity/setup.rs: replace_setup_token",
        // The server works on an import that somebody has started. It takes it, writes down what it finds, and
        // clears up behind a server that was stopped.
        "imports/analysis.rs: finish_analysis",
        "imports/analysis.rs: finish_listing",
        "imports/analysis.rs: store_import_items",
        "imports/analysis.rs: store_read_notes",
        "imports/job.rs: claim",
        "imports/job.rs: drop_import_leftovers",
        "imports/links.rs: leave_it_at_that",
        "imports/over.rs: drop_old_reports",
        "imports/pages.rs: count_new_pages",
        "imports/record.rs: clear_import_record",
        "imports/upload.rs: end_interrupted_uploads",
        // The server thins what people were told long ago. Nobody asks for it, and the second time finds less.
        // The same for what one writer told somebody, once a thread about words is there.
        "inbox/notify.rs: thin_told_of",
        "inbox/thin.rs: thin_by",
        // What the model before has made, once another one has read everything: the second time there is nothing left of it.
        "meaning/models.rs: end_page_readers",
        "meaning/models.rs: forget_other_page_readers",
        // That a model has read a workspace: the second time it is noted already.
        "meaning/models.rs: note_workspace_done",
        // What a model of the server has made of a page: the second time stores the same, or takes away what is gone.
        "meaning/stored.rs: forget_meanings",
        "meaning/stored.rs: keep_meaning",
        "meaning/stored.rs: store_meaning",
        // When something was used, and a visit: the time of it, once a minute at most.
        "last_used.rs: write_note",
        "personal.rs: record_visit_once",
        // The server takes a preview that somebody has asked for, and counts how often it has begun. It takes a
        // start back that ended because the database was gone: twice, a link has one try more, never one fewer.
        "previews/work.rs: claim_preview",
        "previews/work.rs: give_back_preview",
        // The same for a public link, and how often. Nobody asks for it.
        "public/opened.rs: add_opened",
        // No change: it asks whether Postgres is there.
        "lib.rs: ping",
        // An answer about the desktop app counts once: the second one finds no question. A code that was refused is
        // taken away.
        "sso/app.rs: answer_app_sign_in",
        "sso/app.rs: forget_code",
        // The server asks the sign-in provider about somebody again, and writes down what came of it. Each statement
        // names the token that it asked with: the second one finds another token or none, or nobody who is being asked
        // about, or writes the same again.
        "sso/asking/answer.rs: give_token_up",
        "sso/asking/answer.rs: set_token_aside",
        // At its start a server forgets which tokens the one before it could not open.
        "sso/asking/answer.rs: try_closed_tokens_again",
        "sso/asking/due.rs: ask_about",
        // When the secret of the provider was used, to the minute. Its first use ends the one before, and the second finds
        // that done.
        "sso/scim/access.rs: admit_scim",
        // An account that was given up is in no workspace any more, so nothing is left to be written down about it.
        "sso/given_up.rs: empty_given_up",
        // The server has looked at the rules for somebody. Each names what it has looked at.
        "sso/scim/due.rs: is_due_later",
        "sso/scim/due.rs: was_followed",
        // Asks for a workspace that has something left. What is changed there has a transaction.
        "search/again.rs: read_again_step",
        // Takes a row away. The second one finds none.
        "sso/attempts.rs: take_sso_attempt",
        "sso/links.rs: drop_connection",
        // What is written down about a request by a program, not what it asks for.
        "tenancy/activity.rs: add_token_reads",
        "tenancy/activity.rs: begin_activity",
        "tenancy/activity.rs: count_refusal",
        "tenancy/activity.rs: forget_activity",
        "tenancy/activity.rs: name_activity",
        "tenancy/activity.rs: store_outcome",
    ]);
    assert_eq!(found, listed);
    Ok(())
}
