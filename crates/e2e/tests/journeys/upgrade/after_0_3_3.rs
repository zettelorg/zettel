//! What a server of the release after 0.3.3 leaves and an older one did not write.

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use zettel_api::{
    Block, BlockContent, FileKind, FileList, Import, ImportItems, ImportList, ImportSource,
    ImportStatus, ImportWarning, ImportedNote, Inline, Mark, OrphanedAccess, OrphanedAccessList,
    PageBody, PageId, PagePublicLinks, PublicLinkSecret, PublicPage, PublicReach, PublicRowList,
    PublicValue, ShownAddress, TrashPart, ViewId,
};
use zettel_e2e::{Person, shipped};

use super::there::There;

/// What the row of a deleted account says, in place of a name.
const NOBODY: &str = "Deleted person";

/// The deleted account, and what of its is still to go: its private space and the workspace where it was alone.
const TO_GO: &str = "SELECT concat_ws(' ', u.email = u.id::text || '@deleted.invalid', u.display_name,
           (SELECT count(*) FROM spaces s WHERE s.goes_at IS NOT NULL),
           (SELECT string_agg(w.name, ',') FROM workspaces w WHERE w.goes_at IS NOT NULL AND w.deleted_at IS NULL))
      FROM users u WHERE u.deleted_at IS NOT NULL";

/// Whether the words of a line have this as a formula.
fn has_formula(text: &[Inline], formula: &str) -> bool {
    text.iter().any(|piece| {
        matches!(piece, Inline::Text { text, marks } if text == formula && marks.contains(&Mark::Math))
    })
}

