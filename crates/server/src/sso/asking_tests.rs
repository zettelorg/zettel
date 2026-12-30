use super::*;

/// As after three that began together.
fn fail(turns: &mut Turns, trouble: &Trouble) {
    for _ in 0..3 {
        turns.after(Ok(Came::Trouble("away".to_owned())), trouble);
    }
}

#[tokio::test(start_paused = true)]
async fn a_provider_in_trouble_is_left_in_peace_for_longer_each_time() {
    let (mut turns, trouble) = (Turns::new(), Trouble::default());
    for seconds in [5, 10, 20, 40, 60, 60] {
        let now = Instant::now();
        fail(&mut turns, &trouble);
        assert_eq!(turns.next - now, Duration::from_secs(seconds));
        zettel_test_support::passes(turns.next - now).await;
    }
    assert_eq!(trouble.now().as_deref(), Some("away"));

    turns.after(Ok(Came::ToNothing), &trouble);
    assert!(trouble.now().is_some(), "nobody was asked");
    turns.after(Ok(Came::Well), &trouble);
    assert_eq!(trouble.now(), None);
    let now = Instant::now();
    fail(&mut turns, &trouble);
    assert_eq!(turns.next - now, Duration::from_secs(5));
}

/// Longer than the lease of a question, so the same person could be asked about once more with the token that was used.
#[tokio::test(start_paused = true)]
async fn nobody_is_asked_about_while_an_answer_waits_for_the_database() {
    let (unstored, tries) = (Unstored::default(), AtomicUsize::new(0));
    let store = || async {
        assert_eq!(unstored.is_any(), tries.load(Ordering::Relaxed) > 0);
        if tries.fetch_add(1, Ordering::Relaxed) < 40 {
            Err(DbError::Unavailable(anyhow::anyhow!("away")))
        } else {
            Ok("stored")
        }
    };
    let began = Instant::now();
    assert_eq!(unstored.store(store).await, Some("stored"));
    assert!(began.elapsed() > LEASE);
    assert!(!unstored.is_any());

    // The server stops while one waits.
    let never = || async { Err::<(), _>(DbError::Unavailable(anyhow::anyhow!("away"))) };
    let stopped = timeout(Duration::from_secs(5), unstored.store(never)).await;
    assert!(stopped.is_err() && !unstored.is_any());
}
