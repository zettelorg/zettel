//! Who is told that pages have other values of their properties, and that the properties are others.

use zettel_db::KnownTo;
use zettel_test_support::fixtures::DatabaseWorld;

use super::*;

fn values(page_ids: Vec<PageId>) -> WorkspaceEvent {
    WorkspaceEvent::ValuesChanged { page_ids }
}

fn shown_by(databases: Vec<PageId>) -> WorkspaceEvent {
    WorkspaceEvent::PropertiesChanged {
        database_ids: Some(databases),
    }
}

impl Rig {
    fn valued(&self, list: List, page_ids: Vec<PageId>) -> WorkspaceSignal {
        let list = self.id(list);
        WorkspaceSignal::Values { list, page_ids }
    }
}

#[tokio::test]
async fn a_value_is_named_to_whoever_can_read_its_page() -> Result<()> {
    let rig = Rig::new().await?;
    let page = PageId::generate();
    for list in LISTS {
        let signal = rig.valued(list, vec![page]);
        let expected = if list.reads_before() {
            vec![values(vec![page])]
        } else {
            vec![]
        };
        // Twice is once: the client asks for the page anew.
        let told = rig.told(vec![vec![signal.clone()], vec![signal.clone()]]);
        assert_eq!(told, expected, "{list:?}");

        // A page that the reader cannot open any more is not asked for: the tree says that it is gone.
        let mut expected = if list.reads_after() {
            vec![values(vec![page])]
        } else {
            vec![]
        };
        expected.push(WorkspaceEvent::AccessChanged);
        for commits in [
            vec![vec![touching(&rig)], vec![signal.clone()]],
            vec![vec![signal.clone()], vec![touching(&rig)]],
        ] {
            assert_eq!(rig.told_after(commits), expected, "{list:?}");
        }
    }
    rig.test_db.close().await
}

#[tokio::test]
async fn a_page_that_moves_is_named_with_its_values_where_it_can_be_read() -> Result<()> {
    let rig = Rig::new().await?;
    let page = PageId::generate();
    let (always, never) = (Some(List::Always), Some(List::Never));
    // It has a value, and then the reader cannot open it: it is gone, and there is nothing to ask of it.
    let told = rig.told(vec![
        vec![rig.valued(List::Always, vec![page])],
        vec![rig.moved(always, never, vec![page])],
    ]);
    assert_eq!(told, [removed(page)]);
    // It moves to where the reader still opens it: both are told.
    let told = rig.told(vec![
        vec![rig.valued(List::Always, vec![page])],
        vec![rig.moved(always, always, vec![page])],
    ]);
    assert_eq!(told, [changed(page), values(vec![page])]);
    // It got its value where the reader could not see it, at a time that the reader must not learn.
    let told = rig.told(vec![
        vec![rig.valued(List::Never, vec![page])],
        vec![rig.moved(never, always, vec![page])],
    ]);
    assert_eq!(told, [changed(page)]);
    // It had left the list of its value before the reader could read that list: they never saw it.
    for hidden in [None, never] {
        let told = rig.told_after(vec![
            vec![rig.valued(List::AfterOnly, vec![page])],
            vec![rig.moved(Some(List::AfterOnly), hidden, vec![page])],
            vec![touching(&rig)],
        ]);
        assert_eq!(told, [WorkspaceEvent::AccessChanged], "{hidden:?}");
    }
    // Where it is now is what counts, also when it came back.
    let told = rig.told_after(vec![
        vec![rig.valued(List::AfterOnly, vec![page])],
        vec![rig.moved(Some(List::AfterOnly), never, vec![page])],
        vec![rig.moved(never, Some(List::AfterOnly), vec![page])],
        vec![touching(&rig)],
    ]);
    assert_eq!(
        told,
        [
            changed(page),
            values(vec![page]),
            WorkspaceEvent::AccessChanged
        ]
    );
    rig.test_db.close().await
}

