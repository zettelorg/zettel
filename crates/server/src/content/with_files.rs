//! Texts that files come with: `![a map](file:0)` in one shows the first of them.
//!
//! The files are had first, and only then a text can be read as a page will have it: what they are called there, and which of
//! them it shows. The ones that it does not show go to its end. So a page never has a text with holes in it: a text that
//! names a file which did not come is refused before anything is stored, and a file that does not come leaves the page as it was.

use zettel_api::{AndFiles, Block, MarkdownWrite, PageId, StoredFile, WrittenMarkdown};
use zettel_db::{DbError, Scope};
use zettel_doc::markdown::{Filled, WithFiles, file_line, fill, names_files, weigh_markdown};

use super::markdown::unreadable;
use super::memory::{check_new, claim, whose};
use super::showing::may_show;
use crate::app_error::AppError;
use crate::files::{Ahead, Brought, bring_ahead, bring_onto};
use crate::{AppState, Lane};

/// One of the texts of a request, and the field that it came as.
struct Said {
    field: String,
    markdown: String,
}

/// What a page gets, when its files are there.
#[derive(Debug, Default)]
pub(super) struct Ready<Files> {
    /// The files that the text does not show, for its end.
    pub(super) others: Vec<Block>,
    pub(super) files: Files,
}

/// The files of a change of a page that is there. Its texts name them by what they are called there afterwards.
pub(super) async fn ready_to_write(
    state: &AppState,
    (scope, page): (&Scope, PageId),
    AndFiles { mut change, files }: AndFiles<MarkdownWrite>,
) -> Result<(MarkdownWrite, Ready<Brought>), AppError> {
    let texts = texts_of(&mut change);
    if files.is_empty() && !texts.iter().any(|text| names_files(text)) {
        return Ok((change, Ready::default()));
    }
    let is_piece = matches!(change, MarkdownWrite::Exchange { .. });
    let texts = texts_of(&mut change).into_iter().enumerate();
    let said = texts.map(|(number, text)| Said {
        field: match is_piece {
            true => format!("pieces[{number}].new"),
            false => "markdown".to_owned(),
        },
        markdown: std::mem::take(text),
    });
    let said = said.collect();
    // What would be refused whatever the files are is refused before one is stored.
    let page = may_show(state, scope, page).await?;
    let texts = read(state, scope, said, files.len()).await?;
    let files = bring_onto(state, &page, files).await?;
    let filled = filled(state, scope, texts, files.files()).await;
    let Filled { texts, others } = filled.map_err(|error| not_written(files.files(), error))?;
    for (text, filled) in texts_of(&mut change).into_iter().zip(texts) {
        *text = filled;
    }
    Ok((change, Ready { others, files }))
}

/// The new texts that a change has.
fn texts_of(change: &mut MarkdownWrite) -> Vec<&mut String> {
    match change {
        MarkdownWrite::Append { markdown, .. } | MarkdownWrite::Replace { markdown, .. } => {
            vec![markdown]
        }
        MarkdownWrite::Exchange { pieces, .. } => {
            pieces.iter_mut().map(|piece| &mut piece.new).collect()
        }
    }
}

/// The same for the text of a page that is not there yet. Whoever asks has been told that they may make it.
pub(super) async fn ready_to_make(
    state: &AppState,
    scope: &Scope,
    AndFiles {
        change: markdown,
        files,
    }: AndFiles<String>,
) -> Result<(String, Ready<Ahead>), AppError> {
    if files.is_empty() && !names_files(&markdown) {
        return Ok((markdown, Ready::default()));
    }
    // Nobody need be asked for the files of a page that was made before.
    state.db().is_new_edit(scope).await?;
    let said = Said {
        field: "markdown".to_owned(),
        markdown,
    };
    let texts = read(state, scope, vec![said], files.len()).await?;
    let files = bring_ahead(state, scope, files).await?;
    let Filled { texts, others } = filled(state, scope, texts, files.files()).await?;
    Ok((texts.concat(), Ready { others, files }))
}

/// Reads texts with which `count` files came. It refuses one that names another file.
async fn read(
    state: &AppState,
    scope: &Scope,
    said: Vec<Said>,
    count: usize,
) -> Result<Vec<WithFiles>, AppError> {
    let takes = weight(said.iter().map(|it| it.markdown.as_str()));
    check_new(state, takes)?;
    let claim = claim(state, whose(scope), takes).await?;
    let read = state.cpu().run(Lane::Interactive, move || {
        let _claim = claim;
        let read = |Said { field, markdown }| {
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

/// The answer to whoever wrote a text, with what it takes to go on: the lines of its files if it is written, and the same if it is
/// not and they are on the page all the same.
pub(super) fn told(
    files: &Brought,
    written: Result<WrittenMarkdown, AppError>,
) -> Result<WrittenMarkdown, AppError> {
    let written = written.map_err(|error| not_written(files.files(), error))?;
    files.are_shown();
    Ok(WrittenMarkdown {
        files: lines(&files.files()),
        ..written
    })
}

fn not_written(files: Vec<StoredFile>, error: AppError) -> AppError {
    // It may be written, so nobody can say that it is not.
    let is_open = matches!(error, AppError::Database(DbError::OutcomeUnknown(_)));
    if is_open || files.is_empty() {
        return error;
    }
    AppError::NotWritten {
        files,
        error: Box::new(error),
    }
}
