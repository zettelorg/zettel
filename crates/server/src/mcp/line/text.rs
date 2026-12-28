//! What becomes of the text of a page, in words.

use zettel_api::Timestamp;
use zettel_db::approval::VersionNaming;
use zettel_db::body::Beginning;
use zettel_doc::blocks::Extent;
use zettel_tools::words;

/// `Change the text of a page of 120 blocks: 1 changed, 10 removed, and 312 characters are gone`
pub(super) fn rewritten(extent: Extent) -> String {
    let Extent {
        blocks,
        changed,
        moved,
        gone,
        new,
        letters_gone,
        comments_gone,
        led_elsewhere,
        links_new,
        others_named,
        files_exchanged,
        things_gone,
        formatted,
    } = extent;
    let page = match blocks {
        1 => "a page of 1 block".to_owned(),
        blocks => format!("a page of {blocks} blocks"),
    };
    let parts = [
        (changed, "changed"),
        (gone, "removed"),
        (moved, "moved"),
        (new, "added"),
    ];
    let parts: Vec<_> = parts
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, what)| format!("{count} {what}"))
        .collect();
    if parts.is_empty() {
        return format!("Change nothing in the text of {page}");
    }
    // What the numbers before say little about. Whoever reads none of these knows that there is only more text.
    let more = [
        (letters_gone, "character is gone", "characters are gone"),
        (comments_gone, "comment is gone", "comments are gone"),
        (
            things_gone,
            "mention, link or file is gone",
            "mentions, links or files are gone",
        ),
        (
            led_elsewhere,
            "block has a link that leads elsewhere",
            "blocks have links that lead elsewhere",
        ),
        (links_new, "link is added", "links are added"),
        (
            others_named,
            "block names another person",
            "blocks name other people",
        ),
        (
            files_exchanged,
            "block has another picture or file",
            "blocks have other pictures or files",
        ),
        (
            formatted,
            "block is formatted differently",
            "blocks are formatted differently",
        ),
    ];
    let more = more.into_iter().map(|(count, one, many)| match count {
        0 => String::new(),
        1 => format!(", and 1 {one}"),
        count => format!(", and {count} {many}"),
    });
    let more: String = more.collect();
    format!("Change the text of {page}: {}{more}", parts.join(", "))
}

pub(super) fn recovered(with: Beginning) -> String {
    match with {
        Beginning::Empty => "Begin a damaged page again without any text".to_owned(),
        Beginning::AsItWas(at) => format!(
            "Begin a damaged page again with its text of {}",
            words::to_the_second(at)
        ),
    }
}

/// `Put the text of 2026-12-26 09:30:00 UTC back. Change the text of a page of 120 blocks: 10 removed`
pub(super) fn restored(from: Timestamp, extent: Extent) -> String {
    format!(
        "Put the text of {} back. {}",
        words::to_the_second(from),
        rewritten(extent)
    )
}

pub(super) fn version_named(at: Timestamp, name: VersionNaming) -> String {
    let at = words::to_the_second(at);
    match name {
        VersionNaming::Given => format!("Name the version of a page of {at}"),
        VersionNaming::TakenAway => {
            format!("Take the name off the version of a page of {at}, which can be deleted then")
        }
    }
}
