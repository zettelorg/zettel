//! Pages that say the same in other words, beside what is found by words.

use std::sync::Arc;

use anyhow::{Context as _, Result};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{
    Block, BlockContent, Edge, Emphasis, FoundIn, HeadingLevel, IndexState, Inline, MeaningState,
    PageId, SearchCertainty, SearchHit, SearchReason, SearchResponse, TokenScope,
};
use zettel_db::Db;
use zettel_embed_mock::MockModel;
use zettel_meaning::MOST_PIECES;
use zettel_server::{Cpu, Meaning, Search};
use zettel_test_support::fixtures::{Actor, Bodies, Comments, Tree, paragraph, words};
use zettel_test_support::{Seen, until, until_seen};

use super::{Library, query, with};
use crate::support::App;
use crate::tenancy::{send, uri};

/// A library whose server knows what pages mean.
struct Understood {
    library: Library,
    model: Arc<MockModel>,
    meaning: Meaning,
    /// The same pages on a server that does not.
    without: App,
}

fn model() -> MockModel {
    MockModel::new()
        .same(&["sick", "ill", "unwell"])
        .same(&["car", "automobile"])
}

impl Understood {
    async fn of(library: Library) -> Result<Self> {
        Self::with(library, model()).await
    }

    async fn with(mut library: Library, model: MockModel) -> Result<Self> {
        let db = Db::from_pool(library.db.pool().clone());
        let search = Search::in_memory(db.clone(), Cpu::default());
        let model = Arc::new(model);
        let meaning = Meaning::for_tests(db.clone(), Cpu::default(), Arc::clone(&model) as _);
        let app = App::with_search(&db, &search, &meaning);
        let without = std::mem::replace(&mut library.app, app);
        Ok(Self {
            library,
            model,
            meaning,
            without,
        })
    }

    /// The answer once every page was read.
    async fn ask(&self, who: &Actor, search: &Value) -> Result<SearchResponse> {
        self.settle().await?;
        let is_there = |answer: &SearchResponse| {
            answer.index == IndexState::Ready
                && !matches!(answer.meaning, MeaningState::Building | MeaningState::Busy)
        };
        self.library.until(who, search, is_there).await
    }

    async fn settle(&self) -> Result<()> {
        until("every page was read", async || {
            Ok(self.meaning.is_settled())
        })
        .await
    }

    async fn close(self) -> Result<()> {
        self.meaning.stop().await;
        self.library.close().await
    }
}

fn typed(text: &str) -> Value {
    with(query(text), &json!({ "typing": "complete" }))
}

fn ids(hits: &[SearchHit]) -> Vec<PageId> {
    hits.iter().map(|hit| hit.id).collect()
}

#[tokio::test]
async fn a_page_is_found_by_what_it_means() -> Result<()> {
    let library = Library::new().await?;
    let team = library.pages.team.top();
    let lines = ["Early", "The ill calls first.", "Late"];
    let page = library.page(team, "Absence", &lines).await?;
    let other = library.page(team, "Garden", &["Water it."]).await?;
    let library = Understood::of(library).await?;
    let member = library.library.member().clone();
    let answer = library.ask(&member, &typed("sick calls")).await?;
    assert_eq!(answer.meaning, MeaningState::Ready);
    assert_eq!(ids(&answer.similar), [page]);
    let hit = &answer.similar[0];
    assert_eq!(hit.reason, SearchReason::ByMeaning);
    assert_eq!(hit.certainty, SearchCertainty::Guessed);
    assert_eq!(hit.found_in, [FoundIn::Text]);
    let snippet = hit.snippet.as_ref().context("no snippet")?;
    let [part] = snippet.parts.as_slice() else {
        anyhow::bail!("{snippet:?}");
    };
    assert_eq!(
        part.emphasis,
        Emphasis::Plain,
        "nothing was found by a word"
    );
    assert!(part.text.contains("ill calls"), "{part:?}");

    // Whoever has every word is among the others, and only there.
    let answer = library.ask(&member, &typed("water garden")).await?;
    assert_eq!(
        (ids(&answer.items), ids(&answer.similar)),
        (vec![other], vec![])
    );

    // What somebody says about a page is near, and there is a piece of that.
    let a = &library.library.world.a;
    let comments = Comments::new(&library.library.db, a);
    comments
        .thread(other, &a.owner, &words("My automobile stands there"))
        .await?;
    let again = "UPDATE pages SET search_version = gen_random_uuid() WHERE id = $1::uuid";
    library
        .library
        .db
        .run(again, &[&other.0.to_string()])
        .await?;
    library.meaning.look_again(a.id);
    let answer = library.ask(&member, &typed("a car stands there")).await?;
    assert_eq!(ids(&answer.similar), [other]);
    assert_eq!(answer.similar[0].found_in, [FoundIn::Comment]);
    let snippet = answer.similar[0].snippet.as_ref().context("no snippet")?;
    assert_eq!(snippet.parts[0].text, "My automobile stands there");
    library.close().await
}

