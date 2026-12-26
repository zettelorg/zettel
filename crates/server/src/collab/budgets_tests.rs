use super::*;

fn places(
    budgets: &Budgets,
    wanted: usize,
    next: impl Fn(usize) -> (WorkspaceId, PageId, UserId),
) -> Vec<Share<Counted>> {
    let mut places = Vec::new();
    for number in 0..wanted {
        let (workspace, page, user) = next(number);
        match budgets.admit(workspace, page, user) {
            Admission::Place(place) => places.push(place),
            Admission::Full(_) | Admission::Crowded => break,
        }
    }
    places
}

#[test]
fn neither_an_account_nor_a_page_nor_a_workspace_takes_every_place() {
    let budgets = Budgets::default();
    let (home, office) = (WorkspaceId::generate(), WorkspaceId::generate());
    let (ana, page) = (UserId::generate(), PageId::generate());
    let on_page = places(&budgets, 100, |_| (home, page, ana));
    assert_eq!(on_page.len(), SOCKETS_OF_ACCOUNT_ON_PAGE);
    let elsewhere = places(&budgets, 100, |_| (home, PageId::generate(), ana));
    assert_eq!(on_page.len() + elsewhere.len(), SOCKETS_OF_ACCOUNT);
    let visitors = places(&budgets, SOCKETS, |_| (home, page, UserId::generate()));
    assert_eq!(on_page.len() + visitors.len(), SOCKETS_ON_PAGE);
    drop((on_page, elsewhere, visitors));

    let everybody = |workspace| move |_| (workspace, PageId::generate(), UserId::generate());
    let at_home = places(&budgets, SOCKETS, everybody(home));
    assert_eq!(at_home.len(), 3_000);
    let in_the_office = places(&budgets, SOCKETS, everybody(office));
    assert_eq!(in_the_office.len(), 1_000);
}

#[test]
fn whoever_finds_no_place_is_told_so_as_long_as_not_too_many_are() {
    let budgets = Budgets::default();
    let (home, ana) = (WorkspaceId::generate(), UserId::generate());
    let open = places(&budgets, 100, |_| (home, PageId::generate(), ana));
    let mut told = Vec::new();
    while let Admission::Full(place) = budgets.admit(home, PageId::generate(), ana) {
        told.push(place);
    }
    assert_eq!((open.len(), told.len()), (64, REFUSALS_OF_ACCOUNT));
    told.pop();
    let next = budgets.admit(home, PageId::generate(), ana);
    assert!(matches!(next, Admission::Full(_)));
}

#[test]
fn rooms_and_documents_have_an_end_for_each_account_too() {
    let budgets = Budgets::default();
    let (home, ana) = (WorkspaceId::generate(), UserId::generate());
    let mut rooms = Vec::new();
    while let Some(room) = budgets.room(home, Some(ana)) {
        rooms.push(room);
    }
    assert_eq!(rooms.len(), ROOMS_OF_ACCOUNT);
    budgets.room(home, Some(UserId::generate())).unwrap();
    budgets.room(home, None).unwrap();

    let mut documents = Vec::new();
    while let Some(document) = budgets.document(home, Some(ana), 16 * MIB) {
        documents.push(document);
    }
    assert_eq!(documents.len(), 4);
    assert!(!budgets.is_crowded());
    for _ in 0..5 {
        documents.push(budgets.document(home, None, 16 * MIB).unwrap());
    }
    assert!(budgets.is_crowded());
}

#[test]
fn the_third_fault_pauses_an_account_for_200_seconds_everywhere() {
    let budgets = Budgets::default();
    let (ana, ben) = (UserId::generate(), UserId::generate());
    let (page, now) = (PageId::generate(), Instant::now());
    let changes = budgets.changes();
    for _ in 0..2 {
        budgets.strike(ana, now);
        assert_eq!(
            budgets.allowance(ana, page, now),
            (Allowance::Everything, None)
        );
    }
    assert!(!changes.has_changed().unwrap());
    budgets.strike(ana, now);
    assert!(
        changes.has_changed().unwrap(),
        "her other pages do not hear of it"
    );
    let until = now + Duration::from_secs(200);
    assert_eq!(
        budgets.allowance(ana, page, now),
        (Allowance::Reading, Some(until))
    );
    assert_eq!(budgets.allowance(ben, page, now).0, Allowance::Everything);
    assert_eq!(budgets.allowance(ana, page, until).0, Allowance::Everything);
    budgets.strike(ana, until);
    assert_eq!(budgets.allowance(ana, page, until).0, Allowance::Reading);
}

#[test]
fn new_client_ids_run_out_on_one_page_only() {
    let budgets = Budgets::default();
    let ana = UserId::generate();
    let (page, other, now) = (PageId::generate(), PageId::generate(), Instant::now());
    for _ in 0..300 {
        assert_eq!(budgets.allowance(ana, page, now).0, Allowance::Everything);
        budgets.new_client(ana, page, now);
    }
    let until = now + Duration::from_secs(60);
    let expected = (Allowance::KnownClients, Some(until));
    assert_eq!(budgets.allowance(ana, page, now), expected);
    assert_eq!(budgets.allowance(ana, other, now).0, Allowance::Everything);
    assert_eq!(budgets.allowance(ana, page, until).0, Allowance::Everything);
}

/// The numbers of the table in the design, in the time that they take to come back.
#[test]
fn logs_and_repeats_come_back_as_promised() {
    let budgets = Budgets::default();
    let (ana, now) = (UserId::generate(), Instant::now());
    assert!(budgets.log(ana, 256 << 10, now));
    assert!(!budgets.log(ana, 1, now));
    assert!(!budgets.may_send(ana, now));
    let hour = now + Duration::from_secs(3_600);
    assert!(budgets.may_send(ana, hour));
    let back = (0..)
        .take_while(|_| budgets.log(ana, 1 << 10, hour))
        .count();
    assert_eq!(back, 64, "MiB in an hour");

    let ben = UserId::generate();
    assert!(budgets.repeat(ben, 256 * MIB, now));
    assert!(!budgets.repeat(ben, 1, now));
    assert!(!budgets.may_send(ben, now));
    let minute = now + Duration::from_secs(60);
    let back = (0..)
        .take_while(|_| budgets.repeat(ben, MIB, minute))
        .count();
    assert_eq!(back, 64, "MiB in a minute");
}
