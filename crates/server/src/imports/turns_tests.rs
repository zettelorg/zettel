//! How long an import goes on before the next one has its turn.

use super::*;

/// How many notes of each workspace are read by now.
async fn read_of(rig: &Rig, workspace: zettel_api::WorkspaceId) -> Result<usize> {
    let read = "SELECT ordinal::text FROM import_items WHERE workspace_id = $1::uuid AND is_read";
    let workspace = workspace.0.to_string();
    Ok(rig.test_db.texts(read, &[&workspace]).await?.len())
}

/// Opening an export can take longer than any step. So it goes on for a while once it is open, and is not opened anew
/// for each step because somebody else imports something, too.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_is_long_enough_to_be_worth_opening_the_export() -> Result<()> {
    let mut rig = Rig::new(Setting::default()).await?;
    let (ours, theirs) = (rig.world.a.id, rig.world.b.id);
    // 200 are read in a step.
    let zip = export(&notes(900))?;
    let first = rig.upload(&zip).await?;
    let secret = SessionSecret::parse(&rig.world.b.owner.session_token).context("no secret")?;
    let secret = SecretHash::of(&secret);
    let db = &rig.worker.db;
    let caller = db.principal_by_session(&secret, ClientInfo::default());
    let caller = caller.await?.context("not signed in")?.into();
    let scope = rig.worker.db.enter(&caller, theirs).await?;
    rig.upload_as(&scope, &zip).await?;
    rig.turn().await;
    // As if it had taken an hour.
    let slow = Duration::from_secs(60 * 60);
    rig.between
        .memos
        .get_mut(&first)
        .context("no memo")?
        .opening = slow;
    let mut read = Vec::new();
    while read_of(&rig, ours).await? < 900 {
        rig.turn().await;
        read.push(read_of(&rig, ours).await?);
        rig.between
            .memos
            .get_mut(&first)
            .context("no memo")?
            .opening = slow;
        assert_eq!(read_of(&rig, theirs).await?, 0, "{read:?}");
    }
    assert_eq!(read, [200, 400, 600, 800, 900]);
    // The report, and that there is nothing more to do. Then the others have as long a turn.
    while read_of(&rig, theirs).await? == 0 {
        rig.turn().await;
    }
    assert!(matches!(
        rig.import(first).await?.status,
        ImportStatus::Ready { .. }
    ));
    rig.end().await
}

/// Whoever sends something that takes long to open must not get more of the time by that.
#[tokio::test]
async fn all_turns_are_as_long_as_the_longest_has_to_be() {
    let [slow, quick] = [ImportId::generate(), ImportId::generate()];
    let mut between = Between::default();
    between.memos.entry(quick).or_default().opening = Duration::from_millis(1);
    let goes_on = |between: &Between, import, seconds| {
        let begun = Instant::now().checked_sub(Duration::from_secs(seconds));
        between.goes_on(&Turn {
            import,
            begun: begun.unwrap(),
        })
    };
    assert!(!goes_on(&between, quick, 1));
    between.memos.entry(slow).or_default().opening = Duration::from_secs(2);
    for import in [slow, quick] {
        assert!(goes_on(&between, import, 15) && !goes_on(&between, import, 25));
    }
    // Or one note takes so long that nothing can end it.
    between.memos.entry(slow).or_default().longest_step = Duration::from_secs(40);
    assert!(goes_on(&between, quick, 35) && !goes_on(&between, quick, 45));
    between.memos.entry(slow).or_default().opening = Duration::from_secs(100);
    assert!(goes_on(&between, quick, 55) && !goes_on(&between, quick, 65));
}
