//! What somebody learns while the index is behind, or nobody writes it.
//!
//! The database takes a page away from somebody at once. The index still has it where it was. These tests stop
//! everybody who writes, take pages away, and compare each answer with that of a workspace that never had them.

use std::time::Duration;

use anyhow::Result;
use serde_json::json;
use tokio::sync::SemaphorePermit;
use zettel_api::{
    AccessLevel, GrantChange, Grantee, IndexState, PageId, RestrictKeep, SearchCertainty,
    SearchCursor, SearchPlace, SearchRank, SearchResponse, SetGrant,
};
use zettel_db::Scope;
use zettel_test_support::until_equal;

use super::desk::Standing;
use super::shared::{PATIENCE, Patience};
use super::testing::{Stage, query};

/// Texts to search for: words that only some pages have, their beginnings and misspellings, and common ones.
const TEXTS: [&str; 24] = [
    "marigold",
    "marigolt",
    "mari",
    "harbour",
    "harbor",
    "harb",
    "garden",
    "gardne",
    "the garden",
    "garden marigold",
    "harbour garden",
    "soup",
    "soup marigold",
    "sou",
    "budget harbour garden",
    "zinnia",
    "zinia",
    "plan",
    "notes",
    "marigold zinnia soup",
    "a",
    "g",
    "wintergarten",
    "",
];

impl Stage {
    /// Nobody writes an index any more, until this is dropped.
    pub(super) async fn stopped(&self) -> Result<SemaphorePermit<'_>> {
        let turns = &self.state.search().shared.turns;
        let all = u32::try_from(turns.available_permits())?;
        Ok(turns.acquire_many(all.max(2)).await?)
    }

    /// The answers to all of [`TEXTS`], as they are sent. All of the same moment: a page loses a little of its
    /// score with time.
    async fn answers(&self, who: &Scope, as_of: i64) -> Result<Vec<String>> {
        let first = SearchPlace {
            as_of,
            rank: SearchRank::Best {
                certainty: SearchCertainty::Complete,
                score: 1e9,
            },
            page_id: PageId(uuid::Uuid::nil()),
        };
        let mut answers = Vec::new();
        for text in TEXTS {
            for typing in ["in_progress", "complete"] {
                let mut search = query(text);
                search["typing"] = typing.into();
                if !text.is_empty() {
                    search["after"] = json!(SearchCursor::from(first));
                }
                let answer = self
                    .ask(who, search)
                    .await
                    .map_err(|error| anyhow::anyhow!("{error:?}"))?;
                answers.push(format!("{text}: {}", serde_json::to_string(&answer)?));
            }
        }
        Ok(answers)
    }

    /// Pages that everybody reads, with words in different numbers.
    async fn plant(&self) -> Result<()> {
        for (title, text) in [
            ("Garden", "The garden needs water. The harbour is far."),
            ("Soup of the day", "Soup with garden herbs"),
            (
                "Harbour walk",
                "Along the harbour to the garden, then soup.",
            ),
            ("Winter", "Der Wintergarten ist warm"),
        ] {
            self.page(title, &[text]).await?;
        }
        Ok(())
    }

    /// Pages that are taken away, full of words that others have as well, and of some that nobody has.
    async fn plant_secrets(&self) -> Result<Vec<PageId>> {
        let mut secrets = Vec::new();
        for (title, text) in [
            ("Marigold", "marigold marigold garden harbour"),
            (
                "Harbour garden",
                "The harbour garden, with soup and a zinnia",
            ),
            ("Harbor", "harbor gardne soup soup soup"),
            ("Budget zinnia", "garden garden garden budget marigold"),
        ] {
            secrets.push(self.page(title, &[text]).await?);
        }
        Ok(secrets)
    }
}

fn differences(answers: &[String], wanted: &[String]) -> Vec<String> {
    let pairs = answers.iter().zip(wanted);
    let different = pairs.filter(|(answer, wanted)| answer != wanted);
    different
        .map(|(answer, wanted)| format!("{answer}\n   not {wanted}"))
        .collect()
}

