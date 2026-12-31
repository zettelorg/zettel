//! Somebody who changes one thing after the other, and notes what was answered.

use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use proptest::test_runner::{RngAlgorithm, TestRng};
use serde_json::json;
use tokio::sync::watch;
use tokio::task::JoinSet;
use zettel_api::{
    AccessChangeConsent, AccessChanged, AccessLevel, AddedComment, ApiErrorCode, BlockColor,
    ChangePage, ChangeTag, CreatedPage, CreatedPublicLink, DuplicatePage, DuplicatedPage, Grantee,
    Group, GroupInput, KeptVersion, MarkdownWrite, MovePage, NewPlace, NewTag, Page, PageEdit,
    PageId, PageMove, ParentRef, PublicLinkSettings, PublicReach, RenameVersion, RestrictKeep,
    RestrictPage, StoredFile, SubpageCopy, Tag, TagEdit, TagsOfPage, Thread, TokenScope, UserId,
    VersionId, VersionList, WriteMarkdown, WrittenMarkdown,
};
use zettel_e2e::{
    Assistant, Call, CallError, Commit, Member, Person, Speaks, Stage, Wire, refused, typed, until,
};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, AssistantWorld, Fixture, TestSpace, Tree};

use super::assistant::{self, Hands, MODELS, Notes};
use super::book::{Book, Change, Made, TagChange, line_of, with_a_file};
use super::by_assistant;
use super::picture::PICTURE;
use super::rules::{self, Rules};

mod databases;
mod words;

/// What became of a change that was not answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fate {
    Stored,
    Undone,
}

/// Somebody with a space of their own, so that nobody else changes what they have written.
#[derive(Debug)]
pub(crate) struct Writer {
    member: Member,
    id: UserId,
    /// Their id, as the database writes it.
    user: String,
    /// The admin of the server, for whoever is that as well, and the id of that account.
    root: Option<(Person, UserId)>,
    /// Of a token for their AI assistant, which makes their changes then.
    secret: Option<String>,
    /// While it is connected. It may make only so many changes in a row, and then they go on by themselves.
    assistant: Option<Assistant>,
    space: TestSpace,
    /// Somebody who reads their space and writes nothing: their comments mention this person, who is told.
    reader: UserId,
    book: Book,
    /// The book with the change that was sent and not answered.
    unanswered: Option<(Change, Book)>,
}

impl Writer {
    /// Five people in two workspaces, all of whom may do everything there. The owners have an AI assistant of their
    /// own, and choose the model of the one that the workspace has. The admins are admins of the server as well.
    pub(crate) async fn several(stage: &Stage) -> Result<Vec<Self>> {
        Self::several_at(stage, &[stage.server.url()]).await
    }

    /// The same, spread over several servers.
    pub(crate) async fn several_at(stage: &Stage, servers: &[String]) -> Result<Vec<Self>> {
        let world = &stage.world;
        let (a, b) = (&world.a, &world.b);
        let people = [
            (a, &a.owner),
            (a, &a.admin),
            (a, &world.both),
            (b, &b.owner),
            (b, &b.admin),
        ];
        let mut connections = Vec::new();
        for workspace in [a, b] {
            let assistant = AssistantWorld::create(&stage.db, workspace).await?;
            assistant.offer(&stage.db, MODELS[1]).await?;
            connections.push((workspace.id, assistant.connection));
        }
        let mut writers = Vec::new();
        for ((workspace, actor), server) in people.into_iter().zip(servers.iter().cycle()) {
            let used = connections.iter().find(|(id, _)| *id == workspace.id);
            let (_, connection) = used.context("a workspace without an assistant")?;
            let mut writer = Self::new(&stage.db, server.clone(), workspace, actor).await?;
            if actor.id == workspace.owner.id {
                writer.book = Book::of(
                    writer.book.name(),
                    Notes::of_the_owner(*connection),
                    Rules::default(),
                );
            } else if actor.id == workspace.admin.id {
                writer.book = Book::of(
                    writer.book.name(),
                    Notes::of_an_admin_of_the_server(),
                    Rules::of_an_admin_of_the_server(),
                );
                let root = &world.instance_admin;
                writer.root = Some((Person::signed_in(server.clone(), root)?, root.id));
            }
            writers.push(writer);
        }
        for owner in [0, 3] {
            writers[owner].get_token().await?;
        }
        Ok(writers)
    }

