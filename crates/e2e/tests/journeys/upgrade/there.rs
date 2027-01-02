//! What the people of the small server find on a later one. Each kind of thing is read as they would read it, through
//! a route, and none of these checks holds on a server that does not have what `shipped-data` wrote.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

use anyhow::{Context as _, Result, ensure};
use zettel_api::{
    AddComment, AddedComment, AiAgreement, AiKeyState, AiOverview, AiStanding, Block, BlockContent,
    CommentSaid, FileList, Import, ImportList, ImportStatus, Inline, KeptVersion, LinkPreviewList,
    LinkPreviewState, LoginRequest, MarkdownBody, Me, MemberList, NotificationAbout,
    NotificationList, PageBody, PageId, PageList, PagePublicLinks, PreviewTitle, PublicBlock,
    PublicContent, PublicInline, PublicLink, PublicLinkAddress, PublicPage, PublicReach,
    SearchRequest, SearchResponse, SessionKind, ShownAddress, TagList, ThreadList,
    ThreadWithComments, Unread, VersionList, VersionMarkdown, VersionName, WorkspaceRole,
};
use zettel_e2e::{Member, Person, Server, Site, shipped, typed, until};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PASSWORD, words};

use super::Shipped;

/// Somebody of the fixtures signs in with their password, at a new browser.
pub(super) async fn sign_in(server: &Server, name: &str) -> Result<(Person, Me)> {
    let person = Person::stranger(server.url())?;
    let login = LoginRequest {
        email: typed(&format!("{name}@example.org"))?,
        password: typed(PASSWORD)?,
        kind: SessionKind::Browser,
    };
    let me: Me = person.call("start_session", &[]).body(&login).get().await?;
    Ok((person, me))
}

/// Bytes that no file has any more. The small server was killed with some of them left, which the data has to have
/// like a row in every other table, and the next server takes them away.
const LEFT_OVER: &str = "SELECT blob_id::text FROM dropped_blobs
     UNION ALL
     SELECT c.blob_id::text FROM blob_chunks c
      WHERE NOT EXISTS (SELECT 1 FROM blobs b WHERE b.workspace_id = c.workspace_id AND b.id = c.blob_id)";

/// The name that somebody gave a version.
fn name(version: &KeptVersion) -> Option<&str> {
    version.name.as_ref().map(VersionName::as_str)
}

/// A line for each paragraph of a page.
fn lines(markdown: &str) -> Vec<&str> {
    markdown.lines().filter(|line| !line.is_empty()).collect()
}

/// The people of the first workspace on a later server, and its pages by their titles.
pub(super) struct There<'a> {
    pub(super) server: &'a Server,
    pub(super) db: &'a TestDb,
    pub(super) root: Person,
    pub(super) owner: Member,
    pub(super) member: Member,
    pub(super) guest: Member,
    guest_is: Me,
    pages: BTreeMap<String, PageId>,
}

type Check<'a> = Pin<Box<dyn Future<Output = Result<()>> + 'a>>;

impl<'a> There<'a> {
    pub(super) async fn new(server: &'a Server, db: &'a TestDb) -> Result<Self> {
        let (member, me) = sign_in(server, "member-a").await?;
        let [workspace] = &me.workspaces[..] else {
            anyhow::bail!("{me:?}");
        };
        let member = member.member_of(workspace.id);
        let pages = member.tree().await?.into_iter();
        let (guest, guest_is) = sign_in(server, "guest-a").await?;
        Ok(Self {
            server,
            db,
            root: sign_in(server, "root").await?.0,
            owner: sign_in(server, "owner-a").await?.0.member_of(workspace.id),
            guest: guest.member_of(workspace.id),
            guest_is,
            pages: pages.map(|page| (page.title.into(), page.id)).collect(),
            member,
        })
    }

    pub(super) fn page(&self, title: &str) -> Result<PageId> {
        let page = self.pages.get(title).copied();
        page.with_context(|| format!("the member sees no page {title}"))
    }

    async fn read(&self, title: &str) -> Result<String> {
        let read = self.member.call("read_page", &[&self.page(title)?]);
        Ok(read.get::<MarkdownBody>().await?.markdown)
    }

