//! What is on pages and around them beside their text: files, tags, comments, a public link, an import, the preview
//! of a link, and the assistant.

use anyhow::{Context as _, Result, bail, ensure};
use zettel_ai_mock::MockModels;
use zettel_api::{
    AddComment, AddedComment, AiAgreementInput, AiChoice, AiConnection, AiConnectionInput,
    AiConversation, AiKeyChange, AiProvider, AiReach, AiSettingsInput, AiStanding, BlockColor,
    ChangeKey, CreatedPublicLink, FetchLinkPreview, Import, ImportId, ImportStatus, LinkPreview,
    LinkPreviewList, LinkPreviewState, MarkdownWrite, NewAiConversation, NewPage, NewPlace, NewTag,
    Page, PageDraft, PageId, PublicLinkAddress, PublicLinkSecret, PublicLinkSettings, PublicPage,
    PublicReach, StartImport, StoredFile, Tag, TagsOfPage, UnlinkedChoice, WriteMarkdown,
    WrittenMarkdown,
};
use zettel_e2e::{Member, Person, Site, Stage, shipped, typed, until};
use zettel_test_support::fixtures::words;
use zettel_test_support::trilium::{TriliumNote, export};
use zettel_test_support::until_some;

use crate::people::run_a_program;

/// The name of the file that is gone again by the time the data is read: see `rest.rs`.
pub(crate) const DROPPED_FILE: &str = "old-tickets.pdf";

/// Adds a paragraph to a page, as Markdown.
pub(crate) async fn append(who: &Member, page: PageId, markdown: &str) -> Result<()> {
    let markdown = markdown.to_owned();
    let write = who.call("write_page", &[&page]);
    let write = write.body(&WriteMarkdown::from(MarkdownWrite::append(markdown)));
    write.get::<WrittenMarkdown>().await?;
    Ok(())
}

pub(crate) async fn upload(
    who: &Member,
    page: PageId,
    (name, bytes): (&str, &[u8]),
) -> Result<StoredFile> {
    let upload = who.call("upload_file", &[&page]).query("name", name);
    Ok(upload.file(bytes.to_vec()).get().await?)
}

/// The member puts the tickets on the plan, with a link to them in its text, and an older file beside them.
async fn add_files(member: &Member, page: PageId) -> Result<()> {
    let tickets = upload(member, page, shipped::FILE).await?;
    let link = format!("[The tickets](zettel:file/{})", tickets.id.0);
    append(member, page, &link).await?;
    let old = (DROPPED_FILE, b"%PDF-1.7\nLast year's tickets".as_slice());
    upload(member, page, old).await?;
    Ok(())
}

async fn tag(owner: &Member, page: PageId) -> Result<()> {
    let new = NewTag {
        name: typed(shipped::TAG)?,
        color: Some(BlockColor::Green),
    };
    let tag: Tag = owner.call("create_tag", &[]).body(&new).get().await?;
    let tagged = owner.call("tag_page", &[&page, &tag.id]);
    tagged.get::<TagsOfPage>().await?;
    Ok(())
}

/// The member asks, and the guest answers.
async fn talk(member: &Member, guest: &Member, page: PageId) -> Result<()> {
    let [question, answer] = shipped::THREAD;
    let new = AddComment {
        text: Some(words(question).try_into()?),
        ..AddComment::default()
    };
    let ask = member.call("add_comment", &[&page]).body(&new);
    let asked: AddedComment = ask.get().await?;
    let answer = AddComment {
        thread_id: Some(asked.thread_id),
        text: Some(words(answer).try_into()?),
        ..AddComment::default()
    };
    let add = guest.call("add_comment", &[&page]).body(&answer);
    add.get::<AddedComment>().await?;
    Ok(())
}

