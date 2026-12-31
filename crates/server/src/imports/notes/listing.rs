//! The list of the notes of a folder, by what they say of themselves.

use std::ops::Range;

use zettel_api::{ImportReport, ImportWarning, PageId, ReportedLabels, StartImport};
use zettel_db::imports::{NewItem, NewItemState};
use zettel_import::{Kind, Leaf, Vault};

use super::super::labels::Labels;
use super::super::source::IsOver;
use super::super::tally::Tally;
use super::super::types::{Types, item, ordinal};
use super::{labelled, source_of};

fn type_of(leaf: &Leaf) -> &'static str {
    match leaf.kind {
        Kind::Note => "note",
        Kind::Canvas => "canvas",
        Kind::Folder => "folder",
        Kind::Files => "files",
    }
}

pub(in crate::imports) fn items<R>(
    vault: &Vault<R>,
    range: Range<usize>,
    is_over: IsOver<'_>,
) -> Vec<NewItem> {
    let range = range.take_while(|_| !is_over());
    let leaves = range.filter_map(|index| Some((index, vault.leaves().get(index)?)));
    let items = leaves.map(|(index, leaf)| NewItem {
        ordinal: ordinal(index),
        source_sum: leaf.sum,
        ..page(vault, leaf)
    });
    items.collect()
}

fn page<R>(vault: &Vault<R>, leaf: &Leaf) -> NewItem {
    let mut tally = Tally::default();
    if leaf.is_too_deep {
        tally.once(ImportWarning::NestedTooDeep);
    }
    Labels::check(&labelled(leaf), &mut tally);
    let files = leaf.files.iter().filter_map(|file| {
        let file = vault.files().get(*file)?;
        Some((file.id.clone(), vault.archive().size_of(&file.entry)?))
    });
    let state = NewItemState::Pending {
        page: PageId::generate(),
        attachments: files.collect(),
    };
    let parent = leaf.parent.map(ordinal);
    item(
        &leaf.id,
        (leaf.title.as_str(), type_of(leaf)),
        parent,
        (state, tally),
    )
}

/// The report, as far as the list says it.
pub(in crate::imports) fn report<R>(vault: &Vault<R>, is_over: IsOver<'_>) -> ImportReport {
    let (mut types, mut labels) = (Types::default(), Labels::default());
    for leaf in vault.leaves().iter().take_while(|_| !is_over()) {
        types.add(type_of(leaf), None);
        labels.add(&labelled(leaf));
    }
    let (tags, left_out) = labels.most_used(StartImport::MAX_TAGS);
    let mut tally = Tally::default();
    tally.add(ImportWarning::TagsLeftOut, left_out);
    tally.add(ImportWarning::HiddenFiles, vault.hidden());
    tally.add(ImportWarning::NameGuessed, vault.guessed_names());
    tally.add(ImportWarning::UnusableEntry, vault.unusable().count());
    let (importable, skipped) = (types.importable, types.skipped());
    let (skipped_by, by_type) = types.counts();
    ImportReport {
        source: source_of(vault.dialect()),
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
        warnings: tally.totals(0),
    }
}