    /// Every check with what it is about and the first data file that has it: an older file is not asked, since
    /// it never gets those rows. All the others run, so that one run says everything that is gone.
    pub(super) async fn missing(&self, small: Shipped) -> Vec<String> {
        let checks: [(Shipped, &str, Check<'_>); 39] = [
            (Shipped::V0_1, "the text of the plan", Box::pin(self.text())),
            (Shipped::V0_1, "its history", Box::pin(self.history())),
            (Shipped::V0_1, "its file", Box::pin(self.file())),
            (Shipped::V0_1, "its tag", Box::pin(self.tag())),
            (Shipped::V0_1, "the comments", Box::pin(self.comments())),
            (Shipped::V0_1, "the inbox", Box::pin(self.inbox_of(small))),
            (
                Shipped::V0_1,
                "the public link",
                Box::pin(self.public_link()),
            ),
            (Shipped::V0_1, "the assistant", Box::pin(self.assistant())),
            (
                Shipped::V0_1,
                "the old mentions",
                Box::pin(self.old_mentions(small)),
            ),
            (Shipped::V0_1, "search", Box::pin(self.search())),
            (Shipped::V0_1, "the import", Box::pin(self.import(small))),
            (
                Shipped::V0_1,
                "the preview of a link",
                Box::pin(self.preview()),
            ),
            (
                Shipped::V0_1,
                "who came by a provider",
                Box::pin(self.newcomer()),
            ),
            (
                Shipped::V0_1,
                "the page that was recovered",
                Box::pin(self.recovered()),
            ),
            (
                Shipped::V0_1,
                "what a program wrote",
                Box::pin(self.by_a_program()),
            ),
            (
                Shipped::V0_1,
                "the words deleted unseen",
                Box::pin(self.unseen_words()),
            ),
            (Shipped::V0_1, "what is stored", Box::pin(self.sound())),
            (Shipped::V0_3, "a kept address", Box::pin(self.kept_link())),
            (
                Shipped::V0_3,
                "a conversation",
                Box::pin(self.conversation()),
            ),
            (
                Shipped::V0_3,
                "who came by the list",
                Box::pin(self.listed()),
            ),
            (Shipped::V0_3, "the rule of an admin", Box::pin(self.rule())),
            (
                Shipped::V0_3_1,
                "an address without a key",
                Box::pin(self.plain_link()),
            ),
            (
                Shipped::V0_3_1,
                "the comments on words",
                Box::pin(self.on_words()),
            ),
            (
                Shipped::V0_3_1,
                "the page that was moved",
                Box::pin(self.moved()),
            ),
            (
                Shipped::V0_3_1,
                "every address",
                Box::pin(self.addresses(small)),
            ),
            (Shipped::V0_3_2, "a database", Box::pin(self.garden())),
            (
                Shipped::V0_3_2,
                "what was taken out of it",
                Box::pin(self.taken_out()),
            ),
            (Shipped::V0_3_2, "an answer", Box::pin(self.answer())),
            (
                Shipped::V0_3_2,
                "a mention in a page",
                Box::pin(self.mentioned()),
            ),
            (Shipped::V0_3_2, "a note of a folder", Box::pin(self.note())),
            (
                Shipped::V0_3_2,
                "what the model made",
                Box::pin(self.meanings()),
            ),
            (
                Shipped::V0_3_2,
                "the secret keys",
                Box::pin(self.secret_keys()),
            ),
            (
                Shipped::V0_3_3,
                "a model of an admin's own",
                Box::pin(self.own_model()),
            ),
            (Shipped::Next, "the formulas", Box::pin(self.formulas())),
            (
                Shipped::Next,
                "the video and the sound",
                Box::pin(self.recordings()),
            ),
            (
                Shipped::Next,
                "the rows in a page",
                Box::pin(self.rows_in_a_page()),
            ),
            (
                Shipped::Next,
                "a link with values",
                Box::pin(self.public_values()),
            ),
            (
                Shipped::Next,
                "what a deleted account left",
                Box::pin(self.deleted_account()),
            ),
            (
                Shipped::Next,
                "what came from Notion",
                Box::pin(self.notion()),
            ),
        ];
        let mut missing = Vec::new();
        for (since, what, check) in checks {
            if since > small {
                continue;
            }
            if let Err(error) = check.await {
                missing.push(format!("{what}: {error:#}"));
            }
        }
        missing
    }

    /// The words, the mention of the guest and the link to another page, which knows of it.
    async fn text(&self) -> Result<()> {
        let (plan, notes) = (self.page("Plan")?, self.page("Notes for Gus")?);
        let read = self.read("Plan").await?;
        ensure!(read.contains(shipped::PLAN), "it says {read:?}");
        let body: PageBody = self.member.call("get_page_blocks", &[&plan]).get().await?;
        let guest = self.guest_is.user_id;
        let asks = |block: &Block| {
            let BlockContent::Paragraph { text } = &block.content else {
                return false;
            };
            let mentions = |piece: &Inline| matches!(piece, Inline::Mention { user_id, .. } if *user_id == guest);
            text.iter().any(mentions) && text.contains(&Inline::PageLink { page_id: notes })
        };
        ensure!(body.blocks.iter().any(asks), "{:?}", body.blocks);
        let linked = self.member.call("list_page_backlinks", &[&notes]);
        let linked = linked.get::<PageList>().await?.items;
        ensure!(linked.iter().any(|page| page.id == plan), "{linked:?}");
        Ok(())
    }

    /// The version with a name still has the first plan in it.
    async fn history(&self) -> Result<()> {
        let plan = self.page("Plan")?;
        let list = self.member.call("list_versions", &[&plan]);
        let versions = list.get::<VersionList>().await?.items;
        let mut kept = versions
            .iter()
            .filter(|version| name(version) == Some(shipped::VERSION));
        let kept = kept
            .next()
            .with_context(|| format!("no version has the name: {versions:?}"))?
            .id;
        let read = self.member.call("read_version", &[&plan, &kept]);
        let read = read.get::<VersionMarkdown>().await?.markdown;
        ensure!(lines(&read) == shipped::FIRST_PLAN, "it says {read:?}");
        Ok(())
    }

    async fn file(&self) -> Result<()> {
        let plan = self.page("Plan")?;
        let (name, bytes) = shipped::FILE;
        let files: FileList = self.member.call("list_files", &[&plan]).get().await?;
        let mut tickets = files.items.iter().filter(|file| file.name.as_str() == name);
        let tickets = tickets
            .next()
            .with_context(|| format!("it is not among {files:?}"))?
            .id;
        let download = self.member.call("download_file", &[&plan, &tickets]);
        ensure!(download.bytes().await? == bytes, "it has other bytes");
        Ok(())
    }

    async fn tag(&self) -> Result<()> {
        let tags = self
            .member
            .call("list_tags_on_page", &[&self.page("Plan")?]);
        let tags = tags.get::<TagList>().await?.items;
        let names: Vec<&str> = tags.iter().map(|tag| tag.name.as_str()).collect();
        ensure!(names == [shipped::TAG], "the page has {names:?}");
        Ok(())
    }

    /// The guest reads the thread that they answered in.
    async fn comments(&self) -> Result<()> {
        let page = self.page("Notes for Gus")?;
        let threads: ThreadList = self.guest.call("list_threads", &[&page]).get().await?;
        let [thread] = &threads.items[..] else {
            anyhow::bail!("{threads:?}");
        };
        let thread = self.guest.call("get_thread", &[&page, &thread.id]);
        let thread: ThreadWithComments = thread.get().await?;
        let said: Vec<&CommentSaid> = thread.items.iter().map(|it| &it.said).collect();
        // There is nothing in these words that Markdown writes in another way.
        let expected = shipped::THREAD.map(|line| {
            let markdown = line.to_owned();
            let text = words(line).try_into();
            text.map(|text| CommentSaid::Text { text, markdown })
        });
        let [question, answer] = expected;
        ensure!(said == [&question?, &answer?], "{said:?}");
        Ok(())
    }

    /// A server up to 0.1.1 told nobody of anything.
    async fn inbox_of(&self, small: Shipped) -> Result<()> {
        match small {
            Shipped::Tree | Shipped::V0_1 => self.inbox().await,
            Shipped::V0_3 | Shipped::V0_3_1 | Shipped::V0_3_2 | Shipped::V0_3_3 | Shipped::Next => {
                self.told().await
            }
        }
    }

    /// **Nobody is told of a comment from before the upgrade.** A notification is made when a comment is written
    /// or changed, and no migration makes one: whoever wrote in the thread of the older server, and whoever
    /// made its page, has an inbox with nothing in it.
    async fn inbox(&self) -> Result<()> {
        for (who, name) in [
            (&self.owner, "the owner"),
            (&self.member, "the member"),
            (&self.guest, "the guest"),
        ] {
            let told: NotificationList = who.call("list_notifications", &[]).get().await?;
            ensure!(told.items.is_empty(), "{name}: {told:?}");
            let count = who.call("get_notification_count", &[]);
            let unread: Unread = count.get().await?;
            ensure!(unread.is_nothing(), "{name} counts {unread:?}");
        }
        Ok(())
    }

    /// The owner answers in the thread that the older server stored. The member, who asked there, and the
    /// guest, who answered, are told of an answer: who wrote before it is read from the comments of then.
    pub(super) async fn answered(&self) -> Result<()> {
        self.inbox().await?;
        let page = self.page("Notes for Gus")?;
        let threads: ThreadList = self.owner.call("list_threads", &[&page]).get().await?;
        let [thread] = &threads.items[..] else {
            anyhow::bail!("{threads:?}");
        };
        let answer = AddComment {
            thread_id: Some(thread.id),
            markdown: Some("Then we sail.".to_owned().try_into()?),
            ..AddComment::default()
        };
        let add = self.owner.call("add_comment", &[&page]).body(&answer);
        let written = add.get::<AddedComment>().await?.comment;
        for (who, name) in [(&self.member, "the member"), (&self.guest, "the guest")] {
            let told: NotificationList = who.call("list_notifications", &[]).get().await?;
            let [one] = &told.items[..] else {
                anyhow::bail!("{name}: {told:?}");
            };
            let NotificationAbout::Reply { thread_id, comment } = &one.about else {
                anyhow::bail!("{name}: {one:?}");
            };
            let is_the_answer = (*thread_id, comment.id) == (thread.id, written.id);
            ensure!(is_the_answer && one.page.page_id == page, "{name}: {one:?}");
            let count = who.call("get_notification_count", &[]);
            let unread: Unread = count.get().await?;
            ensure!(unread == Unread::counted(1), "{name} counts {unread:?}");
        }
        let told = self.owner.call("list_notifications", &[]);
        let told: NotificationList = told.get().await?;
        ensure!(told.items.is_empty(), "the owner: {told:?}");
        Ok(())
    }

    /// Whoever made the link finds it in the list of its page, opened once by then: the one without a name. Nothing
    /// is kept of its address, so this server has none to show again, and says so in the list and when it is asked
    /// for one.
    async fn listed_link(&self) -> Result<()> {
        let plan = self.page("Plan")?;
        let list = self.owner.call("list_page_public_links", &[&plan]);
        let listed: PagePublicLinks = list.get().await?;
        let unnamed = |link: &&PublicLink| link.settings.name.is_none();
        let mut unnamed = listed.items.iter().filter(unnamed);
        let (Some(link), None) = (unnamed.next(), unnamed.next()) else {
            anyhow::bail!("{listed:?}");
        };
        ensure!(link.settings.shows == PublicReach::PageAndBelow, "{link:?}");
        ensure!(link.opened > 0 && link.last_opened_at.is_some(), "{link:?}");
        ensure!(link.address == PublicLinkAddress::ShownOnce, "{link:?}");
        let read = self
            .owner
            .call("read_public_link_address", &[&plan, &link.id]);
        let read: ShownAddress = read.get().await?;
        ensure!(matches!(read, ShownAddress::ShownOnce), "it showed one");
        Ok(())
    }

    /// Somebody without an account opens the link that they were sent.
    async fn public_link(&self) -> Result<()> {
        self.listed_link().await?;
        let visitor = Person::stranger(self.server.url())?;
        let open = visitor.call("open_public_link", &[&shipped::link()]);
        let page: PublicPage = open.get().await?;
        ensure!(page.page.title.as_str() == "Plan", "{page:?}");
        let is_the_plan = |block: &PublicBlock| {
            let PublicContent::Paragraph { text } = &block.content else {
                return false;
            };
            let says = |piece: &PublicInline| matches!(piece, PublicInline::Text { text, .. } if text == shipped::PLAN);
            text.iter().any(says)
        };
        ensure!(page.blocks.iter().any(is_the_plan), "{:?}", page.blocks);
        Ok(())
    }

    /// The connection is there with a key that the server can open, and the member's consent stands.
    async fn assistant(&self) -> Result<()> {
        let overview: AiOverview = self.root.call("get_assistant_overview", &[]).get().await?;
        let mut connections = overview.connections.iter();
        let connection = connections.find(|it| it.name.as_str() == shipped::CONNECTION);
        let connection = connection.context("the connection is gone")?;
        let (_, end) = shipped::PROVIDER_KEY.split_at(shipped::PROVIDER_KEY.len() - 4);
        let opens = AiKeyState::Set {
            last_four: Some(end.to_owned()),
        };
        ensure!(connection.key == opens, "{:?}", connection.key);
        let standing: AiStanding = self.member.call("get_assistant", &[]).get().await?;
        let AiStanding::On {
            model, agreement, ..
        } = standing
        else {
            anyhow::bail!("it is off");
        };
        ensure!(model.as_str() == shipped::MODEL, "{model:?}");
        ensure!(
            matches!(agreement, AiAgreement::Given { .. }),
            "{agreement:?}"
        );
        Ok(())
    }

    /// The index is made anew by a server that has none, which takes a moment.
    async fn search(&self) -> Result<()> {
        let plan = self.page("Plan")?;
        let request = SearchRequest {
            text: typed(shipped::WORD)?,
            ..SearchRequest::default()
        };
        until("search finds the plan by a word of its text", async || {
            let search = self.member.call("search_pages", &[]).body(&request);
            let found: SearchResponse = search.get().await?;
            Ok(found
                .items
                .iter()
                .any(|hit| hit.id == plan && hit.snippet.is_some()))
        })
        .await
    }

    /// The owner sees how it ended, and the member reads the note.
    async fn import(&self, small: Shipped) -> Result<()> {
        let imports = self
            .owner
            .call("list_imports", &[])
            .get::<ImportList>()
            .await?
            .items;
        let imported = |import: &Import| {
            let ImportStatus::Done { outcome, .. } = &import.status else {
                return None;
            };
            Some(outcome.imported)
        };
        let ended: Vec<u32> = imports.iter().filter_map(imported).collect();
        // The newest first: the export of Zettel that the owner brought later has one page, and so has the folder after it.
        let expected: &[u32] = match small {
            Shipped::Tree | Shipped::V0_1 | Shipped::V0_3 => &[2],
            Shipped::V0_3_1 => &[1, 2],
            Shipped::V0_3_2 | Shipped::V0_3_3 => &[1, 1, 2],
            // And before them what came from Notion: a page, a database and its row.
            Shipped::Next => &[3, 1, 1, 2],
        };
        ensure!(ended == expected, "{imports:?}");
        let (title, text) = shipped::NOTE;
        let read = self.read(title).await?;
        ensure!(lines(&read) == [text], "it says {read:?}");
        Ok(())
    }

    async fn preview(&self) -> Result<()> {
        let plan = self.page("Plan")?;
        let list = self.member.call("list_previews", &[&plan]);
        let previews = list.get::<LinkPreviewList>().await?.items;
        let [preview] = &previews[..] else {
            anyhow::bail!("{previews:?}");
        };
        ensure!(preview.state == LinkPreviewState::Ready, "{preview:?}");
        let shown = preview.shown.as_ref().context("nothing to show")?;
        let title = shown.title.as_ref().map(PreviewTitle::as_str);
        ensure!(title == Some(Site::TITLE), "{shown:?}");
        let picture = shown.picture.context("no picture")?;
        let picture = self.member.call("download_file", &[&plan, &picture]);
        ensure!(picture.bytes().await? == Site::PICTURE, "another picture");
        Ok(())
    }

    /// She is a member as the rule for her group made her.
    async fn newcomer(&self) -> Result<()> {
        let members: MemberList = self.owner.call("list_members", &[]).get().await?;
        let members = members.items;
        let mut she = members
            .iter()
            .filter(|member| member.email.as_str() == shipped::NEWCOMER);
        let she = she
            .next()
            .with_context(|| format!("she is not among {members:?}"))?;
        ensure!(she.role == WorkspaceRole::Member, "{she:?}");
        Ok(())
    }

    async fn recovered(&self) -> Result<()> {
        let read = self.read("Budget").await?;
        ensure!(lines(&read) == shipped::BUDGET, "it says {read:?}");
        Ok(())
    }

    async fn by_a_program(&self) -> Result<()> {
        let (title, line) = shipped::LIST;
        let read = self.read(title).await?;
        ensure!(lines(&read) == [line], "it says {read:?}");
        Ok(())
    }

    /// The server that noted them was killed. This one puts them back.
    async fn unseen_words(&self) -> Result<()> {
        until("the words are back on the page", async || {
            Ok(self.read("Minutes").await?.contains(shipped::UNSEEN.trim()))
        })
        .await
    }

    /// The bytes of the file that was gone go, and `zettel verify` finds nothing damaged and opens the key.
    async fn sound(&self) -> Result<()> {
        until("the bytes that no file has are gone", async || {
            Ok(self.db.texts(LEFT_OVER, &[]).await?.is_empty())
        })
        .await?;
        let verified = self.server.settings().run(&["verify"]).await?;
        let opens = "Keys of connections to providers: 1. All of them open.";
        ensure!(
            verified.code == 0 && verified.out.contains(opens),
            "{verified:?}"
        );
        Ok(())
    }
}