/// Every way to take a page away: restricting it, moving it, and the trash.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_page_that_was_taken_away_changes_no_byte_while_the_index_still_has_it() -> Result<()> {
    let stage = Stage::new().await?;
    let owner = stage.scope(&stage.world.a.owner).await?;
    let member = stage.scope(&stage.world.a.member).await?;
    stage.plant().await?;
    let as_of = time::OffsetDateTime::now_utc().unix_timestamp();
    stage.settle().await?;
    let without = stage.answers(&member, as_of).await?;

    for way in ["restrict", "move", "trash"] {
        let secrets = stage.plant_secrets().await?;
        stage.search().desk(stage.workspace()).is_unsure();
        stage.settle().await?;
        let with = stage.answers(&member, as_of).await?;
        assert!(
            differences(&with, &without).len() > 10,
            "the secrets prove little"
        );

        let stopped = stage.stopped().await?;
        for page in &secrets {
            match way {
                "restrict" => {
                    let restricted = stage
                        .db()
                        .restrict_page(&owner, *page, RestrictKeep::OnlyMe);
                    restricted.await?;
                }
                "trash" => stage.db().trash_page(&owner, *page).await?,
                _ => {
                    let to = zettel_api::MovePage {
                        parent: stage.pages.empty.top(),
                        order: zettel_api::PageOrder::Last,
                        access_change: zettel_api::AccessChangeConsent::Accept,
                    };
                    stage.db().move_page(&owner, *page, &to).await?;
                }
            }
        }
        let behind = stage.answers(&member, as_of).await?;
        assert_eq!(
            differences(&behind, &without),
            Vec::<String>::new(),
            "{way}, behind"
        );
        drop(stopped);
        stage.settle().await?;
        let after = stage.answers(&member, as_of).await?;
        assert_eq!(differences(&after, &without), Vec::<String>::new(), "{way}");
        if way != "trash" {
            // Whoever can still open them finds them again.
            let found = stage.titles(&owner, "zinnia").await?;
            assert_eq!(
                found.len(),
                2 * (1 + usize::from(way == "move")),
                "{way}: {found:?}"
            );
        }
    }
    stage.close().await
}

/// Somebody gets access to a list that a page was on before. They never could read that page.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn whoever_comes_to_a_list_later_learns_nothing_of_what_was_there_before() -> Result<()> {
    let stage = Stage::new().await?;
    let (owner, member) = (&stage.world.a.owner, &stage.world.a.member);
    let member_id = member.id;
    let (owner, member) = (stage.scope(owner).await?, stage.scope(member).await?);
    let page = stage.page("Garden", &["The garden"]).await?;
    stage
        .db()
        .restrict_page(&owner, page, RestrictKeep::OnlyMe)
        .await?;
    let below = zettel_api::NewPage {
        parent: zettel_api::ParentRef::Page { page_id: page },
        order: zettel_api::PageOrder::Last,
        title: zettel_api::PageTitle::try_from("Marigold".to_owned())?,
        icon: None,
        markdown: None,
    };
    let secret = stage.db().create_page(&owner, &below).await?.page.node.id;
    stage.settle().await?;
    let stopped = stage.stopped().await?;
    stage
        .db()
        .restrict_page(&owner, secret, RestrictKeep::OnlyMe)
        .await?;
    let grant = SetGrant {
        grantee: Grantee::User { user_id: member_id },
        change: GrantChange::Set {
            level: AccessLevel::View,
        },
    };
    stage.db().set_page_grant(&owner, page, grant).await?;
    let answer = stage.ask(&member, query("marigolt")).await;
    let answer: SearchResponse = answer.map_err(|error| anyhow::anyhow!("{error:?}"))?;
    assert_eq!(
        (answer.hits.len(), answer.read_as.len()),
        (0, 0),
        "{answer:?}"
    );
    assert!(
        stage
            .titles(&member, "garden")
            .await?
            .contains(&"Garden".to_owned())
    );
    drop(stopped);
    stage.close().await
}

/// While the index of a workspace is being made, everybody is told how much of what they can read is in it, and
/// nothing about other pages.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nobody_is_told_that_others_have_pages_that_are_not_read_yet() -> Result<()> {
    let stage = Stage::new().await?;
    let guest = stage.scope(&stage.world.a.guest).await?;
    let member = stage.scope(&stage.world.a.member).await?;
    stage.settle().await?;
    let stopped = stage.stopped().await?;
    stage.many(1_500, "Filling", "of no interest").await?;
    let desk = stage.search().desk(stage.workspace());
    desk.is_unsure();
    let state = async |who: &Scope| {
        let answer = stage.ask(who, query("notes")).await;
        anyhow::Ok(answer.map_err(|error| anyhow::anyhow!("{error:?}"))?.index)
    };
    // The comparison needs no turn. Afterwards the keeper knows that it is behind.
    while state(&member).await? == zettel_api::IndexState::Ready {
        tokio::task::yield_now().await;
    }
    assert_eq!(state(&member).await?, zettel_api::IndexState::Building);
    assert_eq!(state(&guest).await?, zettel_api::IndexState::Ready);
    drop(stopped);
    stage.settle().await?;
    assert_eq!(state(&member).await?, zettel_api::IndexState::Ready);
    stage.close().await
}

