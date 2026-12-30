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