/// The owner makes a link to the plan, and somebody without an account reads it once. `rest.rs` gives that link a
/// secret that the test knows, so nothing is kept of its address. A second link of the page has a name, and its
/// address stays as the server sealed it.
async fn publish(stage: &Stage, owner: &Member, page: PageId) -> Result<()> {
    let settings = PublicLinkSettings {
        name: None,
        shows: PublicReach::PageAndBelow,
        ends_at: None,
    };
    let publish = owner.call("create_public_link", &[&page]).body(&settings);
    let made: CreatedPublicLink = publish.get().await?;
    let address = made.address.expose();
    let (_, secret) = address.split_once("/shared/").context("no link")?;
    let secret: PublicLinkSecret = typed(secret)?;
    let visitor = Person::stranger(stage.server.url())?;
    let open = visitor.call("open_public_link", &[&secret]);
    open.get::<PublicPage>().await?;
    let kept = PublicLinkSettings {
        name: Some(typed(shipped::KEPT_LINK)?),
        shows: PublicReach::Page,
        ends_at: None,
    };
    let keep = owner.call("create_public_link", &[&page]).body(&kept);
    let kept: CreatedPublicLink = keep.get().await?;
    ensure!(kept.link.address == PublicLinkAddress::Kept, "{kept:?}");
    Ok(())
}

/// An export of Trilium with one note below another, and a label on both.
fn notes() -> Result<Vec<u8>> {
    let (title, text) = shipped::NOTE;
    let below = TriliumNote::text(
        "note2",
        "Pancakes",
        "<p>Flour, milk and a pinch of salt</p>",
    );
    let note = TriliumNote::text("note1", title, &format!("<p>{text}</p>"));
    export(&[note.label("food").child(below.label("food"))])
}

async fn status(who: &Member, import: ImportId) -> Result<ImportStatus> {
    let import: Import = who.call("get_import", &[&import]).get().await?;
    Ok(import.status)
}

/// Uploads an export, and waits until the server has read what is in it.
async fn bring(who: &Member, name: &str, export: Vec<u8>) -> Result<ImportId> {
    let upload = who.call("upload_import", &[]).query("name", name);
    let import = upload.file(export).get::<Import>().await?.id;
    until("the export is read", async || {
        match status(who, import).await? {
            ImportStatus::Ready { .. } => Ok(true),
            ImportStatus::Uploading | ImportStatus::Analysing => Ok(false),
            other @ (ImportStatus::Running { .. }
            | ImportStatus::Done { .. }
            | ImportStatus::Failed { .. }
            | ImportStatus::Cancelled { .. }) => bail!("{other:?}"),
        }
    })
    .await?;
    Ok(import)
}

/// Imports an export to the end, into the team's space, and returns the page that everything is under.
pub(crate) async fn import_all(
    stage: &Stage,
    who: &Member,
    (name, export): (&str, Vec<u8>),
    tags: &[&str],
) -> Result<PageId> {
    let import = bring(who, name, export).await?;
    let tags = tags.iter().map(|tag| typed(tag));
    let start = StartImport {
        parent: stage.pages.team.top(),
        tags: tags.collect::<Result<_>>()?,
        unlinked_attachments: UnlinkedChoice::Leave,
        earlier_folder: None,
    };
    let start = who.call("start_import", &[&import]).body(&start);
    start.get::<Import>().await?;
    until_some("what is in it are pages", async || {
        match status(who, import).await? {
            ImportStatus::Done { root_page_id, .. } => Ok(Some(root_page_id)),
            ImportStatus::Running { .. } => Ok(None),
            other @ (ImportStatus::Uploading
            | ImportStatus::Analysing
            | ImportStatus::Ready { .. }
            | ImportStatus::Failed { .. }
            | ImportStatus::Cancelled { .. }) => bail!("{other:?}"),
        }
    })
    .await
}

/// The owner imports notes to the end. The member brings the same ones, and has not decided yet where they go.
async fn import(stage: &Stage, owner: &Member, member: &Member) -> Result<()> {
    import_all(stage, owner, ("trilium.zip", notes()?), &["food"]).await?;
    bring(member, "later.zip", notes()?).await?;
    Ok(())
}