/// Whoever wants exactly these words gets them, and nobody waits for a model while they type.
#[tokio::test]
async fn not_every_search_is_about_what_is_meant() -> Result<()> {
    let library = Library::new().await?;
    let team = library.pages.team.top();
    library
        .page(team, "Absence", &["Whoever is ill calls."])
        .await?;
    let library = Understood::of(library).await?;
    let member = library.library.member().clone();
    library.settle().await?;
    let asked = library.model.queries();
    let answer = library
        .library
        .search(&member, &query("sick calls"))
        .await?;
    assert_eq!(
        (answer.meaning, answer.similar),
        (MeaningState::NotAsked, vec![])
    );
    for search in [
        typed("\"sick\" calls"),
        query("\"sick\" calls"),
        typed("sick calls -garden"),
        typed(""),
        with(typed("sick calls"), &json!({ "title_only": true })),
        with(typed("sick calls"), &json!({ "sort": "edited_newest" })),
    ] {
        let answer = library.library.search(&member, &search).await?;
        assert_eq!(answer.meaning, MeaningState::Never, "{search}");
        assert_eq!(answer.similar, [], "{search}");
    }
    assert_eq!(library.model.queries(), asked);
    // On a server without it there is nothing to ask for.
    let at = uri(&library.library.world.a, "/search");
    let answer = send(
        &library.without,
        &member,
        Method::POST,
        &at,
        typed("sick calls"),
    )
    .await?;
    let answer: SearchResponse = answer.json()?;
    assert_eq!(
        (answer.meaning, answer.similar),
        (MeaningState::Off, vec![])
    );
    library.close().await
}

/// A few letters that are on no page mean nothing, and to any question some page is the nearest.
#[tokio::test]
async fn letters_that_are_no_word_are_like_nothing() -> Result<()> {
    let library = Library::new().await?;
    let team = library.pages.team.top();
    let page = library.page(team, "Ill", &["Calls."]).await?;
    library.page(team, "Flu", &["Rest."]).await?;
    let model = MockModel::new().same(&["zzz", "flu", "ill", "zzzz", "\u{75c5}\u{6c17}"]);
    let library = Understood::with(library, model).await?;
    let member = library.library.member().clone();
    for (text, meaning, count) in [
        ("zzz", MeaningState::Never, 0),
        ("zzzz", MeaningState::Ready, 2),
        ("\u{75c5}\u{6c17}", MeaningState::Ready, 2),
        ("flu", MeaningState::Ready, 1),
    ] {
        let answer = library.ask(&member, &typed(text)).await?;
        assert_eq!(
            (answer.meaning, answer.similar.len()),
            (meaning, count),
            "{text}"
        );
        assert!(count != 1 || ids(&answer.similar) == [page]);
    }
    library.close().await
}

/// The model takes longer than somebody waits. The words are there all the same.
#[tokio::test]
async fn a_model_that_is_busy_keeps_nobody_waiting() -> Result<()> {
    let library = Library::new().await?;
    let team = library.pages.team.top();
    let page = library.page(team, "Garden", &["Water it."]).await?;
    let library = Understood::of(library).await?;
    let member = library.library.member().clone();
    library.ask(&member, &typed("garden")).await?;
    library.model.shut();
    let answer = library.library.search(&member, &typed("garden")).await?;
    assert_eq!(answer.meaning, MeaningState::Busy);
    assert_eq!(
        (ids(&answer.items), ids(&answer.similar)),
        (vec![page], vec![])
    );
    library.model.open();
    library.close().await
}