    async fn new(db: &TestDb, server: String, workspace: &Fixture, actor: &Actor) -> Result<Self> {
        let name = format!(
            "{}-{}",
            actor.email.split('@').next().unwrap(),
            workspace.slug
        );
        let tree = Tree::new(db, workspace);
        let space = tree.team_space(&name).await?;
        let user = Grantee::User { user_id: actor.id };
        tree.grant(space.list, user, AccessLevel::Full).await?;
        let reader = workspace.member.id;
        let user = Grantee::User { user_id: reader };
        tree.grant(space.list, user, AccessLevel::View).await?;
        Ok(Self {
            member: Person::signed_in(server, actor)?.member_of(workspace.id),
            id: actor.id,
            user: actor.id.0.to_string(),
            root: None,
            secret: None,
            assistant: None,
            space,
            reader,
            book: Book::of(&name, Notes::default(), Rules::default()),
            unanswered: None,
        })
    }

    /// Writes until there is no answer, or `is_over` says so. `seed` decides what. `answered` counts the
    /// answers of everybody.
    async fn write(
        mut self,
        seed: u64,
        answered: watch::Sender<u32>,
        is_over: watch::Receiver<bool>,
    ) -> Result<Self> {
        let mut dice = dice(seed);
        while !*is_over.borrow() {
            let change = self.book.change(Book::KINDS, &mut dice);
            match self.send(change).await {
                Ok(made) => {
                    self.book = self.book.after(change, made);
                    answered.send_modify(|count| *count += 1);
                }
                // A promise: nothing was done.
                Err(CallError::Refused(body))
                    if [ApiErrorCode::Unavailable, ApiErrorCode::PageBusy].contains(&body.code) => {
                }
                Err(CallError::Refused(body)) if body.code == ApiErrorCode::RateLimited => {
                    ensure!(self.assistant.take().is_some(), "{body:?}");
                }
                Err(CallError::Refused(body)) if body.code == ApiErrorCode::OutcomeUnknown => {
                    self.unanswered = Some((change, self.book.after(change, None)));
                    return Ok(self);
                }
                // Somebody who never got through has changed nothing.
                Err(CallError::Unreachable(_)) => return Ok(self),
                Err(CallError::Lost(_)) => {
                    self.unanswered = Some((change, self.book.after(change, None)));
                    return Ok(self);
                }
                Err(other @ (CallError::Refused(_) | CallError::Wrong(_))) => {
                    return Err(other).with_context(|| format!("{change:?} of {:?}", self.book));
                }
            }
        }
        Ok(self)
    }

    /// Makes a change of every kind while the `COMMIT` of each is lost, or its answer, so that the server never learns how
    /// it went. The wire knows it by what its transaction says: the id of whoever asks for it, as it is sent to Postgres.
    /// Returns what became of each that nobody made again. For an assistant the server does that by itself, under the
    /// same name, and says that it is done: then it is there, and once.
    ///
    /// Not every transaction says who asks: one that makes a tag for somebody at a browser does not. One
    /// of a change that has a name stores that name first, with the id. So they name their changes from
    /// here on, as the web page does.
    pub(crate) async fn lose_every_answer(
        &mut self,
        db: &TestDb,
        (wire, commit): (&Wire, Commit),
    ) -> Result<Vec<Fate>> {
        self.name_changes();
        self.connect().await?;
        let mut dice = dice(0);
        let mut fates = Vec::new();
        for kind in 0..Book::OF_ONE_COMMIT {
            // One token makes only so many changes in a row.
            if self.secret.is_some() && kind % 6 == 0 {
                self.get_token().await?;
                self.connect().await?;
            }
            // Until there is something that it can be done with.
            let change = loop {
                if let Some(change) = self.book.think_of(kind, &mut dice) {
                    break change;
                }
                // The next `COMMIT` of theirs that is lost has to be that of the change.
                let other = self.book.change(Book::OVER_WITH_THE_ANSWER, &mut dice);
                self.book = self.book.after(other, self.send(other).await?);
            };
            wire.set(commit.of(self.asks_for(change).0.as_bytes()));
            if self.is_for_the_assistant(change) {
                let made = self.send(change).await;
                let made = made.with_context(|| format!("{change:?}, {commit:?}"))?;
                wire.has_failed().await?;
                self.book = self.book.after(change, made);
                self.compare(db).await?;
                continue;
            }
            let code = refused(self.send(change).await)?;
            ensure!(code == ApiErrorCode::OutcomeUnknown, "{change:?}: {code:?}");
            self.unanswered = Some((change, self.book.after(change, None)));
            fates.extend(self.compare(db).await?);
        }
        Ok(fates)
    }

    /// From now on each change of theirs has a name of its own.
    fn name_changes(&mut self) {
        self.member.name_changes();
        if let Some((root, _)) = &mut self.root {
            root.name_changes();
        }
    }