/// Somebody makes a page while others import pages that they cannot open. What they are told of the index is about their
/// own page alone. If that is not read in time, they learn that the server has much to do, and no more: whoever has
/// changed nothing is told that all is there.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_page_of_my_own_does_not_tell_that_others_import_theirs() -> Result<()> {
    // It waits as long as on any server.
    let stage = Stage::new().await?;
    let member = stage.scope(&stage.world.a.member).await?;
    let guest = stage.scope(&stage.world.a.guest).await?;
    stage.settle().await?;
    let stopped = stage.stopped().await?;
    stage.many(1_500, "Filling", "of no interest").await?;
    let hide = "UPDATE pages SET access_list_id = $1::uuid, space_id = $2::uuid WHERE title LIKE 'Filling%'";
    let empty = stage.pages.empty;
    let hidden = [empty.list.0.to_string(), empty.id.0.to_string()];
    stage.test_db.run(hide, &[&hidden[0], &hidden[1]]).await?;
    let desk = stage.search().desk(stage.workspace());
    desk.is_unsure();
    while desk.standing() == Standing::Whole {
        tokio::task::yield_now().await;
    }
    let new = zettel_api::NewPage {
        parent: stage.pages.private.top(),
        order: zettel_api::PageOrder::Last,
        title: zettel_api::PageTitle::try_from("Zinnia".to_owned())?,
        icon: None,
        markdown: None,
    };
    stage.db().create_page(&member, &new).await?;
    let (_, open) = stage.open().await?;
    let lists = stage.db().readable_lists(&member).await?;
    assert_ne!(open.standing, Standing::Whole);
    assert!(!open.standing.is_behind_for(&lists));
    let ask = async |who: &Scope| {
        let answer = stage.ask(who, query("zinnia")).await;
        let answer = answer.map_err(|error| anyhow::anyhow!("{error:?}"))?;
        anyhow::Ok((answer.hits.len(), answer.index))
    };
    assert_eq!(ask(&member).await?, (0, IndexState::Building));
    assert_eq!(ask(&guest).await?, (0, IndexState::Ready));
    // As soon as anybody writes, their own page is there, whatever else is missing.
    drop(stopped);
    until_equal("it is there", &(1, IndexState::Ready), async || {
        ask(&member).await
    })
    .await?;
    stage.close().await
}

/// Whoever could read a page and still can does not miss it while the index has it where it was.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_page_that_is_moved_to_where_its_readers_are_stays_in_what_they_find() -> Result<()> {
    // The owner searches as well, and nobody writes what they have changed.
    let patience = Patience {
        own: Duration::ZERO,
        ..PATIENCE
    };
    let stage = Stage::with(None, patience).await?;
    let owner = stage.scope(&stage.world.a.owner).await?;
    let member = stage.scope(&stage.world.a.member).await?;
    let page = stage.page("Harbour", &["marigold"]).await?;
    stage.settle().await?;
    let stopped = stage.stopped().await?;
    // With the same people on a list of its own.
    let keep = RestrictKeep::CurrentPeople;
    stage.db().restrict_page(&owner, page, keep).await?;
    assert_eq!(stage.titles(&member, "marigold").await?, ["Harbour"]);
    stage
        .db()
        .restrict_page(&owner, page, RestrictKeep::OnlyMe)
        .await?;
    assert_eq!(stage.titles(&member, "marigold").await?, [""; 0]);
    assert_eq!(stage.titles(&owner, "marigold").await?, ["Harbour"]);
    drop(stopped);
    stage.settle().await?;
    assert_eq!(stage.titles(&member, "marigold").await?, [""; 0]);
    assert_eq!(stage.titles(&owner, "marigold").await?, ["Harbour"]);
    stage.close().await
}