/// The member pastes a link to the site into the plan, and the server fetches what it shows of it.
async fn paste_a_link(member: &Member, page: PageId, site: &Site) -> Result<()> {
    let href = site.link("cabin");
    append(member, page, &format!("[The cabin]({href})")).await?;
    let ask = FetchLinkPreview {
        href: typed(&href)?,
    };
    let ask = member.call("fetch_preview", &[&page]).body(&ask);
    ask.get::<LinkPreview>().await?;
    until("the preview is there", async || {
        let list = member.call("list_previews", &[&page]);
        let previews = list.get::<LinkPreviewList>().await?.items;
        let [preview] = &previews[..] else {
            bail!("{previews:?}");
        };
        match preview.state {
            LinkPreviewState::Waiting => Ok(false),
            LinkPreviewState::Ready => Ok(true),
            LinkPreviewState::Failed => bail!("{preview:?}"),
        }
    })
    .await
}

/// The admin of the server enters a provider with a key, for the first workspace alone. Its owner chooses it, and
/// the member agrees that their text goes there, and begins a conversation. `since_0_3_2.rs` asks
/// something in it.
async fn switch_the_assistant_on(
    stage: &Stage,
    owner: &Member,
    member: &Member,
    models: &MockModels,
) -> Result<()> {
    let root = Person::signed_in(stage.server.url(), &stage.world.instance_admin)?;
    let connection = AiConnectionInput {
        name: typed(shipped::CONNECTION)?,
        provider: AiProvider::Claude,
        address: typed(&models.origin())?,
        key: AiKeyChange::Set {
            key: typed(shipped::PROVIDER_KEY)?,
        },
        models: vec![typed(shipped::MODEL)?],
        reach: AiReach::Chosen {
            workspace_ids: vec![stage.world.a.id],
        },
        person_daily_tokens: 300_000,
        workspace_daily_tokens: 3_000_000,
    };
    let add = root.call("add_assistant_connection", &[]).body(&connection);
    let choice = AiChoice {
        connection_id: add.get::<AiConnection>().await?.id,
        model: typed(shipped::MODEL)?,
    };
    let choose = owner.call("set_assistant_settings", &[]);
    let choose = choose.body(&AiSettingsInput {
        choice: Some(choice),
    });
    choose.done().await?;
    let AiStanding::On { destination, .. } = member.call("get_assistant", &[]).get().await? else {
        bail!("it is off");
    };
    let shown = AiAgreementInput {
        origin: destination.origin,
    };
    let agree = member.call("confirm_assistant", &[]).body(&shown);
    agree.done().await?;
    let new = NewAiConversation {
        title: typed(shipped::CONVERSATION)?,
    };
    let begin = member.call("create_assistant_conversation", &[]).body(&new);
    begin.get::<AiConversation>().await?;
    Ok(())
}

/// The owner makes a page, and names the change as a browser does. A program adds to it.
async fn make_a_list(stage: &Stage, owner: &Member) -> Result<()> {
    let page = NewPage::from(PageDraft {
        place: NewPlace::last_in(stage.pages.team.top()),
        title: typed(shipped::LIST.0)?,
        icon: None,
        tags: Vec::new(),
    });
    let make = owner.call("create_page", &[]).body(&page);
    let made: Page = make.key(ChangeKey::generate()).get().await?;
    run_a_program(stage, made.id).await
}

/// Everything here, once.
pub(crate) async fn add(stage: &Stage, site: &Site, models: &MockModels) -> Result<()> {
    let (a, pages) = (&stage.world.a, &stage.pages);
    let (owner, member) = (stage.member(&a.owner)?, stage.member(&a.member)?);
    let guest = stage.member(&a.guest)?;
    add_files(&member, pages.root).await?;
    tag(&owner, pages.root).await?;
    talk(&member, &guest, pages.extended).await?;
    publish(stage, &owner, pages.root).await?;
    import(stage, &owner, &member).await?;
    paste_a_link(&member, pages.root, site).await?;
    switch_the_assistant_on(stage, &owner, &member, models).await?;
    make_a_list(stage, &owner).await?;
    ensure!(site.asked() > 0, "nobody asked the site for anything");
    Ok(())
}