    /// A comment that says `title` and mentions the one who only reads.
    fn says(&self, title: &str) -> serde_json::Value {
        json!([
            { "type": "text", "text": title, "marks": [] },
            { "type": "mention", "id": null, "user_id": self.reader },
        ])
    }

    /// Who asks the server for a change: the admin of the server for a connection to a provider and for a rule, which
    /// are the server's, and they themselves for everything else, also through their assistant.
    fn asks_for(&self, change: Change) -> UserId {
        let by_root = matches!(change, Change::Rules(_))
            || matches!(change, Change::Assistant(change) if change.is_of_the_server());
        let root = self.root.as_ref().filter(|_| by_root);
        root.map_or(self.id, |(_, id)| *id)
    }

    /// Makes a token for their assistant.
    async fn get_token(&mut self) -> Result<()> {
        let token = self.member.make_token("AI", TokenScope::Admin).await?;
        self.secret = Some(token.secret.expose().to_owned());
        Ok(())
    }

    /// Connects the assistant, if they have one. A server that was started again does not know it.
    async fn connect(&mut self) -> Result<()> {
        self.assistant = match &self.secret {
            None => None,
            Some(secret) => {
                let server = self.member.person().server();
                Some(Assistant::connect(server, secret, Speaks::Newest).await?)
            }
        };
        Ok(())
    }

    /// Whether their assistant makes this change for them.
    fn is_for_the_assistant(&self, change: Change) -> bool {
        self.assistant.is_some()
            && by_assistant::call(&self.book, self.space.top(), change).is_some()
    }

    /// Asks the server for a change, and says what is new with it.
    async fn send(&self, change: Change) -> Result<Option<Made>, CallError> {
        if let Some(assistant) = &self.assistant
            && let Some(tool) = by_assistant::call(&self.book, self.space.top(), change)
        {
            return by_assistant::send(assistant, change, tool).await;
        }
        let call = |operation, page| self.member.call(operation, &[&self.book.id(page)]);
        let place = |below: Option<u32>| match below {
            Some(page) => ParentRef::Page {
                page_id: self.book.id(page),
            },
            None => self.space.top(),
        };
        let title = self.book.next_title();
        match change {
            Change::Write { below } => {
                let page = self.member.write_page(place(below), &title);
                return page.await.map(|page| Some(Made::Page(page)));
            }
            Change::WriteWithFile { below } => {
                let mut new = with_a_file(&title);
                new["title"] = json!(title);
                new["parent_page_id"] = json!(self.book.id(below));
                let new = self.member.call("create_page", &[]).body(&new);
                let page = new.get::<CreatedPage>().await?.id;
                return Ok(Some(Made::Page(page)));
            }
            Change::Rename(page) => {
                let title = typed(&title)?;
                let edit = ChangePage::from(PageEdit::of_title(title, None));
                call("change_page", page).body(&edit).get::<Page>().await?;
            }
            Change::Move { page, below } => {
                let to = MovePage::from(PageMove {
                    place: NewPlace::first_in(place(below)),
                    access_change: AccessChangeConsent::Accept,
                });
                let to = call("move_page", page).body(&to);
                agreed(to).get::<Page>().await?;
            }
            Change::Restrict(page) => {
                let keep = RestrictKeep::OnlyMe;
                let restrict = call("restrict_page", page).body(&RestrictPage { keep });
                restrict.get::<AccessChanged>().await?;
            }
            Change::Inherit(page) => {
                let inherit = agreed(call("inherit_page_access", page));
                inherit.get::<AccessChanged>().await?;
            }
            Change::Publish(page) => {
                let settings = PublicLinkSettings {
                    name: None,
                    shows: PublicReach::PageAndBelow,
                    ends_at: None,
                };
                let publish = call("create_public_link", page).body(&settings);
                publish.get::<CreatedPublicLink>().await?;
            }
            Change::TakeBack(page) => call("revoke_page_public_links", page).done().await?,
            Change::Trash(page) => call("trash_page", page).get::<Page>().await.map(drop)?,
            Change::Restore(page) => {
                let restore = call("restore_page", page).body(&MovePage::default());
                agreed(restore).get::<Page>().await?;
            }
            Change::Delete(page) => call("delete_page", page).done().await?,
            Change::Duplicate(page) => {
                let subpages = SubpageCopy::All;
                let copy = call("duplicate_page", page).body(&DuplicatePage { subpages });
                copy.get::<DuplicatedPage>().await?;
            }
            Change::Upload(page) => {
                // More than one piece, and different each time.
                let bytes = title.repeat(300_000 / title.len());
                let upload = call("upload_file", page).query("name", &title);
                upload.file(bytes.into()).get::<StoredFile>().await?;
            }
            Change::Text(page) => {
                let markdown = line_of(&title);
                let write = call("write_page", page)
                    .body(&WriteMarkdown::from(MarkdownWrite::append(markdown)));
                write.get::<WrittenMarkdown>().await?;
            }
            Change::NameVersion(page) => {
                let page = self.book.id(page);
                let version = self.oldest_version(page).await?;
                let name = typed(&title)?;
                let rename = self.member.call("rename_version", &[&page, &version]);
                rename
                    .body(&RenameVersion { name })
                    .get::<KeptVersion>()
                    .await?;
            }
            Change::MakeGroup => {
                let name = typed(&title)?;
                let group = self.member.call("create_group", &[]);
                group.body(&GroupInput { name }).get::<Group>().await?;
            }
            Change::Comment(page) => {
                let new = json!({ "text": self.says(&title) });
                let comment = call("add_comment", page).body(&new);
                comment.get::<AddedComment>().await?;
            }
            Change::CommentWords(page) => {
                let new = json!({ "start": WORDS.0, "end": WORDS.1, "text": self.says(&title) });
                let thread: Thread = call("create_thread", page).body(&new).get().await?;
                return Ok(Some(Made::Thread(thread.id)));
            }
            Change::Uncomment(at) => {
                let (page, thread) = self.book.thread(at);
                let delete = self.member.call("delete_thread", &[&page, &thread]);
                delete.done().await?;
            }
            Change::Tag(change) => return self.send_tag(change).await,
            Change::Database(change) => return self.send_database(change).await,
            Change::Rules(change) => {
                let root = self.root.as_ref().map(|(root, _)| root);
                self.book.rules().send(change, root, &title).await?;
            }
            Change::Assistant(change) => {
                let hands = Hands {
                    member: &self.member,
                    root: self.root.as_ref().map(|(root, _)| root),
                    space: self.space.id,
                };
                let made = assistant::send(self.book.assistant(), change, &hands, &title);
                return Ok(made.await?.map(Made::Assistant));
            }
        }
        Ok(None)
    }

