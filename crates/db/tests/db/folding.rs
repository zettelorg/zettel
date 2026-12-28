//! Texts are folded by two rules. `zettel_text` folds words to find them: in search and in the names of tags.
//! Postgres folds what a filter of a database compares and sorts (`folded`, `sort_key` and the column
//! `folded_value`), because the filter runs there. The two differ, so what one of them folded must never be
//! compared with what the other folded. Rust cannot tell one folded text from another in a statement, so this
//! reads the sources: a file with a statement that folds by Postgres takes nothing from `zettel_text`.

use anyhow::Result;
use zettel_test_support::TestDb;

use crate::doors::sources;

/// What a statement says when Postgres folds, or has folded, a text.
const BY_POSTGRES: [&str; 3] = ["folded(", "sort_key(", "folded_value"];

/// What a file says when it has a text that `zettel_text` folded.
const BY_THE_SERVER: &str = "zettel_text";

#[test]
fn no_file_folds_by_both_rules() -> Result<()> {
    let sources = sources()?;
    let by_the_server = sources
        .iter()
        .filter(|(_, code)| code.contains(BY_THE_SERVER));
    assert!(by_the_server.count() > 0, "nothing was read");
    let both: Vec<_> = sources
        .iter()
        .filter(|(_, code)| BY_POSTGRES.iter().any(|sign| code.contains(sign)))
        .filter(|(_, code)| code.contains(BY_THE_SERVER))
        .map(|(name, _)| name.as_str())
        .collect();
    assert!(
        both.is_empty(),
        "these fold by Postgres and by zettel_text, and could compare one with the other: {both:?}"
    );
    Ok(())
}

/// What differs in case, in accents or in the way a letter is written is the same text to a filter.
#[tokio::test]
async fn postgres_folds_case_accents_and_the_ways_to_write_a_letter() -> Result<()> {
    let db = TestDb::new().await?;
    for (written, folded) in [
        ("Crème BRÛLÉE", "creme brulee"),
        ("Straße", "strasse"),
        ("İstanbul", "istanbul"),
        ("ﬁn Ⅳ", "fin iv"),
        // Capitals only once the letter is taken apart.
        ("ℌ ㎑ ℡", "h khz tel"),
    ] {
        let found = db.texts("SELECT folded($1)", &[written]).await?;
        assert_eq!(found, [Some(folded.to_owned())], "{written}");
        // What is folded stays as it is.
        let again = db.texts("SELECT folded(folded($1))", &[written]).await?;
        assert_eq!(again, found, "{written}");
        let key = db.texts("SELECT sort_key($1)", &[written]).await?;
        assert_eq!(key, found, "{written}");
    }
    db.close().await
}

/// The signs are the ones that the migrations have: a function of another name would not be seen here.
#[test]
fn the_signs_are_what_postgres_has() -> Result<()> {
    let migrations = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    let mut all = String::new();
    for entry in std::fs::read_dir(migrations)? {
        all.push_str(&std::fs::read_to_string(entry?.path())?);
    }
    for made in [
        "FUNCTION folded(",
        "FUNCTION sort_key(",
        "COLUMN folded_value",
    ] {
        assert!(all.contains(made), "no migration has `{made}`");
    }
    Ok(())
}