/// The database does not give the numbers back. Whoever searches has the words all the same, and does not wait for it.
#[tokio::test]
async fn numbers_that_do_not_come_keep_nobody_waiting() -> Result<()> {
    let library = Library::new().await?;
    let team = library.pages.team.top();
    let page = library.page(team, "Garden", &["Water it."]).await?;
    let library = Understood::of(library).await?;
    let member = library.library.member().clone();
    library.settle().await?;
    let db = &library.library.db;
    db.shut_door().await?;
    for sql in [
        "ALTER TABLE page_meaning RENAME TO meaning_behind_the_door",
        "CREATE FUNCTION is_let_in() RETURNS boolean LANGUAGE plpgsql AS $$ BEGIN
           PERFORM wait_at_door();
           RETURN true;
         END $$",
        "CREATE VIEW page_meaning AS SELECT * FROM meaning_behind_the_door WHERE is_let_in()",
    ] {
        db.run(sql, &[]).await?;
    }
    let began = std::time::Instant::now();
    let ready = |answer: &SearchResponse| answer.index == IndexState::Ready;
    let search = typed("garden");
    let answer = library.library.until(&member, &search, ready).await?;
    assert_eq!(answer.meaning, MeaningState::Busy);
    assert_eq!(
        (ids(&answer.items), ids(&answer.similar)),
        (vec![page], vec![])
    );
    // Postgres itself would give up after half a minute.
    assert!(began.elapsed() < std::time::Duration::from_secs(20));
    library.library.db.open_door().await?;
    library.close().await
}

/// What fails here is not the search.
#[tokio::test]
async fn whoever_has_found_words_gets_them_whatever_happens_to_the_rest() -> Result<()> {
    let library = Library::new().await?;
    let team = library.pages.team.top();
    let page = library.page(team, "Sick", &["Calls."]).await?;
    let other = library.page(team, "Garden", &["Water it."]).await?;
    let comments = Comments::new(&library.db, &library.world.a);
    let owner = &library.world.a.owner;
    comments.thread(other, owner, &words("Ill")).await?;
    let library = Understood::of(library).await?;
    let member = library.library.member().clone();
    let answer = library.ask(&member, &typed("sick")).await?;
    assert_eq!(
        (ids(&answer.items), ids(&answer.similar)),
        (vec![page], vec![other])
    );
    // Only what is said of the similar page needs this.
    let gone = "ALTER TABLE comments RENAME TO nowhere";
    library.library.db.run(gone, &[]).await?;
    let answer = library.library.search(&member, &typed("sick")).await?;
    assert_eq!(answer.meaning, MeaningState::Busy);
    assert_eq!(
        (ids(&answer.items), ids(&answer.similar)),
        (vec![page], vec![])
    );
    library.close().await
}

/// Copies of a page say one thing: with their title, and with another one.
#[tokio::test]
async fn copies_take_one_place() -> Result<()> {
    let library = Library::new().await?;
    let team = library.pages.team.top();
    for title in ["Absence", "Absence", "Absence", "Again", "Absent"] {
        library.page(team, title, &["Ill calls."]).await?;
    }
    let other = library.page(team, "Calls", &["Unwell or late."]).await?;
    let library = Understood::of(library).await?;
    let member = library.library.member().clone();
    let similar = library.ask(&member, &typed("sick calls")).await?.similar;
    assert_eq!(similar.len(), 2, "{similar:?}");
    assert!(ids(&similar).contains(&other));
    library.close().await
}

/// Notes that are made of one template, more than are looked at at once.
#[tokio::test]
async fn many_copies_take_one_place_as_well() -> Result<()> {
    let library = Library::new().await?;
    let team = library.pages.team.top();
    for week in 1..=12 {
        library
            .page(team, &format!("Week {week}"), &["Ill calls."])
            .await?;
    }
    let text = "Unwell calls, and then more about other things.";
    let other = library.page(team, "Doctors", &[text]).await?;
    let library = Understood::of(library).await?;
    let member = library.library.member().clone();
    let similar = library.ask(&member, &typed("sick calls")).await?.similar;
    assert_eq!(similar.len(), 2, "{similar:?}");
    assert_eq!(similar[1].id, other, "the copies are nearer");
    library.close().await
}

