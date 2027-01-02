//! Markdown that somebody has written in another program, as blocks: [`read_foreign`] reads it, and what it says of that is told in the
//! words of a report.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use zettel_api::{Block, BlockContent, ImportWarning, MarkdownLoss};
use zettel_doc::markdown::{
    Changed, Changes, Dialect, Foreign, Leads, Losses, ParseError, Surroundings, read_foreign,
    weigh_foreign,
};
use zettel_import::EmbeddedImage;

use super::blocks::{FileContent, Files, with_id};
use super::tally::Tally;
use super::whole::NoPages;

/// The most blocks of one note, which can go on several pages.
const MOST_BLOCKS: usize = 200_000;

/// What is around a text, and counts what it lacks.
pub(super) trait Counts: Surroundings {
    fn tally(&mut self) -> &mut Tally;
}

/// The blocks of a text.
pub(super) fn blocks(
    markdown: &str,
    dialect: Dialect,
    around: &mut impl Counts,
    room: usize,
) -> Result<Vec<Block>, NoPages> {
    if weigh_foreign(markdown) > room {
        return Err(NoPages::NoRoom);
    }
    let read = read_foreign(markdown, dialect, around, MOST_BLOCKS);
    let read = read.map_err(|error| match error {
        ParseError::TooManyBlocks { .. } | ParseError::TooLong { .. } => NoPages::Unfit,
    })?;
    let Foreign {
        blocks,
        lost,
        changed,
    } = read;
    tell(&changed, around.tally());
    count_losses(&lost, around.tally());
    let blocks = blocks.into_iter().map(|block| Block {
        id: with_id(BlockContent::Divider, 0).id,
        ..block
    });
    Ok(blocks.collect())
}

/// What is different from what the text says, and what that is about.
pub(super) fn tell(changed: &Changes, tally: &mut Tally) {
    for (what, times) in changed.counts() {
        let told = changed.told().iter().filter(|told| told.what == what);
        let about = told.fold(0, |about, told| {
            tally.tell(changed_as(what), &told.text, told.times);
            about + told.times
        });
        tally.add(changed_as(what), times.saturating_sub(about));
    }
}

/// A picture that is written into its address.
pub(super) fn embedded(address: &str, files: &mut Files, tally: &mut Tally) -> Leads {
    let picture = EmbeddedImage::parse(address).ok().and_then(|picture| {
        let bytes = STANDARD.decode(picture.base64()).ok()?;
        let ending = picture.format().mime().rsplit('/').next().unwrap_or("png");
        let name = format!("image.{ending}");
        let file = files.add(FileContent::Embedded(bytes), &name, tally)?;
        Some(Leads::Picture { file, name })
    });
    picture.unwrap_or_else(|| {
        tally.once(ImportWarning::MissingImage);
        Leads::Nowhere
    })
}

fn changed_as(what: Changed) -> ImportWarning {
    match what {
        Changed::Anchor => ImportWarning::AnchorLost,
        Changed::AddressAsText => ImportWarning::AddressAsText,
        Changed::EmbedAsLink => ImportWarning::IncludedNoteAsLink,
        Changed::RemotePictureAsLink => ImportWarning::RemoteImageAsLink,
        Changed::PictureAsLink => ImportWarning::PictureAsLink,
        Changed::PictureMoved => ImportWarning::PictureMoved,
        Changed::CommentRemoved => ImportWarning::CommentRemoved,
        Changed::PictureVersion => ImportWarning::PictureVersionLeftOut,
        Changed::CommentUnclear => ImportWarning::CommentUnclear,
        Changed::TaskState => ImportWarning::CustomTaskState,
        Changed::UnknownCallout => ImportWarning::UnknownCallout,
        Changed::FoldedCallout => ImportWarning::CalloutAsToggle,
        Changed::FootnoteAsText => ImportWarning::FootnoteAsText,
        Changed::FormulaAsText => ImportWarning::FormulaAsText,
        Changed::HtmlAsText => ImportWarning::HtmlAsText,
    }
}

fn count_losses(lost: &Losses, tally: &mut Tally) {
    for loss in lost {
        tally.once(match loss {
            MarkdownLoss::HeadingLevel => ImportWarning::HeadingLevelLost,
            MarkdownLoss::TableAlignment | MarkdownLoss::TableLayout => ImportWarning::LayoutLost,
            MarkdownLoss::Nesting => ImportWarning::NestingFlattened,
            MarkdownLoss::Address | MarkdownLoss::LinkDefinition => ImportWarning::LinkRemoved,
            MarkdownLoss::Image => ImportWarning::PictureAsLink,
            MarkdownLoss::Color
            | MarkdownLoss::Comment
            | MarkdownLoss::ImageWidth
            | MarkdownLoss::ImageAlign
            | MarkdownLoss::HtmlHeight
            | MarkdownLoss::LongLines
            | MarkdownLoss::ListNumber
            | MarkdownLoss::UnknownBlock
            | MarkdownLoss::LinkTitle
            | MarkdownLoss::CodeInfo => ImportWarning::FormattingLost,
        });
    }
}