#[tokio::test]
async fn more_than_100_values_are_properties_that_changed() -> Result<()> {
    let rig = Rig::new().await?;
    let pages = |count| (0..count).map(|_| PageId::generate()).collect::<Vec<_>>();
    let told = rig.told(vec![vec![rig.valued(List::Always, pages(100))]]);
    assert!(
        matches!(&told[..], [WorkspaceEvent::ValuesChanged { page_ids }] if page_ids.len() == 100)
    );
    let all = [WorkspaceEvent::PropertiesChanged { database_ids: None }];
    let told = rig.told(vec![vec![rig.valued(List::Always, pages(101))]]);
    assert_eq!(told, all);
    let in_parts = vec![
        vec![rig.valued(List::Always, pages(60))],
        vec![rig.valued(List::BeforeOnly, pages(60))],
    ];
    assert_eq!(rig.told(in_parts), all);
    // Nobody hears of what they cannot see, however much it is, and it does not count either.
    let hidden = rig.valued(List::Never, pages(101));
    assert_eq!(rig.told(vec![vec![hidden.clone()]]), []);
    let one = PageId::generate();
    let told = rig.told(vec![vec![hidden, rig.valued(List::Always, vec![one])]]);
    assert_eq!(told, [values(vec![one])]);
    // The pages of the tree are counted apart.
    let moved = rig.moved(Some(List::Always), Some(List::Always), pages(100));
    let told = rig.told(vec![vec![moved, rig.valued(List::Always, pages(100))]]);
    assert!(
        matches!(
            &told[..],
            [
                WorkspaceEvent::PagesChanged { .. },
                WorkspaceEvent::ValuesChanged { .. }
            ]
        ),
        "{told:?}"
    );
    rig.test_db.close().await
}

/// How many pages had values on a list, and how often, before its reader got the list: they hear the same
/// whatever it was, because they saw none of it.
#[tokio::test]
async fn whoever_gets_a_list_later_hears_nothing_of_what_had_left_it() -> Result<()> {
    let rig = Rig::new().await?;
    let pages = |count| (0..count).map(|_| PageId::generate()).collect::<Vec<_>>();
    let (later, never) = (Some(List::AfterOnly), Some(List::Never));
    let left = |page_ids: Vec<PageId>, times: usize| {
        let mut commits = vec![vec![rig.valued(List::AfterOnly, page_ids.clone())]; times];
        commits.push(vec![rig.moved(later, never, page_ids)]);
        commits.push(vec![touching(&rig)]);
        rig.told_after(commits)
    };
    let only_access = [WorkspaceEvent::AccessChanged];
    assert_eq!(left(pages(100), 1), only_access);
    assert_eq!(left(pages(101), 1), only_access, "more than an event names");
    assert_eq!(left(pages(1), 2), only_access, "a page that changed twice");
    // What they can read by now is asked for again with their access, so it needs no second word either.
    let stayed = vec![
        vec![rig.valued(List::AfterOnly, pages(101))],
        vec![touching(&rig)],
    ];
    assert_eq!(rig.told_after(stayed), only_access);
    // A property that is another one is still told with it: that is no count of pages.
    let column = WorkspaceSignal::PropertiesChanged {
        known: KnownTo::Readers,
        lists: vec![rig.id(List::AfterOnly)],
        databases: vec![],
    };
    let told = rig.told_after(vec![vec![column], vec![touching(&rig)]]);
    assert_eq!(told, [WorkspaceEvent::AccessChanged, shown_by(vec![])]);
    rig.test_db.close().await
}

#[tokio::test]
async fn other_properties_are_told_to_whoever_knows_them() -> Result<()> {
    let rig = Rig::new().await?;
    let db = Db::from_pool(rig.test_db.pool().clone());
    let (a, pages) = (&rig.world.a, &rig.pages);
    let guest = access(&db, &listener(&db, &a.guest, a.id).await?).await?;
    let program = program(&rig, &db, &a.owner).await?;
    let (team, extended, empty) = (pages.team.list, pages.extended_list, pages.empty.list);
    let event = vec![shown_by(vec![])];
    // Whether the member, the guest and a program of the owner for the team space are told.
    for (known, lists, member, for_guest, for_program) in [
        // Of the workspace: members see the names of all of them.
        (KnownTo::Members, vec![], true, false, false),
        (KnownTo::Members, vec![empty], true, false, false),
        // And everybody else those that a page has a value of which they can read.
        (KnownTo::Members, vec![extended], true, true, true),
        (KnownTo::Members, vec![team], true, false, true),
        // Of a database: whoever can open it.
        (KnownTo::Readers, vec![], false, false, false),
        (KnownTo::Readers, vec![team], true, false, true),
        (KnownTo::Readers, vec![extended], true, true, true),
        (KnownTo::Readers, vec![empty], false, false, false),
        (KnownTo::Readers, vec![empty, extended], true, true, true),
    ] {
        let signal = WorkspaceSignal::PropertiesChanged {
            known,
            lists: lists.clone(),
            databases: vec![],
        };
        let twice = rig.heard(vec![vec![signal.clone()], vec![signal]]);
        for (who, access, is_told) in [
            ("the member", &rig.before, member),
            ("the guest", &guest, for_guest),
            ("the program", &program, for_program),
        ] {
            let expected = if is_told { event.clone() } else { vec![] };
            assert_eq!(
                tell(access, None, &twice),
                expected,
                "{who}: {known:?} {lists:?}"
            );
        }
    }
    // What somebody can read by now counts, as for a tag.
    let of = |list| WorkspaceSignal::PropertiesChanged {
        known: KnownTo::Readers,
        lists: vec![rig.id(list)],
        databases: vec![],
    };
    for (list, is_told) in [
        (List::BeforeOnly, false),
        (List::AfterOnly, true),
        (List::Never, false),
    ] {
        let told = rig.told_after(vec![vec![touching(&rig), of(list)]]);
        assert_eq!(told.contains(&shown_by(vec![])), is_told, "{list:?}");
    }
    rig.test_db.close().await
}