impl There<'_> {
    async fn logbook(&self) -> Result<Vec<Block>> {
        let page = self.page(shipped::LOGBOOK.0)?;
        let read = self.member.call("get_page_blocks", &[&page]);
        Ok(read.get::<PageBody>().await?.blocks)
    }

    /// The list of the headings, the headings, and both formulas.
    pub(super) async fn formulas(&self) -> Result<()> {
        let blocks = self.logbook().await?;
        let has = |is: &dyn Fn(&BlockContent) -> bool| blocks.iter().any(|it| is(&it.content));
        let [in_a_line, alone] = shipped::FORMULAS;
        ensure!(
            has(&|it| *it == BlockContent::Contents),
            "no list of headings: {blocks:?}"
        );
        for heading in shipped::LOGBOOK.1 {
            ensure!(
                has(&|it| matches!(it, BlockContent::Heading { text, .. }
                    if matches!(&text[..], [Inline::Text { text, .. }] if text == heading))),
                "no heading {heading}: {blocks:?}"
            );
        }
        ensure!(
            has(
                &|it| matches!(it, BlockContent::Paragraph { text } if has_formula(text, in_a_line))
            ),
            "no formula in a line: {blocks:?}"
        );
        ensure!(
            has(
                &|it| matches!(it, BlockContent::Code { language: Some(language), text, .. }
                if language.as_str() == "math" && text.trim_end() == alone)
            ),
            "no formula on its own: {blocks:?}"
        );
        Ok(())
    }

    /// The video and the sound are in the text, are known for what they are, and have their bytes.
    pub(super) async fn recordings(&self) -> Result<()> {
        let page = self.page(shipped::LOGBOOK.0)?;
        let blocks = self.logbook().await?;
        let files: FileList = self.member.call("list_files", &[&page]).get().await?;
        for ((name, bytes), kind) in [
            (shipped::VIDEO, FileKind::Video),
            (shipped::SOUND, FileKind::Audio),
        ] {
            let mut files = files.items.iter();
            let file = files.find(|file| file.name.as_str() == name);
            let file = file.with_context(|| format!("no {name}"))?;
            ensure!(file.kind == kind, "{file:?}");
            let shown = BlockContent::File {
                file_id: Some(file.id),
                name: name.to_owned(),
            };
            ensure!(
                blocks.iter().any(|it| it.content == shown),
                "{name} is not shown: {blocks:?}"
            );
            let download = self.member.call("download_file", &[&page, &file.id]);
            ensure!(download.bytes().await? == bytes, "{name} has other bytes");
        }
        Ok(())
    }

    /// The page shows the rows of the garden twice: by its board, and by whatever view is the first.
    pub(super) async fn rows_in_a_page(&self) -> Result<()> {
        let garden = self.page(shipped::GARDEN.0)?;
        let read: Value = self.member.call("get_database", &[&garden]).get().await?;
        let views = read["views"].as_array().context("no views")?;
        let board = views.iter().find(|view| view["name"] == shipped::BOARD);
        let board: ViewId = serde_json::from_value(board.context("no board")?["id"].clone())?;
        let blocks = self.logbook().await?;
        let shown = blocks.iter().filter_map(|it| {
            if let BlockContent::Database { page_id, view_id } = &it.content {
                Some((*page_id, *view_id))
            } else {
                None
            }
        });
        let shown: Vec<(PageId, Option<ViewId>)> = shown.collect();
        ensure!(
            shown == [(garden, Some(board)), (garden, None)],
            "{blocks:?}"
        );
        Ok(())
    }

    /// Somebody without an account opens the link to the garden, and reads what its rows have.
    pub(super) async fn public_values(&self) -> Result<()> {
        let garden = self.page(shipped::GARDEN.0)?;
        let links = self.owner.call("list_page_public_links", &[&garden]);
        let links = links.get::<PagePublicLinks>().await?.items;
        let [link] = &links[..] else {
            anyhow::bail!("{links:?}");
        };
        let name = link.settings.name.as_ref().map(|name| name.as_str());
        ensure!(name == Some(shipped::VALUES_LINK), "{link:?}");
        ensure!(
            link.settings.shows == PublicReach::PageBelowAndValues,
            "{link:?}"
        );
        let read = self
            .owner
            .call("read_public_link_address", &[&garden, &link.id]);
        let ShownAddress::Address { address } = read.get().await? else {
            anyhow::bail!("its address does not open");
        };
        let (_, secret) = address.expose().split_once("/shared/").context("no link")?;
        let secret: PublicLinkSecret = secret.to_owned().try_into()?;
        let visitor = Person::stranger(self.server.url())?;
        let page: PublicPage = visitor.call("open_public_link", &[&secret]).get().await?;
        let database = page.database.as_ref().context("it shows no values")?;
        let view = database.views.first().context("no view")?.id.0;
        let rows = visitor.call("list_public_rows", &[&secret, &garden]);
        let rows: PublicRowList = rows.query("view_id", view.to_string()).get().await?;
        let (_, [_, _, done]) = shipped::STATUS;
        let seeds = rows.items.iter();
        let mut seeds = seeds.filter(|row| row.title.as_str() == shipped::GARDEN.1[0]);
        let seeds = seeds.next().context("no row")?;
        let is_done = |value: &PublicValue| matches!(value, PublicValue::Select { option } if option.name.as_str() == done);
        ensure!(
            seeds.values.iter().any(|cell| is_done(&cell.value)),
            "{seeds:?}"
        );
        Ok(())
    }

    /// The private space that nobody has any more, as an admin finds it.
    async fn left_behind(&self) -> Result<OrphanedAccess> {
        let orphans = self.owner.call("list_orphans", &[]);
        let orphans = orphans.get::<OrphanedAccessList>().await?.items;
        let of_nobody = orphans.iter().find(|it| {
            let last = it.last_owner.as_ref();
            last.is_some_and(|last| last.display_name.as_str() == NOBODY)
        });
        Ok(of_nobody.with_context(|| format!("{orphans:?}"))?.clone())
    }

    /// Nothing says who it was. What they wrote for everybody is there, and what was theirs alone waits for its end, where an admin
    /// can still have it.
    pub(super) async fn deleted_account(&self) -> Result<()> {
        let [shared, _] = shipped::LEFT_BEHIND;
        self.page(shared)?;
        let left = self.db.texts(TO_GO, &[]).await?;
        let expected = format!("t {NOBODY} 1 {}", shipped::LEFT_ALONE);
        ensure!(left == [Some(expected)], "{left:?}");
        let users: Value = self.root.call("list_accounts", &[]).get().await?;
        ensure!(!users.to_string().contains(shipped::LEFT), "{users}");
        let orphan = self.left_behind().await?;
        ensure!(orphan.page_count == 1, "{orphan:?}");
        let audit: Value = self.owner.call("list_audit", &[]).get().await?;
        let lines = audit["items"].as_array().context("no log")?;
        ensure!(
            lines
                .iter()
                .any(|line| line["action"] == "member_deleted" && line["subject_name"] == NOBODY),
            "{audit}"
        );
        Ok(())
    }

    /// The owner takes the private space over, and brings its page out of the trash into the space of the team.
    pub(super) async fn take_over(&self) -> Result<()> {
        let [shared, private] = shipped::LEFT_BEHIND;
        let orphan = self.left_behind().await?;
        let take = self
            .owner
            .call("take_over_orphan", &[&orphan.access_list_id]);
        let why = json!({ "reason": "Her notes are about our boat" });
        take.body(&why).done().await?;
        let trash: TrashPart = self.owner.call("list_trashed_pages", &[]).get().await?;
        let mut pages = trash.items.iter();
        let page = pages.find(|page| page.title.as_str() == private);
        let page = page.with_context(|| format!("{trash:?}"))?.id;
        let below = json!({ "parent_page_id": self.page(shared)? });
        let restore = self.owner.call("restore_page", &[&page]).body(&below);
        restore.get::<Value>().await?;
        let titles = self.member.titles().await?;
        ensure!(titles.iter().any(|title| title == private), "{titles:?}");
        Ok(())
    }

    /// The page and the database that came from Notion, and a report that says which link leads nowhere.
    pub(super) async fn notion(&self) -> Result<()> {
        let imports = self.owner.call("list_imports", &[]);
        let imports = imports.get::<ImportList>().await?.items;
        let of_notion = |import: &&Import| matches!(&import.status, ImportStatus::Done { report, .. } if report.source == ImportSource::Notion);
        let import = imports.iter().find(of_notion).context("no import")?.id;
        let items = self.owner.call("list_import_items", &[&import]);
        let items = items.get::<ImportItems>().await?.items;
        let mut details = items.iter().filter_map(|item| match &item.note {
            ImportedNote::Shown { title, details, .. } if title == shipped::PANTRY => Some(details),
            ImportedNote::Shown { .. } | ImportedNote::Private => None,
        });
        let details = details.next().context("nothing is said of the page")?;
        ensure!(
            details.iter().any(|it| {
                it.warning == ImportWarning::LinkUnresolved
                    && it
                        .texts
                        .iter()
                        .any(|it| it.text.contains(shipped::NOT_THERE))
            }),
            "{details:?}"
        );
        let mut warned = items.iter().flat_map(|item| &item.warnings);
        ensure!(
            warned.any(|it| it.warning == ImportWarning::PropertyKindGuessed),
            "{items:?}"
        );
        let (spices, row, (column, number)) = shipped::SPICES;
        let rows = self.member.call("search_rows", &[&self.page(spices)?]);
        let rows: Value = rows.body(&json!({})).get().await?;
        let first = &rows["items"][0];
        let value = &first["values"][0];
        ensure!(
            first["title"] == row
                && value["name"] == column
                && value["value"]["number"] == json!(number),
            "{rows}"
        );
        Ok(())
    }
}
