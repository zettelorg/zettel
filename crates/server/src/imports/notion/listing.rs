//! The list of the pages of an export, by what they say of themselves.

use std::ops::Range;

use zettel_api::{ImportReport, ImportSource, ImportWarning, PageId, PageTitle, ReportedLabels};
use zettel_db::imports::{NewItem, NewItemState};
use zettel_import::{IgnoredEntry, Note, NotionExport, NotionKind};

use super::super::source::IsOver;
use super::super::tally::Tally;
use super::super::types::{Types, item, ordinal, skip_file};

/// How a file is called that stays out, among the types of pages.
const FILE: &str = "file";

fn type_of<R>(export: &NotionExport<R>, place: usize) -> &'static str {
    match export.sheet(place).map(|sheet| sheet.kind) {
        Some(NotionKind::Database(_)) => "database",
        Some(NotionKind::Row(..)) => "row",
        Some(NotionKind::Folder) => "folder",
        Some(NotionKind::Files) => "files",
        Some(NotionKind::Page) | None => "page",
    }
}

pub(in crate::imports) fn note<R>(export: &NotionExport<R>, place: usize) -> Option<&Note> {
    export.tree().notes().get(place)
}

pub(in crate::imports) fn count<R>(export: &NotionExport<R>) -> usize {
    export.tree().notes().len() + export.unusable().count()
}

/// Some of the items: first the pages in their order, and then the files that stay out.
pub(in crate::imports) fn items<R>(
    export: &NotionExport<R>,
    range: Range<usize>,
    is_over: IsOver<'_>,
) -> Vec<NewItem> {
    let pages = export.tree().notes().len();
    let in_pages = range.start.min(pages)..range.end.min(pages);
    let found = in_pages.filter_map(|place| Some((place, page(export, place)?)));
    let files = export
        .unusable()
        .enumerate()
        .map(|(at, file)| (pages + at, left_out(file)));
    let files = files.skip(range.start.saturating_sub(pages));
    let files = files.take_while(|(place, _)| *place < range.end);
    let items = found.chain(files).take_while(|_| !is_over());
    let items = items.map(|(place, item)| NewItem {
        ordinal: ordinal(place),
        ..item
    });
    items.collect()
}

fn left_out(file: &IgnoredEntry) -> NewItem {
    let state = NewItemState::Skipped(skip_file(file.reason));
    let title = PageTitle::nearest(&file.name);
    let about = (title.as_str(), FILE);
    item(
        &format!("/{}", file.name),
        about,
        None,
        (state, Tally::default()),
    )
}

fn page<R>(export: &NotionExport<R>, place: usize) -> Option<NewItem> {
    let note = note(export, place)?;
    let mut tally = Tally::default();
    if export.sheet(place).is_some_and(|sheet| sheet.is_too_deep) {
        tally.once(ImportWarning::NestedTooDeep);
    }
    let long = export
        .sheet(place)
        .and_then(|sheet| sheet.long_title.as_ref());
    if long.is_some() {
        tally.once(ImportWarning::TitleShortened);
    }
    let files = note.attachments.iter().filter_map(|file| {
        let size = export.archive().size_of(file.data_file.as_ref()?)?;
        Some((file.id.to_string(), size))
    });
    let state = NewItemState::Pending {
        page: PageId::generate(),
        attachments: files.collect(),
    };
    let parent = note
        .parent
        .as_ref()
        .and_then(|parent| export.tree().place(parent));
    let title = PageTitle::nearest(&note.title);
    let about = (title.as_str(), type_of(export, place));
    Some(item(
        note.id.as_str(),
        about,
        parent.map(ordinal),
        (state, tally),
    ))
}

/// The report, as far as the list says it.
pub(in crate::imports) fn report<R>(export: &NotionExport<R>, is_over: IsOver<'_>) -> ImportReport {
    let mut types = Types::default();
    for place in (0..export.tree().notes().len()).take_while(|_| !is_over()) {
        types.add(type_of(export, place), None);
    }
    for file in export.unusable() {
        types.add(FILE, Some(skip_file(file.reason)));
    }
    let mut tally = Tally::default();
    tally.add(ImportWarning::HiddenFiles, export.hidden());
    let (importable, skipped) = (types.importable, types.skipped());
    let (skipped_by, by_type) = types.counts();
    ImportReport {
        source: ImportSource::Notion,
        notes_in_export: importable + skipped,
        importable,
        skipped,
        skipped_by,
        clones: 0,
        files: 0,
        unlinked_attachments: 0,
        copied_attachments: 0,
        unresolved_links: 0,
        kept_attributes: 0,
        record_mib: 0,
        by_type,
        // What Notion calls tags is a property of one database.
        labels: ReportedLabels::Shown { tags: Vec::new() },
        warnings: tally.totals(0),
    }
}