/// With the lists that the rows of real databases are on.
#[tokio::test]
async fn nobody_hears_of_a_database_or_a_row_that_they_cannot_read() -> Result<()> {
    let rig = Rig::new().await?;
    let db = Db::from_pool(rig.test_db.pool().clone());
    let (a, pages) = (&rig.world.a, &rig.pages);
    let made = DatabaseWorld::create(&rig.test_db, a, pages).await?;
    let list_of = async |page: PageId| {
        let sql = "SELECT access_list_id::text FROM pages WHERE id = $1::uuid";
        let found = rig.test_db.texts(sql, &[&page.0.to_string()]).await?;
        let list = found.into_iter().flatten().next().context("no page")?;
        anyhow::Ok(AccessListId(list.parse()?))
    };
    let reader = async |actor: &Actor| {
        let listener = listener(&db, actor, a.id).await?;
        access(&db, &listener).await
    };
    let (member, admin, guest) = (
        reader(&a.member).await?,
        reader(&a.admin).await?,
        reader(&a.guest).await?,
    );
    let program = program(&rig, &db, &a.owner).await?;
    // The row and the database, and whether the member, the admin, the guest and the program can open them.
    for (row, database, readers) in [
        (made.seeds, made.tasks, [true, true, false, true]),
        // Restricted to the member.
        (made.payroll, made.tasks, [true, false, false, false]),
        (made.novel, made.reading, [true, true, true, true]),
        // In a space of the admin, which the rig has opened to the member.
        (made.entry, made.ledger, [true, true, false, false]),
    ] {
        let (of_row, of_database) = (list_of(row).await?, list_of(database).await?);
        let other = if database == made.tasks {
            made.reading
        } else {
            made.tasks
        };
        let of_other = list_of(other).await?;
        let value = WorkspaceSignal::Values {
            list: of_row,
            page_ids: vec![row],
        };
        let column = WorkspaceSignal::PropertiesChanged {
            known: KnownTo::Readers,
            lists: vec![of_database, of_other],
            // Also shown by another one, of which only its own readers hear.
            databases: vec![(database, of_database), (other, of_other)],
        };
        let people = [&member, &admin, &guest, &program];
        for (who, reads) in people.into_iter().zip(readers) {
            let told = tell(who, None, &rig.heard(vec![vec![value.clone()]]));
            let expected = if reads {
                vec![values(vec![row])]
            } else {
                vec![]
            };
            assert_eq!(told, expected, "a value of {row:?}");
            // A column is the business of whoever opens the database, also with a row of their own.
            let reads_database = who.reads(of_database);
            let told = tell(who, None, &rig.heard(vec![vec![column.clone()]]));
            let seen = [(database, reads_database), (other, who.reads(of_other))];
            let seen = seen.into_iter().filter(|(_, reads)| *reads);
            let seen: BTreeSet<PageId> = seen.map(|(page, _)| page).collect();
            let expected = if seen.is_empty() {
                vec![]
            } else {
                vec![shown_by(seen.into_iter().collect())]
            };
            assert_eq!(told, expected, "a column of {database:?}");
        }
    }
    // The guest opens one of the two databases, and the admin not the row of the member.
    assert!(guest.reads(list_of(made.reading).await?) && !guest.reads(list_of(made.tasks).await?));
    assert!(admin.reads(list_of(made.tasks).await?) && !admin.reads(made.payroll_list));
    rig.test_db.close().await
}
