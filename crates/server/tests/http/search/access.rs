//! Nobody learns anything about a page that they cannot open: not by what is found, and not by anything else that is
//! sent. The database can take a page away before the index hears of it; that is tested beside the code
//! (`search/stale_tests.rs`), where the index can be stopped.

use anyhow::{Context as _, Result};
use axum::body::Bytes;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{PageId, SearchCertainty, SearchCursor, SearchPlace, SearchRank, TokenScope};
use zettel_test_support::fixtures::Actor;

use super::{Library, query, with};
use crate::support::App;
use crate::tenancy::{send_with_token, uri};

/// Words of the pages that somebody can read, how they begin, and how somebody misspells them; and the same of
/// words that are only on hidden pages.
const WORDS: [&str; 12] = [
    "harbour",
    "garden",
    "soup",
    "budget",
    "winter",
    "notes",
    "marigold",
    "zinnia",
    "salaries",
    "lighthouse",
    "plan",
    "minutes",
];

/// A hundred searches and more: every word, its beginnings, a letter wrong, and two words together.
fn searches() -> Vec<Value> {
    let mut texts: Vec<String> = Vec::new();
    for (word, next) in WORDS.iter().zip(WORDS.iter().cycle().skip(5)) {
        texts.extend(
            (1..=word.len())
                .filter(|end| end % 2 == 1)
                .map(|end| word[..end].to_owned()),
        );
        texts.push(format!("{}x{}", &word[..2], &word[3..]));
        texts.push(format!("{word} {next}"));
        texts.push(format!("{word} {next} nowhere else"));
        texts.push(format!("\"{word}\" -{next}"));
    }
    let first = SearchCursor::from(SearchPlace {
        // A page loses a little of its score with time, so all are asked as of one moment.
        as_of: time::OffsetDateTime::now_utc().unix_timestamp(),
        rank: SearchRank::Best {
            certainty: SearchCertainty::Complete,
            score: 1e9,
        },
        page_id: PageId(uuid::Uuid::nil()),
    });
    let mut all: Vec<Value> = texts
        .iter()
        .map(|text| with(query(text), &json!({ "after": first })))
        .collect();
    for sort in [
        "edited_newest",
        "edited_oldest",
        "created_newest",
        "created_oldest",
    ] {
        all.push(with(query(""), &json!({ "sort": sort })));
        all.push(with(query("garden"), &json!({ "sort": sort })));
    }
    all
}

/// All that `who` is sent, byte for byte.
async fn answers(library: &Library, app: &App, who: &Asks<'_>) -> Result<Vec<Bytes>> {
    let at = uri(&library.world.a, "/search");
    let mut answers = Vec::new();
    for search in searches() {
        let answer = match who {
            Asks::Person(person) => {
                crate::tenancy::send(app, person, Method::POST, &at, search).await?
            }
            Asks::Program(token) => send_with_token(app, token, Method::POST, &at, search).await?,
        };
        assert_eq!(answer.status, StatusCode::OK);
        answers.push(answer.body);
    }
    Ok(answers)
}

enum Asks<'a> {
    Person(&'a Actor),
    Program(String),
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_hidden_page_changes_no_byte_of_any_answer() -> Result<()> {
    let library = Library::new().await?;
    let (a, p) = (&library.world.a, &library.pages);
    let own = p.private.top();
    for (title, text) in [
        (
            "Garden",
            "The garden needs water in winter. The harbour is far.",
        ),
        ("Soup of the day", "Soup with garden herbs"),
        (
            "Harbour walk",
            "Along the harbour to the garden, then soup.",
        ),
    ] {
        library.page(p.team.top(), title, &[text]).await?;
    }
    let secret = a
        .space_token(&library.db, &a.member, TokenScope::Read, p.team.id)
        .await?;
    let everybody = [
        Asks::Person(&a.member),
        Asks::Person(&a.guest),
        Asks::Program(secret),
    ];
    let mut before = Vec::new();
    for who in &everybody {
        before.push(answers(&library, &library.app, who).await?);
    }

    // Pages of the owner alone, and of the admin alone. The last ones are also hidden from the program.
    for (parent, title, text) in [
        (
            p.empty.top(),
            "Marigold",
            "marigold marigold garden harbour soup",
        ),
        (
            p.empty.top(),
            "Harbor gardne",
            "harbor harbor gardne soop zinnia",
        ),
        (
            p.closed.top(),
            "Garden",
            "The garden needs water in winter. The harbour is far.",
        ),
        (
            p.closed.top(),
            "",
            "budget winter lighthouse minutes plan notes garden",
        ),
    ] {
        for _ in 0..8 {
            library.page(parent, title, &[text]).await?;
        }
    }
    // One index that was open all the time and is told, and one that is new.
    let owner = &a.owner;
    let made = json!({ "parent": { "in": "space", "space_id": p.empty.id }, "order": { "to": "last" },
                       "title": "Zinnia", "icon": null });
    library.act(owner, Method::POST, "/pages", made).await?;
    library
        .until(owner, &query("zinnia"), |answer| !answer.hits.is_empty())
        .await?;
    for app in [&library.app, &App::new(&library.db)] {
        for (who, before) in everybody.iter().zip(&before) {
            let after = answers(&library, app, who).await?;
            for ((after, before), search) in after.iter().zip(before).zip(searches()) {
                let shown = String::from_utf8_lossy(after);
                assert_eq!(after, before, "{search}: {shown}");
            }
        }
    }
    // It would prove nothing if the pages were not there, or changed nothing for those who read them.
    let seen = answers(&library, &App::new(&library.db), &Asks::Person(owner)).await?;
    let same = seen
        .iter()
        .zip(&before[0])
        .filter(|(one, other)| one == other);
    assert!(same.count() < seen.len() / 2);

    // Somebody's own pages are theirs: the program for one space, and the guest, learn nothing of them either.
    library
        .page(own, "Lighthouse", &["marigold garden"])
        .await?;
    let found = App::new(&library.db);
    for (who, before) in everybody.iter().zip(&before).skip(1) {
        assert!(answers(&library, &found, who).await? == *before);
    }
    let mine = answers(&library, &found, &everybody[0]).await?;
    let is_there = mine
        .iter()
        .any(|body| String::from_utf8_lossy(body).contains("Lighthouse"));
    is_there
        .then_some(())
        .context("the member does not find her own page")?;
    library.close().await
}
