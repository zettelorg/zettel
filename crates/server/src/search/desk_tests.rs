use super::*;

fn pages(count: usize) -> Vec<PageId> {
    std::iter::repeat_with(PageId::generate)
        .take(count)
        .collect()
}

fn desk() -> Desk {
    Desk::new(WorkspaceId::generate())
}

#[tokio::test(start_paused = true)]
async fn pages_that_change_together_are_read_together() {
    let desk = desk();
    let [a, b] = [pages(1), pages(1)];
    assert_eq!(desk.take(), None);
    desk.note(a.clone()).unwrap();
    assert_eq!(desk.take(), None, "others may come");
    tokio::time::advance(TOGETHER / 2).await;
    // The second one does not make the first wait longer.
    desk.note([a.clone(), b.clone()].concat()).unwrap();
    tokio::time::advance(TOGETHER / 2).await;
    let Some(Job::Read(mut read)) = desk.take() else {
        panic!("nothing to read");
    };
    read.sort_unstable();
    let mut both = [a, b].concat();
    both.sort_unstable();
    assert_eq!(read, both);
    assert_eq!(desk.take(), None);

    // As many as are read at once do not wait, and the rest goes next.
    desk.note(pages(BATCH + 1)).unwrap();
    let sizes = [desk.take(), desk.take()].map(|job| match job {
        Some(Job::Read(pages)) => pages.len(),
        _ => 0,
    });
    assert_eq!(sizes, [BATCH, 0]);
    tokio::time::advance(TOGETHER).await;
    assert!(matches!(desk.take(), Some(Job::Read(pages)) if pages.len() == 1));
}

/// Whoever waits for a page of their own does not wait for those of others, nor do others get theirs sooner.
#[tokio::test(start_paused = true)]
async fn a_page_that_a_search_waits_for_is_read_at_once_and_by_itself() {
    let desk = Arc::new(desk());
    let [mine, others] = [pages(1), pages(3)];
    desk.note([mine.clone(), others.clone()].concat()).unwrap();
    assert_eq!(desk.take(), None);
    let twice = [(); 2].map(|()| desk.hurry(mine.iter().copied().collect()));
    assert_eq!(desk.take(), Some(Job::Hurry(mine.clone())));
    assert_eq!(desk.take(), None, "the others wait for more");
    // The keeper sleeps until the others are due, and is woken for this one.
    let started = Instant::now();
    let woken = async {
        while desk.take() != Some(Job::Hurry(mine.clone())) {
            desk.work().await;
        }
    };
    let note = async { desk.note(mine.clone()).unwrap() };
    tokio::join!(woken, note);
    assert_eq!(started.elapsed(), Duration::ZERO);

    // For as long as one of them still waits.
    let [first, second] = twice;
    drop(first);
    desk.note(mine.clone()).unwrap();
    assert_eq!(desk.take(), Some(Job::Hurry(mine.clone())));
    drop(second);
    assert_eq!(desk.hurried(), 0);
    desk.note(mine).unwrap();
    assert_eq!(desk.take(), None);
    tokio::time::advance(TOGETHER).await;
    assert!(matches!(desk.take(), Some(Job::Read(pages)) if pages.len() == 4));
}

/// Two programs change something and search for it all the time, in turn. So there is always a page that somebody waits
/// for, and the others are read all the same.
#[tokio::test(start_paused = true)]
async fn pages_that_searches_wait_for_do_not_keep_the_others_out() {
    let desk = Arc::new(desk());
    let [one, two, others] = [pages(1), pages(1), pages(3)];
    let _wait = [&one, &two].map(|it| desk.hurry(it.iter().copied().collect()));
    let hurry = |pages: &Vec<PageId>| Some(Job::Hurry(pages.clone()));
    for _ in 0..3 {
        desk.note(others.clone()).unwrap();
        desk.note(one.clone()).unwrap();
        assert_eq!(desk.take(), hurry(&one));
        desk.note(two.clone()).unwrap();
        assert_eq!(desk.take(), hurry(&two), "the others may wait for more");
        desk.note(one.clone()).unwrap();
        tokio::time::advance(TOGETHER).await;
        // They are due, and it is their turn.
        assert!(matches!(desk.take(), Some(Job::Read(pages)) if pages.len() == 3));
        assert_eq!(desk.take(), hurry(&one));
        assert_eq!(desk.take(), None);
    }
}

#[tokio::test]
async fn more_changes_than_anybody_remembers_are_a_comparison() {
    let desk = desk();
    desk.note(pages(MOST)).unwrap();
    assert!(matches!(desk.take(), Some(Job::Read(_))));
    desk.note(pages(BATCH + 1)).unwrap();
    assert_eq!(desk.take(), Some(Job::Compare));
    assert_eq!(desk.take(), None);
}

#[tokio::test]
async fn it_is_closed_only_if_there_is_nothing_to_do() {
    for busy in [
        &(|desk: &Desk| desk.note(pages(1)).unwrap()) as &dyn Fn(&Desk),
        &Desk::is_unsure,
        &Desk::ask_for_rebuild,
        &Desk::is_deleted,
    ] {
        let desk = desk();
        busy(&desk);
        assert!(!desk.close());
        assert!(!desk.is_closed());
    }
    let desk = desk();
    let waiting = desk.whole();
    let (whole, ()) = tokio::join!(waiting, async { assert!(desk.close()) });
    assert_eq!(whole, Err(Closed));
    assert_eq!(desk.note(pages(1)), Err(Closed));
}

/// Whoever is in the middle of a search while the index is exchanged may find that its files are gone.
#[tokio::test]
async fn damage_is_about_the_index_that_it_was_found_in() {
    let desk = desk();
    let [old, new] = [(); 2].map(|()| Arc::new(Index::in_memory().unwrap()));
    desk.put(Some(Arc::clone(&old)));
    desk.is_damaged(&new);
    assert_eq!(desk.take(), None);
    desk.is_damaged(&old);
    desk.put(Some(Arc::clone(&new)));
    assert_eq!(desk.take(), None, "it was not the new one");
    desk.is_damaged(&old);
    assert_eq!(desk.take(), None);
    desk.is_damaged(&new);
    assert_eq!(desk.take(), Some(Job::Replace));
}
