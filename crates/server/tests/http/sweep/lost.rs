//! Every route that changes something is called while the database is lost with the `COMMIT` of the change: it
//! answers as it does when nothing goes wrong.
//!
//! So what a route answers with is read before that `COMMIT`. A handler that looks afterwards says that the
//! database is gone, of a change that is stored, as soon as the two come apart. Signing in and setting the server
//! up, which this does not reach, have their tests in `crates/db/tests/db/identity`.

use anyhow::{Context as _, Result, ensure};
use zettel_api::ChangeKey;
use zettel_test_support::Stored;

use super::{Case, Promise, Sweep, once};

pub(super) async fn check(case: &Case, promise: &Promise) -> Result<()> {
    if !once::is_named(case, promise) {
        return Ok(());
    }
    let sweep = Sweep::new(case, promise).await?;
    let checked = answers(&sweep).await;
    sweep.db.close().await?;
    checked.context("the database is lost with the commit")
}

async fn answers(sweep: &Sweep<'_>) -> Result<()> {
    let caller = sweep.caller().await?;
    sweep.db.lose_after(Stored::NameOfChange).await?;
    let call = caller.add_to(sweep.call(&sweep.params())?);
    let answer = call.key(ChangeKey::generate()).send().await?;
    let is_stored = sweep.db.is_lost().await?;
    ensure!(is_stored, "nothing was stored: {answer:?}");
    let is_told = answer.status == sweep.case.success;
    ensure!(is_told, "it is stored, and the answer is {answer:?}");
    Ok(())
}
