//! How much work a search is, counted and not timed.

use std::sync::Mutex;

use anyhow::{Result, anyhow};
use zettel_api::{AccessListId, SpaceId, UserId};
use zettel_index::{Asker, Comments, Index, Version};
use zettel_text::{Block, BlockKind};

use super::super::testing::query;
use super::super::wanted::Called;
use super::*;
use crate::{Cpu, CpuPanic, Lane};

/// As many pages as this has are found by "soup", and more than a search ever asks about.
const PAGES: usize = 1_300;

struct Kitchen {
    index: Arc<Index>,
    list: AccessListId,
}

impl Kitchen {
    fn new() -> Result<Self> {
        let index = Index::in_memory()?;
        let list = AccessListId::generate();
        let mut writer = index.writer()?;
        let now = OffsetDateTime::now_utc();
        for number in 0..PAGES {
            let page = PageId::generate();
            writer.put(&zettel_index::Page {
                id: page,
                version: Version(page.0),
                list,
                space: SpaceId::generate(),
                author: None,
                parent: None,
                tags: &[],
                edited: now.into(),
                created: now.into(),
                title: &format!("Soup {number}"),
                names: &[],
                body: &[Block {
                    kind: BlockKind::Text,
                    text: "Soup with salt",
                }],
                comments: &[],
                comments_given: zettel_index::Coverage::Whole,
            })?;
        }
        writer.commit()?;
        writer.close()?;
        Ok(Self {
            index: Arc::new(index),
            list,
        })
    }

    fn look(&self, search: serde_json::Value) -> Result<Look> {
        let request = serde_json::from_value(search)?;
        let wanted = Wanted::read(request, Called::default(), OffsetDateTime::now_utc());
        let wanted = wanted.map_err(|error| anyhow!("{error:?}"))?;
        Ok(Look {
            lists: ReadableLists::new([self.list], Comments::Told),
            moved: HashSet::new(),
            people: People::default(),
            filters: wanted.for_index(Vec::new()),
            asker: Asker {
                user: UserId::generate(),
                now: wanted.now.into(),
                own: HashMap::new(),
            },
            wanted: Arc::new(wanted),
        })
    }
}

/// Every order asks the database at most five times 200 for a step, and never twice about one page. Here the
/// database confirms nothing, so everything is tried that there is.
#[tokio::test]
async fn a_search_asks_about_so_many_pages_and_no_more() -> Result<()> {
    let kitchen = Kitchen::new()?;
    let cpu = Cpu::with_cores(1);
    for (text, sort) in [
        ("soup", "best"),
        ("salt soup", "best"),
        ("soup", "edited_oldest"),
        ("", "best"),
    ] {
        let mut search = query(text);
        search["sort"] = sort.into();
        let (index, asked) = (Arc::clone(&kitchen.index), kitchen.look(search)?);
        let questions = Mutex::new(Vec::new());
        let results = cpu.converse(
            Lane::Search,
            move |database| look(&index, &asked, database),
            |pages: Vec<PageId>| {
                questions.lock().unwrap().push(pages);
                async { Ok::<_, CpuPanic>(Vec::new()) }
            },
        );
        let results = results.await?.map_err(|error| anyhow!("{error:?}"))?;
        assert!(results.rows.is_empty() && !results.has_more);
        let questions = questions.into_inner()?;
        assert!(
            questions
                .iter()
                .all(|pages| (1..=200).contains(&pages.len()))
        );
        let all: Vec<PageId> = questions.concat();
        let different: HashSet<PageId> = all.iter().copied().collect();
        assert_eq!(all.len(), different.len(), "{text:?} {sort}: asked twice");
        assert_eq!(all.len(), 1_000, "{text:?} {sort}");
    }
    Ok(())
}

/// Whoever closes the dialog leaves no work behind.
#[tokio::test]
async fn a_search_ends_at_the_next_question_when_nobody_waits() -> Result<()> {
    let kitchen = Kitchen::new()?;
    let cpu = Cpu::with_cores(1);
    let (index, asked) = (Arc::clone(&kitchen.index), kitchen.look(query("soup"))?);
    let (tell, told) = std::sync::mpsc::sync_channel(1);
    let was_asked = tokio::sync::Notify::new();
    let work = cpu.converse(
        Lane::Search,
        move |database| {
            let stopped = matches!(look(&index, &asked, database), Err(Stop::InVain));
            tell.send(stopped).unwrap();
        },
        |_| {
            was_asked.notify_one();
            std::future::pending::<Result<Vec<Confirmed>, CpuPanic>>()
        },
    );
    tokio::select! {
        _ = work => panic!("nobody has answered"),
        () = was_asked.notified() => {}
    }
    let stopped = tokio::task::spawn_blocking(move || told.recv());
    assert!(stopped.await??);
    // And its place is free.
    cpu.run(Lane::Search, || ()).await?;
    Ok(())
}
