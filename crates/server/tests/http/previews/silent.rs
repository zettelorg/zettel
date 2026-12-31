//! The machine of the database is gone in the middle of a question of the worker, and nobody says so.

use zettel_test_support::{Proxy, passes};

use super::*;

/// Every preview that is taken waits at the door.
const HOLD: [&str; 2] = [
    "CREATE FUNCTION hold() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM wait_at_door(); RETURN NEW; END $$",
    "CREATE TRIGGER hold BEFORE UPDATE ON link_previews FOR EACH ROW EXECUTE FUNCTION hold()",
];

/// Without an end of its own the worker would wait for that answer until the server is started again.
#[tokio::test]
async fn the_worker_goes_on_after_a_question_that_nobody_answers() -> Result<()> {
    let db = TestDb::new().await?;
    let proxy = Proxy::start(&db).await?;
    let rules = Rules::new(Schemes::HttpToo, Allowed::default(), Vec::new());
    let config = Config {
        link_previews: LinkPreviews::On(rules.clone()),
        ..Config::for_tests()
    };
    let through = zettel_db::connect_to_change(&proxy.url()).await?;
    let state = AppState::new(through, config);
    let app = App::with_state(state.clone());
    let stage = Stage::on(db, (app, state), Some(rules), |_| page_with("/a.png")).await?;
    stage.db.shut_door().await?;
    for sql in HOLD {
        stage.db.run(sql, &[]).await?;
    }
    let page = stage.pages.root;
    let asked = stage.ask(&stage.world.a.member, page, LINK).await?;
    ensure!(asked.status == StatusCode::ACCEPTED, "{asked:?}");
    stage.db.until_at_door(1).await?;
    // Postgres does what it was asked for, and the answer never arrives.
    proxy.silence();
    stage.db.open_door().await?;
    // From here on, waiting for the clock takes no time. It is longer than a step may take.
    tokio::time::pause();
    passes(Duration::from_secs(60)).await;
    tokio::time::resume();
    assert_eq!(stage.done(page, LINK).await?.state, LinkPreviewState::Ready);
    stage.close().await
}
