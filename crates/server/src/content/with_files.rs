//! Texts that files come with: `![a map](file:0)` in one shows the first of them.
//!
//! The files are had first, and only then a text can be read as a page will have it: what they are called there, and which of
//! them it shows. The ones that it does not show go to its end. So a page never has a text with holes in it: a text that
//! names a file which did not come is refused before anything is stored, and a file that does not come leaves the page as it was.

use std::time::Duration;

use tokio::time::timeout_at;
use zettel_api::{Block, MarkdownWrite, NewFile, PageId, StoredFile};
use zettel_db::Scope;
use zettel_doc::markdown::{Filled, WithFiles, file_line, fill, names_files, weigh_markdown};

use super::markdown::unreadable;
use super::memory::{check_new, claim, whose};
use super::showing::may_show;
use crate::app_error::AppError;
use crate::files::{Ahead, bring, not_shown, stored_before};
use crate::http::AnswerBy;
use crate::{AppState, Lane};

/// The time that is left to store something once it is ready.
const STORING: Duration = Duration::from_secs(4);

/// One of the texts of a request, and the field that it came as.
struct Said<'a> {
    field: String,
    markdown: &'a mut String,
}

/// What comes with a text whose files are there.
#[derive(Debug, Default)]
pub(super) struct Ready {
    /// The files that it does not show, for its end.
    pub(super) others: Vec<Block>,
    /// All of its files, in the order in which they were sent.
    pub(super) files: Vec<StoredFile>,
    /// Those of them that are on no page yet.
    pub(super) ahead: Ahead,
}

/// Waits for what comes before anything is stored, until there is just time enough for that. However many things it waits for,
/// they have one end.
pub(super) async fn prepared<T>(
    by: AnswerBy,
    preparing: impl Future<Output = Result<T, AppError>>,
) -> Result<T, AppError> {
    let prepared = timeout_at(by.leaves(STORING), preparing).await;
    prepared.unwrap_or(Err(AppError::PageBusy))
}

/// Puts the files of a change on the page, which is there, and names them in its texts by what they are called now. Returns
/// those that the texts do not show, and all of them.
pub(super) async fn ready_to_write(
    state: &AppState,
    (scope, page): (&Scope, PageId),
    (change, files): (&mut MarkdownWrite, Vec<NewFile>),
    by: AnswerBy,
) -> Result<(Vec<Block>, Vec<StoredFile>), AppError> {
    let texts = texts_of(change);
    if brings_nothing(&texts, &files) {
        return Ok(Default::default());
    }
    // What would be refused whatever the files are is refused before one is asked for.
    let page = may_show(state, scope, page).await?;
    let stored = stored_before(state, &page, files.len()).await?;
    let ready = ready(state, scope, (texts, files), stored.clone(), by);
    let ready = prepared(by, ready).await;
    let ready = ready.map_err(|error| not_shown(state, scope, stored, error))?;
    ready.ahead.put_on(state, &page, &ready.files).await?;
    Ok((ready.others, ready.files))
}

/// The new texts that a change has.
fn texts_of(change: &mut MarkdownWrite) -> Vec<Said<'_>> {
    match change {
        MarkdownWrite::Append { markdown, .. } | MarkdownWrite::Replace { markdown, .. } => {
            vec![the_text(markdown)]
        }
        MarkdownWrite::Exchange { pieces, .. } => {
            let pieces = pieces.iter_mut().enumerate();
            let new = pieces.map(|(number, piece)| Said {
                field: format!("pieces[{number}].new"),
                markdown: &mut piece.new,
            });
            new.collect()
        }
    }
}

fn the_text(markdown: &mut String) -> Said<'_> {
    Said {
        field: "markdown".to_owned(),
        markdown,
    }
}

fn brings_nothing(texts: &[Said<'_>], files: &[NewFile]) -> bool {
    files.is_empty() && !texts.iter().any(|text| names_files(text.markdown))
}

/// The same for the text of a page that is not there yet, which gets its files when it is made. Whoever asks has been told that
/// they may make it.
pub(super) async fn ready_to_make(
    state: &AppState,
    scope: &Scope,
    (markdown, files): (&mut String, Vec<NewFile>),
    by: AnswerBy,
) -> Result<Ready, AppError> {
    let texts = vec![the_text(markdown)];
    if brings_nothing(&texts, &files) {
        return Ok(Ready::default());
    }
    // Nobody need be asked for the files of a page that was made before.
    state.db().is_new_edit(scope).await?;
    ready(state, scope, (texts, files), Vec::new(), by).await
}

/// Has the files that were `sent` come, and names them in the texts that were `said`. The first of them are `files` already, and
/// need not come again.
async fn ready(
    state: &AppState,
    scope: &Scope,
    (said, sent): (Vec<Said<'_>>, Vec<NewFile>),
    mut files: Vec<StoredFile>,
    by: AnswerBy,
) -> Result<Ready, AppError> {
    let texts = read(state, scope, &said, sent.len()).await?;
    let ahead = bring(state, scope, (sent, files.len()), by).await?;
    files.extend(ahead.files());
    let Filled { texts, others } = filled(state, scope, texts, files.clone()).await?;
    for (said, filled) in said.into_iter().zip(texts) {
        *said.markdown = filled;
    }
    Ok(Ready {
        others,
        files,
        ahead,
    })
}

/// Reads texts with which `count` files came. It refuses one that names another file.
async fn read(
    state: &AppState,
    scope: &Scope,
    said: &[Said<'_>],
    count: usize,
) -> Result<Vec<WithFiles>, AppError> {
    let takes = weight(said.iter().map(|it| it.markdown.as_str()));
    check_new(state, takes)?;
    let claim = claim(state, whose(scope), takes).await?;
    let said = said
        .iter()
        .map(|it| (it.field.clone(), it.markdown.clone()));
    let said: Vec<_> = said.collect();
    let read = state.cpu().run(Lane::Interactive, move || {
        let _claim = claim;
        let read = |(field, markdown)| {
            WithFiles::read(markdown, count).map_err(|wrong| AppError::BadRequest {
                message: format!("{wrong}. Send each as one of `files`"),
                field: Some(field),
            })
        };
        said.into_iter().map(read).collect()
    });
    read.await?
}

async fn filled(
    state: &AppState,
    scope: &Scope,
    texts: Vec<WithFiles>,
    files: Vec<StoredFile>,
) -> Result<Filled, AppError> {
    let takes = weight(texts.iter().map(WithFiles::as_sent));
    let claim = claim(state, whose(scope), takes).await?;
    let filled = state.cpu().run(Lane::Interactive, move || {
        let _claim = claim;
        fill(&texts, &files)
    });
    filled.await?.map_err(|error| unreadable(&error))
}

fn weight<'a>(texts: impl Iterator<Item = &'a str>) -> usize {
    texts.map(weigh_markdown).fold(0, usize::saturating_add)
}

/// The line that shows each of these.
pub(super) fn lines(files: &[StoredFile]) -> Vec<String> {
    files.iter().map(file_line).collect()
}
