//! The list of the pages of an export, as their heads describe them. Nothing of what is on them is read for it.

use std::ops::Range;

use zettel_api::{
    ImportReport, ImportSkip, ImportSource, ImportWarning, PageId, ReportedLabels, StartImport,
};
use zettel_db::imports::{NewItem, NewItemState};
use zettel_import::{Lack, Missing, Moved, Sheet, SheetId, ZettelExport};

use super::super::labels::Labels;
use super::super::source::IsOver;
use super::super::tally::Tally;
use super::super::types::{Types, item, ordinal};
use super::{labelled, source_id};

const PAGE: &str = "page";
const DATABASE: &str = "database";
const SPACE: &str = "space";

fn type_of(sheet: &Sheet) -> &'static str {
    match sheet.id {
        SheetId::Page(_) if sheet.is_database => DATABASE,
        SheetId::Page(_) => PAGE,
        SheetId::Space(_) => SPACE,
    }
}

fn skip(lack: Lack) -> ImportSkip {
    match lack {
        Lack::Gone => ImportSkip::MissingFile,
        Lack::Damaged => ImportSkip::Unreadable,
        Lack::UnknownPacking => ImportSkip::UnknownPacking,
        Lack::TooLarge => ImportSkip::TooLarge,
    }
}

/// Some of the items: first the pages in their order, and then those that the export names and does not have.
pub(in crate::imports) fn items<R>(
    export: &ZettelExport<R>,
    range: Range<usize>,
    is_over: IsOver<'_>,
) -> Vec<NewItem> {
    let sheets = export.sheets();
    let range = range.take_while(|_| !is_over());
    let items = range.filter_map(|index| {
        let item = match sheets.get(index) {
            Some(sheet) => page(export, sheet),
            None => missing(export.missing().get(index.checked_sub(sheets.len())?)?),
        };
        Some(NewItem {
            ordinal: ordinal(index),
            ..item
        })
    });
    items.collect()
}

fn page<R>(export: &ZettelExport<R>, sheet: &Sheet) -> NewItem {
    let mut tally = Tally::default();
    match sheet.moved {
        Some(Moved::ParentMissing | Moved::ParentHidden) => {
            tally.once(ImportWarning::ParentNotImported)
        }
        Some(Moved::TooDeep) => tally.once(ImportWarning::NestedTooDeep),
        None => {}
    }
    if matches!(sheet.id, SheetId::Space(_)) {
        tally.once(ImportWarning::SpaceAsPage);
    }
    tally.add(ImportWarning::AttachmentWithoutContent, sheet.lost_files);
    Labels::check(&labelled(export, sheet), &mut tally);
    let files = export.files_of(sheet).iter().filter_map(|file| {
        let size = export.archive().size_of(&file.entry)?;
        Some((file.id.as_text(), size))
    });
    let state = NewItemState::Pending {
        page: PageId::generate(),
        attachments: files.collect(),
    };
    item(
        &source_id(sheet),
        (sheet.title.as_str(), type_of(sheet)),
        sheet.parent.map(ordinal),
        (state, tally),
    )
}

fn missing(missing: &Missing) -> NewItem {
    let state = NewItemState::Skipped(skip(missing.lack));
    let about = (missing.title.as_str(), PAGE);
    item(&missing.id, about, None, (state, Tally::default()))
}

/// The report, as far as the list says it.
pub(in crate::imports) fn report<R>(export: &ZettelExport<R>, is_over: IsOver<'_>) -> ImportReport {
    let (mut types, mut labels) = (Types::default(), Labels::default());
    for sheet in export.sheets().iter().take_while(|_| !is_over()) {
        types.add(type_of(sheet), None);
        labels.add(&labelled(export, sheet));
    }
    // Of one that only a filter names, whoever imports it says as well whether it comes along.
    export.tags().for_each(|tag| labels.offer(tag));
    for missing in export.missing() {
        types.add(PAGE, Some(skip(missing.lack)));
    }
    let (tags, left_out) = labels.most_used(StartImport::MAX_TAGS);
    let (importable, skipped) = (types.importable, types.skipped());
    let (skipped_by, by_type) = types.counts();
    ImportReport {
        source: ImportSource::Zettel,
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
        labels: ReportedLabels::Shown { tags },
        warnings: about_the_export(export, left_out).totals(0),
    }
}

/// What is true of the whole export.
fn about_the_export<R>(export: &ZettelExport<R>, tags_left_out: usize) -> Tally {
    let mut tally = Tally::default();
    // Every export is of pages that somebody has made, and that some people could open and others not.
    tally.once(ImportWarning::PeopleAndAccessLeftOut);
    tally.add(ImportWarning::TagsLeftOut, tags_left_out);
    let ignored = export.archive().ignored();
    tally.add(ImportWarning::UnusableEntry, ignored.len());
    tally.add(ImportWarning::UnknownFile, export.unknown_files());
    tally
}