    /// The one that is always the same, however many follow. The server makes it some time after the answer to the first
    /// text.
    async fn oldest_version(&self, page: PageId) -> Result<VersionId, CallError> {
        let mut after = None;
        let mut oldest = None;
        loop {
            let list = self.member.call("list_versions", &[&page]);
            let list = match after {
                Some(after) => list.query("after", String::from(after)),
                None => list,
            };
            let list: VersionList = list.get().await?;
            oldest = list.items.last().map(|version| version.id).or(oldest);
            after = list.next;
            match oldest {
                Some(oldest) if after.is_none() => return Ok(oldest),
                Some(_) => {}
                None => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
    }

    async fn send_tag(&self, change: TagChange) -> Result<Option<Made>, CallError> {
        let title = self.book.next_title();
        let on_page = |operation, page, tag| {
            let (page, tag) = (self.book.id(page), self.book.tag_id(tag));
            self.member.call(operation, &[&page, &tag])
        };
        match change {
            TagChange::Make => {
                let new = NewTag {
                    name: typed(&title)?,
                    color: Some(BlockColor::Blue),
                };
                let tag = self.member.call("create_tag", &[]).body(&new);
                let tag: Tag = tag.get().await?;
                return Ok(Some(Made::Tag(tag.id)));
            }
            TagChange::Rename(tag) => {
                let name = typed(&title)?;
                let rename = self.member.call("change_tag", &[&self.book.tag_id(tag)]);
                let rename = rename.body(&ChangeTag::from(TagEdit::Rename { name }));
                rename.get::<Tag>().await?;
            }
            TagChange::Delete(tag) => {
                let delete = self.member.call("delete_tag", &[&self.book.tag_id(tag)]);
                delete.done().await?;
            }
            TagChange::Put { page, tag } => {
                on_page("tag_page", page, tag).get::<TagsOfPage>().await?;
            }
            TagChange::TakeOff { page, tag } => {
                on_page("untag_page", page, tag).get::<TagsOfPage>().await?;
            }
        }
        Ok(None)
    }

    /// Compares what is stored with the book. A change without an answer is stored as a whole or not at all,
    /// and the book goes on with what it was. `None` if there was no such change, or nothing shows it.
    pub(crate) async fn compare(&mut self, db: &TestDb) -> Result<Option<Fate>> {
        let space = self.space.id.0.to_string();
        let chooses = self.book.assistant().chooses().to_string();
        let of_the_assistant = [&space, self.book.name(), &self.user, &chooses];
        let whose = [self.book.name()];
        let (stored, of_the_assistant, of_rules) = tokio::try_join!(
            db.texts(PICTURE, &of_the_assistant[..2]),
            db.texts(assistant::PICTURE, &of_the_assistant),
            db.texts(rules::PICTURE, &whose),
        )?;
        let stored = stored.into_iter().chain(of_the_assistant).chain(of_rules);
        let mut stored: Vec<String> = stored.flatten().collect();
        stored.sort();
        let Some((change, with_it)) = self.unanswered.take() else {
            ensure!(
                stored == self.book.picture(),
                "{}",
                difference(&stored, &self.book)
            );
            return Ok(None);
        };
        if stored == with_it.picture() {
            // Somebody may move a page to where it is. Then nothing tells the two apart.
            let shows = with_it.picture() != self.book.picture();
            self.book = with_it;
            return Ok(shows.then_some(Fate::Stored));
        }
        ensure!(
            stored == self.book.picture(),
            "{change:?} was not answered, and is stored in part, or something else is not stored.\n\
             Without it: {}\nWith it: {}",
            difference(&stored, &self.book),
            difference(&stored, &with_it)
        );
        Ok(Some(Fate::Undone))
    }

    /// The server shows them as many pages as there are in the book.
    pub(crate) async fn read(&self) -> Result<()> {
        let tree = self.member.tree().await?.into_iter();
        let own = tree.filter(|page| page.in_space_id == Some(self.space.id));
        let (seen, written) = (own.count(), self.book.live_pages());
        ensure!(seen == written, "{seen} pages instead of {written}");
        Ok(())
    }
}

/// The two places that all the text of a page lies between, whatever page it is: its beginning and its end.
pub(crate) const WORDS: (&str, &str) = ("010764656661756c7441", "010764656661756c7400");

/// The same numbers for the same `seed`.
fn dice(seed: u64) -> TestRng {
    let mut bytes = [0; 16];
    // The generator does not get going from nothing but zeros.
    bytes[..8].copy_from_slice(&(seed + 1).to_le_bytes());
    TestRng::from_seed(RngAlgorithm::XorShift, &bytes)
}

/// Everybody writes while `happens` happens, and stops after it. It begins after some answers, at a moment
/// when most of them wait for another one. `round` decides when, and what is written.
///
/// Then Postgres has finished what it was asked to do: a `COMMIT` of a server that is dead still counts.
pub(crate) async fn everybody_writes(
    db: &TestDb,
    mut writers: Vec<Writer>,
    round: u32,
    happens: impl AsyncFnOnce() -> Result<()>,
) -> Result<Vec<Writer>> {
    let (answered, mut count) = watch::channel(0);
    let over = watch::Sender::new(false);
    let mut writing = JoinSet::new();
    // While nothing has happened to the server yet: the others may be fast.
    for writer in &mut writers {
        writer.connect().await?;
    }
    for (index, writer) in writers.into_iter().enumerate() {
        let seed = u64::from(round) << 8 | u64::try_from(index)?;
        writing.spawn(writer.write(seed, answered.clone(), over.subscribe()));
    }
    drop(answered);
    let enough = 10 + round.wrapping_mul(7919) % 60;
    let enough = count.wait_for(|count| *count >= enough).await;
    enough.context("everybody stopped writing")?;
    // Up to a few milliseconds, which is what a change takes: every part of it gets its turn.
    let moment = Duration::from_micros(u64::from(round.wrapping_mul(1571) % 6000));
    tokio::time::sleep(moment).await;
    happens().await?;
    over.send_replace(true);
    let mut writers = Vec::new();
    while let Some(writer) = writing.join_next().await {
        writers.push(writer??);
    }
    let busy = "SELECT pid::text FROM pg_stat_activity
                 WHERE datname = current_database() AND pid <> pg_backend_pid() AND state <> 'idle'";
    until("Postgres is done", async || {
        Ok(db.texts(busy, &[]).await?.is_empty())
    })
    .await?;
    Ok(writers)
}

/// By a person who agrees that anybody may read the page then.
fn agreed(change: Call<'_>) -> Call<'_> {
    change.query("public", "accept")
}

fn difference(stored: &[String], book: &Book) -> String {
    let written = book.picture();
    let lost: Vec<_> = written.iter().filter(|it| !stored.contains(it)).collect();
    let extra: Vec<_> = stored.iter().filter(|it| !written.contains(it)).collect();
    format!("not stored: {lost:#?}, not written: {extra:#?}")
}