/// Of a long page the beginning is read to show it. What is said of all of it is about all of it.
#[tokio::test]
async fn the_end_of_a_long_page_counts() -> Result<()> {
    let library = Library::new().await?;
    let team = library.pages.team.top();
    let more = "flower ".repeat(200);
    let mut lines = vec!["Ill calls."];
    lines.extend([more.as_str(); 60]);
    let page = library.page(team, "Absence", &lines).await?;
    let library = Understood::of(library).await?;
    let member = library.library.member().clone();
    let similar = library
        .ask(&member, &typed("sick calls absence"))
        .await?
        .similar;
    let hit = similar
        .iter()
        .find(|hit| hit.id == page)
        .context("not there")?;
    assert_eq!(hit.words, 12_002);
    library.close().await
}

/// The last piece that a model reads, of a page that has more: its snippet does not say that the page ends there.
#[tokio::test]
async fn a_page_goes_on_after_what_a_model_reads() -> Result<()> {
    let library = Library::new().await?;
    let page = library.page(library.pages.team.top(), "Days", &[]).await?;
    let sections = (1..=MOST_PIECES + 1).flat_map(|day| {
        let heading = Inline::Text {
            text: format!("Day {day}"),
            marks: Vec::new(),
        };
        let heading = BlockContent::Heading {
            level: HeadingLevel::Two,
            text: vec![heading],
        };
        let text = if day == MOST_PIECES {
            "Ill calls."
        } else {
            "Rain."
        };
        [Block::new(heading), paragraph(text)]
    });
    let bodies = Bodies::new(&library.db, &library.world.a).await?;
    bodies.write(page, &sections.collect::<Vec<_>>()).await?;
    let library = Understood::of(library).await?;
    let member = library.library.member().clone();
    let similar = library.ask(&member, &typed("sick calls")).await?.similar;
    let snippet = similar.first().and_then(|hit| hit.snippet.as_ref());
    let snippet = snippet.context("nothing is near")?;
    assert_eq!(snippet.parts[0].text, "Ill calls.");
    assert_eq!((snippet.start, snippet.end), (Edge::Cut, Edge::Cut));
    library.close().await
}

/// An AI client gets each with what it is worth, after those that have the words, and beside the limit.
#[tokio::test]
async fn an_ai_client_is_told_which_pages_only_mean_the_same() -> Result<()> {
    let library = Library::new().await?;
    let team = library.pages.team.top();
    let sure = library.page(team, "Sick", &["Calls."]).await?;
    let near = library.page(team, "Absence", &["Ill calls."]).await?;
    let said = library.page(team, "Garden", &["Water it."]).await?;
    let comments = Comments::new(&library.db, &library.world.a);
    let owner = &library.world.a.owner;
    comments
        .thread(said, owner, &words("Unwell, calls"))
        .await?;
    let library = Understood::of(library).await?;
    let a = &library.library.world.a;
    library.ask(&a.member, &typed("sick calls")).await?;
    let token = a.api_token(&library.library.db, &a.member, TokenScope::Read);
    let client = crate::mcp::Assistant::new(&library.library.app, token.await?);
    let asked = json!({ "text": "sick calls", "limit": 1 });
    let told = client.call("search_pages", asked).await?.done()?;
    let of = |list: &str, field: &str| -> Vec<Value> {
        let hits = told[list].as_array().into_iter().flatten();
        hits.map(|hit| hit[field].clone()).collect()
    };
    assert_eq!(of("items", "id"), [json!(sure)]);
    assert_eq!(of("items", "by_meaning"), [Value::Null]);
    let mut similar = of("similar", "id");
    similar.sort_by_key(Value::to_string);
    assert_eq!(similar, [json!(near), json!(said)]);
    assert_eq!(of("similar", "by_meaning"), [json!(true), json!(true)]);
    assert!(of("similar", "snippet").contains(&json!("Unwell, calls")));
    assert_eq!(told["meaning"], "ready");
    let text = told.to_string();
    assert!(text.find("\"items\"") < text.find("\"similar\""), "{text}");
    library.close().await
}

