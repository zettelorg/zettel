//! Texts are folded by two rules. `zettel_text` folds words to find them: in search and in the names of tags.
//! Postgres folds what a filter of a database compares and sorts (`folded`, `sort_key` and the column
//! `folded_value`), because the filter runs there. The two differ, so what one of them folded must never be
//! compared with what the other folded. Rust cannot tell one folded text from another in a statement, so this
//! reads the sources: a file with a statement that folds by Postgres takes nothing from `zettel_text`.

use anyhow::Result;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{DatabaseWorld, Databases, PageWorld, Stored};

use crate::doors::sources;
use crate::support::world;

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

/// What a statement says when it asks whether what was folded is there at all.
const ASKS_WHETHER_FOLDED: [&str; 4] = [
    "folded_value = ''",
    "folded_value <> ''",
    "folded_value != ''",
    "folded_value IS",
];

/// A text of marks alone folds to nothing and is a value all the same. Whether a page has a text is asked of
/// the row of the value, and never of what is folded.
#[test]
fn no_statement_asks_whether_a_folded_text_is_empty() -> Result<()> {
    let asking: Vec<_> = sources()?
        .into_iter()
        .filter(|(_, code)| ASKS_WHETHER_FOLDED.iter().any(|sign| code.contains(sign)))
        .map(|(name, _)| name)
        .collect();
    assert!(asking.is_empty(), "{asking:?}");
    Ok(())
}

#[tokio::test]
async fn a_text_of_marks_alone_is_a_value() -> Result<()> {
    let (db, world, _) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let made = DatabaseWorld::create(&db, &world.a, &pages).await?;
    let make = Databases::new(&db, &world.a);
    make.value(made.beds, made.notes, Stored::Text("\u{301}\u{308}"))
        .await?;
    let stored =
        "SELECT char_length(text_value)::text || ' and ' || char_length(folded_value)::text
                    FROM property_values WHERE page_id = $1::uuid AND property_id = $2::uuid";
    let (page, property) = (made.beds.0.to_string(), made.notes.0.to_string());
    let lengths = db.texts(stored, &[&page, &property]).await?;
    assert_eq!(lengths, [Some("2 and 0".to_owned())]);
    db.close().await
}

/// Texts that are one to a filter: Unicode composes a letter of them of a letter and a mark.
const ONE: [(&str, &str); 5] = [
    ("край", "краи"),
    ("їжак", "іжак"),
    ("Ångström", "angstrom"),
    ("Việt Nam", "viet nam"),
    ("ΆΛΦΑ", "αλφα"),
];

/// Texts that are two: `ø`, `ł`, `đ` and `æ` are letters of their own, and no table of ours says otherwise.
const APART: [(&str, &str); 4] = [
    ("Øl", "ol"),
    ("Łódź", "Lodz"),
    ("Đà Nẵng", "Da Nang"),
    ("Æther", "Aether"),
];

/// What `folded` holds equal is decided, and what it made is stored: this fails before a change of it ships.
#[tokio::test]
async fn which_texts_are_one_to_a_filter_is_decided() -> Result<()> {
    let db = TestDb::new().await?;
    let same =
        "SELECT (folded($1) = folded($2))::text || ' ' || (sort_key($1) = sort_key($2))::text";
    for (pairs, expected) in [(&ONE[..], "true true"), (&APART[..], "false false")] {
        for (left, right) in pairs {
            for (first, second) in [(left, right), (right, left)] {
                let found = db.texts(same, &[first, second]).await?;
                assert_eq!(found, [Some(expected.to_owned())], "{first} and {second}");
            }
        }
    }
    db.close().await
}

/// What differs in case, in a mark that is set on a letter or in the way a letter is written is the same text
/// to a filter.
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
