//! The list of the notes of a folder, by what they say of themselves.

use std::ops::Range;

use zettel_api::{
    ImportReport, ImportSkip, ImportWarning, PageId, PageTitle, ReportedLabels, StartImport,
};
use zettel_db::imports::{NewItem, NewItemState};
use zettel_import::{IgnoredEntry, IgnoredReason, Kind, Leaf, Vault};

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

fn skip(reason: IgnoredReason) -> ImportSkip {
    match reason {
        IgnoredReason::Symlink | IgnoredReason::SpecialFile => ImportSkip::NoFile,
        IgnoredReason::NameNotUtf8 | IgnoredReason::UnsafeName => ImportSkip::UnsafeName,
        IgnoredReason::TooLarge { .. } => ImportSkip::TooLarge,
        IgnoredReason::ExpansionTooHigh => ImportSkip::UnpacksTooFar,
    }
}

/// How a file is called that stays out, among the types of notes.
const FILE: &str = "file";

/// What the list has.
enum Listed<'a> {
    Page(&'a Leaf),
    /// A file that somebody would miss.
    LeftOut(&'a IgnoredEntry),
}

/// First the pages in their order, then the files that stay out, and at the end the page of the loose files, if there are any.
fn listed<R>(vault: &Vault<R>) -> impl Iterator<Item = Listed<'_>> {
    let pages = vault.leaves().iter().map(Listed::Page);
    let left_out = vault.unusable().map(Listed::LeftOut);
    let loose = Some(vault.loose()).filter(|loose| !loose.files.is_empty());
    pages.chain(left_out).chain(loose.map(Listed::Page))
}

pub(in crate::imports) fn count<R>(vault: &Vault<R>) -> usize {
    listed(vault).count()
}

/// The page with this number. That of the loose files is there also if the list does not have it: an import that goes on with
/// an earlier one can have some.
pub(in crate::imports) fn leaf<R>(vault: &Vault<R>, at: usize) -> Option<&Leaf> {
    let is_last = || at == vault.leaves().len() + vault.unusable().count();
    let loose = || is_last().then_some(vault.loose());
    vault.leaves().get(at).or_else(loose)
}

pub(in crate::imports) fn items<R>(
    vault: &Vault<R>,
    range: Range<usize>,
    is_over: IsOver<'_>,
) -> Vec<NewItem> {
    let items = listed(vault).enumerate().skip(range.start);
    let items = items.take(range.len()).take_while(|_| !is_over());
    let items = items.map(|(index, listed)| {
        let item = match listed {
            Listed::Page(leaf) => NewItem {
                source_sum: leaf.sum,
                ..page(vault, leaf)
            },
            Listed::LeftOut(file) => {
                let state = NewItemState::Skipped(skip(file.reason));
                let title = PageTitle::nearest(&file.name);
                let about = (title.as_str(), FILE);
                item(
                    &format!("/{}", file.name),
                    about,
                    None,
                    (state, Tally::default()),
                )
            }
        };
        NewItem {
            ordinal: ordinal(index),
            ..item
        }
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
    for listed in listed(vault).take_while(|_| !is_over()) {
        match listed {
            Listed::Page(leaf) => {
                types.add(type_of(leaf), None);
                labels.add(&labelled(leaf));
            }
            Listed::LeftOut(file) => types.add(FILE, Some(skip(file.reason))),
        }
    }
    let (tags, left_out) = labels.most_used(StartImport::MAX_TAGS);
    let mut tally = Tally::default();
    tally.add(ImportWarning::TagsLeftOut, left_out);
    tally.add(ImportWarning::HiddenFiles, vault.hidden());
    tally.add(ImportWarning::NameGuessed, vault.guessed_names());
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