/// `answer` without what this is about.
fn by_words(answer: &SearchResponse) -> Result<Value> {
    let mut answer = serde_json::to_value(answer)?;
    let fields = answer.as_object_mut().context("no object")?;
    fields.remove("similar");
    fields.remove("meaning").context("it is always there")?;
    // Where the next part begins has the second in it in which this was asked for.
    fields["next"] = fields["next"].is_null().into();
    Ok(answer)
}

/// A server that knows what pages mean finds the same by words as one that does not: the same pages in the same order, with the
/// same said about each.
#[tokio::test]
async fn what_is_found_by_words_is_the_same_with_it_and_without() -> Result<()> {
    let library = Library::new().await?;
    let team = library.pages.team.top();
    let texts = [
        ("Absence", "The ill calls."),
        ("Garden", "Water it, unwell car."),
        ("Automobile", "Water, new wheel."),
        ("Calls", "Before nine, sick."),
        ("Wheel of the year", "Garden winter."),
    ];
    for (title, text) in texts.iter().chain(&texts) {
        library.page(team, title, &[text]).await?;
    }
    let library = Understood::of(library).await?;
    let member = library.library.member().clone();
    library.ask(&member, &typed("garden")).await?;
    let at = uri(&library.library.world.a, "/search");
    let mut similar = 0;
    let words = [
        "sick",
        "ill calls",
        "car",
        "automobile wheel",
        "garden water",
        "wether",
        "nine",
        "calls before nine is",
        "",
    ];
    for text in words {
        for more in [
            json!({}),
            json!({ "limit": 3 }),
            json!({ "sort": "edited_oldest" }),
        ] {
            let search = with(typed(text), &more);
            let without = async || {
                let answer = send(&library.without, &member, Method::POST, &at, search.clone());
                by_words(&answer.await?.json()?)
            };
            // A page loses a little of its score with each second, so two copies can change places between two answers. What is
            // compared is an answer before which and after which the words alone have found the same.
            let with_it = until_seen("nothing got older meanwhile", async || {
                let before = without().await?;
                let with_it = library.ask(&member, &search).await?;
                Ok(if before == without().await? {
                    assert_eq!(by_words(&with_it)?, before, "{search}");
                    Seen::Yes(with_it)
                } else {
                    Seen::NotYet("the pages have changed places".to_owned())
                })
            });
            similar += with_it.await?.similar.len();
        }
    }
    assert!(
        similar > 5,
        "only {similar} were similar, which proves little"
    );
    library.close().await
}

/// A page that somebody cannot open changes no byte of what they get, also if it says just what they look for.
#[tokio::test]
async fn hidden_pages_are_similar_to_nothing() -> Result<()> {
    let library = Library::new().await?;
    let (team, closed) = (library.pages.team.top(), library.pages.closed.top());
    library
        .page(team, "Absence", &["Whoever is ill calls."])
        .await?;
    let library = Understood::of(library).await?;
    let member = library.library.member().clone();
    let searches = ["sick calls", "marigold", "an automobile", "unwell"].map(typed);
    let mut before = Vec::new();
    for search in &searches {
        before.push(serde_json::to_value(library.ask(&member, search).await?)?);
    }
    // All that is there when the next server starts.
    let tree = Tree::new(&library.library.db, &library.library.world.a);
    for title in ["sick calls", "marigold", "an automobile", "unwell"] {
        for _ in 0..3 {
            tree.page(closed, title).await?;
        }
    }
    library.meaning.stop().await;
    let library = Understood::of(library.library).await?;
    // Whoever can open them finds them.
    let admin = library
        .ask(&library.library.world.a.admin, &typed("unwell"))
        .await?;
    let is_hidden = |hit: &SearchHit| hit.title.as_str() == "sick calls";
    assert!(admin.similar.iter().any(is_hidden), "{admin:?}");
    for (search, before) in searches.iter().zip(before) {
        let after = serde_json::to_value(library.ask(&member, search).await?)?;
        assert_eq!(after, before, "{search}");
    }
    library.close().await
}
