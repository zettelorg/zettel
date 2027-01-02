//! `/api/admin/meaning`: which model reads the pages. And what everybody in a workspace can read about it.
//!
//! An admin of the server alone decides, for any address. Nobody is asked: so everybody can read where their text goes.

use std::time::Duration;

use axum::Json;
use axum::extract::State;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::{
    AiProvider, ApiErrorCode, MeaningChoice, MeaningFit, MeaningFound, MeaningInfo, MeaningModel,
    MeaningModelInput, MeaningNumbers, MeaningOverview, MeaningPrefix, MeaningProblem,
    MeaningReading, MeaningTrial, MeaningTrialInput, MeaningTrouble, MeaningUnfit, MeaningWords,
    WorkspaceId, WorkspaceRole,
};
use zettel_db::assistant::StoredConnection;
use zettel_db::meaning::{PageReader, PageReaders, ReadSpaces, TriedModel};
use zettel_db::{Db, Refusal};
use zettel_meaning::Size;
use zettel_meaning::ruler::{Judgement, NoThreshold};

use super::Meaning;
use super::reader::{Reader, Standing};
use super::remote::Stuck;
use super::trial::{Fit, Trial, Unfit, Wish, Words};
use crate::app_error::AppError;
use crate::assistant::checks::failure;
use crate::assistant::connections::destination;
use crate::assistant::way::on;
use crate::auth::{AnyMemberSession, AsInstanceAdmin, Scoped};
use crate::error::Refusals;
use crate::http::Body;
use crate::{Ai, ApiError, AppState};

/// About how many texts go for a page: three pieces of it, and the fixed one by which another model is noticed.
const TEXTS: u32 = 4;

const TURNED_OFF: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "search by meaning is turned off on this server (ZETTEL_MEANING)",
);
const NOT_THE_ONE: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "this is not the model that was tried last, or it is of no use: try it again",
);

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_meaning_overview, set_meaning_model))
        .routes(routes!(start_meaning_trial))
        .routes(routes!(get_meaning_info))
}

/// Shows which model reads the pages for search by meaning, how far it is, and what came of trying another one.
#[utoipa::path(
    get,
    path = "/api/admin/meaning",
    tag = "admin",
    extensions(("x-audience" = json!("instance_admin")), ("x-token" = json!("none"))),
    responses(
        (status = 200, description = "The model and the last trial", body = MeaningOverview),
        Refusals,
    )
)]
pub(crate) async fn get_meaning_overview(
    State(state): State<AppState>,
    AsInstanceAdmin(_): AsInstanceAdmin,
) -> Result<Json<MeaningOverview>, AppError> {
    let readers = state.db().page_readers().await?;
    Ok(Json(overview(&state, &readers).await?))
}

/// Tries a model for search by meaning, in the background.
///
/// It gets made-up text, and nothing of any page. The overview says what came of it. Whoever begins another trial ends the one before.
///
/// `bad_request`: a connection to the Claude API has no such model (`field` is `connection_id`). `not_found`: there is no such
/// connection. `conflict`: search by meaning is turned off.
#[utoipa::path(
    post,
    path = "/api/admin/meaning/trial",
    tag = "admin",
    extensions(
        ("x-audience" = json!("instance_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
    ),
    request_body = MeaningTrialInput,
    responses(
        (status = 200, description = "It is being tried", body = MeaningOverview),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn start_meaning_trial(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
    Body(input): Body<MeaningTrialInput>,
) -> Result<Json<MeaningOverview>, AppError> {
    on(&state)?;
    let meaning = state.meaning().ok_or(TURNED_OFF)?;
    let connection = state
        .db()
        .ai_connection(&admin, input.connection_id)
        .await?;
    match connection.provider {
        AiProvider::Compatible => {}
        AiProvider::Claude => {
            return Err(AppError::bad_request(
                "connection_id",
                "the Claude API has no model for this: take a connection of the other kind",
            ));
        }
    }
    let readers = state.db().page_readers().await?;
    let prefix = |it: Option<MeaningPrefix>| it.map(|it| it.as_str().to_owned());
    meaning.try_model(
        connection,
        Wish {
            model: input.model,
            size: input.numbers.and_then(|it| Size::new(it.get().into())),
            before_question: prefix(input.before_question),
            before_page: prefix(input.before_page),
        },
    );
    Ok(Json(overview(&state, &readers).await?))
}

/// Chooses the model that reads the pages: the one that was tried last, or the one that comes with the server.
///
/// From then on the text of every page in a space that is open to the assistant goes to the address of the connection, and so does
/// whatever anybody searches for. All pages are read anew, and the model before answers meanwhile.
///
/// `bad_request`: a field is missing that says which trial it is and where the text goes, or stands beside `built_in`. `conflict`: another
/// model was tried since, the connection leads somewhere else by now, or this model is of no use.
#[utoipa::path(
    put,
    path = "/api/admin/meaning",
    tag = "admin",
    extensions(
        ("x-audience" = json!("instance_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
    ),
    request_body = MeaningModelInput,
    responses(
        (status = 200, description = "The model that reads from now on", body = MeaningOverview),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn set_meaning_model(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
    Body(input): Body<MeaningModelInput>,
) -> Result<Json<MeaningOverview>, AppError> {
    let outcome = match MeaningChoice::try_from(input)? {
        MeaningChoice::BuiltIn => None,
        MeaningChoice::Tried { trial_id, origin } => {
            on(&state)?;
            match state.meaning().ok_or(TURNED_OFF)?.trial() {
                Trial::Done(outcome) if outcome.connection.origin == origin => {
                    let fits = outcome.result.as_ref().map_err(|_unfit| NOT_THE_ONE)?;
                    let fit = fits.of(trial_id).ok_or(NOT_THE_ONE)?.clone();
                    Some((outcome, fit))
                }
                Trial::Done(_) | Trial::Never | Trial::Running(_) => return Err(NOT_THE_ONE.into()),
            }
        }
    };
    // Before anything is stored: an answer that looks afterwards fails if the database goes away then.
    let trial = match state.meaning() {
        Some(meaning) => trial(state.db(), meaning).await?,
        None => MeaningTrial::Never,
    };
    let changing = state.clone();
    let work = async move {
        let chosen = outcome.as_ref();
        let chosen = chosen.map(|(outcome, fit)| (&outcome.connection, &fit.tried));
        let readers = changing.db().choose_page_reader(&admin, chosen).await;
        // Also if nobody knows whether it was stored: what is read next says it.
        if let Some(meaning) = changing.meaning() {
            meaning.choose_again();
        }
        readers
    };
    let readers = state.to_its_end(work).await?;
    let reading = MeaningReading::Beginning;
    Ok(Json(said(&state, &readers?, reading, trial)?))
}

/// Says where the text of the pages goes for search by meaning.
///
/// Whoever asks is about to search or reads the settings: a model that is taken out of memory when nobody uses it is loaded again.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/search/meaning",
    tag = "search",
    extensions(("x-audience" = json!("member")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 200, description = "Where the text goes", body = MeaningInfo),
        Refusals,
    )
)]
pub(crate) async fn get_meaning_info(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberSession>,
) -> Result<Json<MeaningInfo>, AppError> {
    let Some(meaning) = state.meaning() else {
        return Ok(Json(MeaningInfo::Nobody));
    };
    meaning.wake(scope.workspace_id());
    let readers = state.db().page_readers().await?;
    let Some((connection, tried)) = chosen(&state, &readers) else {
        return Ok(Json(if meaning.is_off() {
            MeaningInfo::Nobody
        } else {
            MeaningInfo::ThisServer
        }));
    };
    // As with the assistant, a guest learns that their text goes out, and nothing of the network of the server.
    Ok(Json(if scope.shown_role() == WorkspaceRole::Guest {
        MeaningInfo::AnotherComputerUntold
    } else {
        MeaningInfo::AnotherComputer {
            destination: destination(connection.origin.clone()),
            model: tried.model.clone(),
        }
    }))
}

/// The model of somebody else that reads. None does where AI is turned off, whatever was chosen.
fn chosen<'a>(
    state: &AppState,
    readers: &'a PageReaders,
) -> Option<(&'a StoredConnection, &'a TriedModel)> {
    match (&readers.now, state.config().ai) {
        (PageReader::Theirs(model), Ai::On) => Some((&model.connection, &model.tried)),
        (PageReader::Theirs(_), Ai::Off) | (PageReader::BuiltIn, Ai::On | Ai::Off) => None,
    }
}

fn shown(connection: &StoredConnection, tried: &TriedModel) -> Result<MeaningModel, AppError> {
    let numbers = u16::try_from(tried.size.numbers()).ok();
    let numbers = numbers.and_then(|it| MeaningNumbers::try_from(it).ok());
    let prefix = |it: &String| MeaningPrefix::try_from(it.clone()).map_err(|it| unreadable(&it));
    Ok(MeaningModel {
        connection_id: connection.id,
        connection_name: connection.name.clone(),
        model: tried.model.clone(),
        destination: destination(connection.origin.clone()),
        numbers: numbers.ok_or_else(|| unreadable(&"its size"))?,
        before_question: prefix(&tried.before_question)?,
        before_page: prefix(&tried.before_page)?,
        english_alone: tried.english_alone,
    })
}

fn unreadable(what: &dyn std::fmt::Display) -> AppError {
    AppError::Internal(anyhow::anyhow!("what is stored of a model is none: {what}"))
}

async fn overview(state: &AppState, readers: &PageReaders) -> Result<MeaningOverview, AppError> {
    let Some(meaning) = state.meaning() else {
        return said(state, readers, MeaningReading::Off, MeaningTrial::Never);
    };
    let (reading, trial) = tokio::try_join!(
        reading(state.db(), meaning, readers),
        trial(state.db(), meaning)
    )?;
    said(state, readers, reading, trial)
}

/// It asks the database nothing.
fn said(
    state: &AppState,
    readers: &PageReaders,
    reading: MeaningReading,
    trial: MeaningTrial,
) -> Result<MeaningOverview, AppError> {
    let others_allowed = state.config().ai == Ai::On;
    let Some(meaning) = state.meaning() else {
        // Nothing is read, and nothing goes anywhere, whatever was chosen.
        return Ok(MeaningOverview {
            reading: MeaningReading::Off,
            model: None,
            trouble: None,
            others_allowed,
            trial,
        });
    };
    let model = match chosen(state, readers) {
        None => None,
        Some((connection, tried)) => Some(shown(connection, tried)?),
    };
    let is_ai_on = meaning.shared.sources.ways.is_some();
    let trouble = match meaning.shared.readers.now() {
        // What the one before had trouble with says nothing about the one that was chosen.
        Some(reader) if reader.standing(readers, is_ai_on) == Standing::Former => None,
        Some(Reader::Theirs(theirs)) => theirs.trouble(),
        Some(Reader::Here(_)) | None => None,
    };
    Ok(MeaningOverview {
        reading,
        model,
        trouble: trouble.map(|(at, stuck)| MeaningTrouble {
            at: at.into(),
            problem: problem(stuck),
        }),
        others_allowed,
        trial,
    })
}

async fn reading(
    db: &Db,
    meaning: &Meaning,
    readers: &PageReaders,
) -> Result<MeaningReading, AppError> {
    let Some(reader) = meaning.shared.readers.now() else {
        return Ok(if meaning.is_off() {
            MeaningReading::NoModel
        } else {
            MeaningReading::Beginning
        });
    };
    let one_before_answers = match reader.standing(readers, meaning.shared.sources.ways.is_some()) {
        // What that one has read says nothing about the one that was chosen.
        Standing::Former => return Ok(MeaningReading::Beginning),
        Standing::Alone => false,
        Standing::BesideFormer => true,
    };
    let (read, all) = db
        .pages_with_meaning((reader.made_by(), reader.spaces()))
        .await?;
    if read >= all && !one_before_answers {
        return Ok(MeaningReading::Ready);
    }
    // All of it only when it is done.
    let percent = (read * 100).checked_div(all).unwrap_or(100).min(99);
    Ok(MeaningReading::Reading {
        percent: u8::try_from(percent).unwrap_or(99),
        one_before_answers,
    })
}

async fn trial(db: &Db, meaning: &Meaning) -> Result<MeaningTrial, AppError> {
    let outcome = match meaning.trial() {
        Trial::Never => return Ok(MeaningTrial::Never),
        Trial::Running(what) => {
            let (connection, wish) = &*what;
            return Ok(MeaningTrial::Running {
                connection_id: connection.id,
                model: wish.model.clone(),
            });
        }
        Trial::Done(outcome) => outcome,
    };
    let fits = match &outcome.result {
        Ok(fits) => fits,
        Err(why) => {
            return Ok(MeaningTrial::Unfit {
                connection_id: outcome.connection.id,
                model: outcome.wish.model.clone(),
                reason: unfit(why),
            });
        }
    };
    let pages = db.most_pages_for_a_model().await?;
    let fit = async |fit: &Fit| {
        let of = (fit.tried.made_by(), ReadSpaces::OpenToAi);
        let (read, all) = db.pages_with_meaning(of).await?;
        let compared = meaning.shared.pages_compared(fit.tried.size);
        Ok::<_, AppError>(MeaningFit {
            id: fit.id,
            model: shown(&outcome.connection, &fit.tried)?,
            found: found((fit.right, fit.wrong, fit.wrong_elsewhere)),
            words: match fit.words {
                Words::Known => MeaningWords::Known,
                Words::Entered => MeaningWords::Entered,
                Words::Tried => MeaningWords::Tried,
            },
            minutes: minutes(fit.for_a_piece, all.saturating_sub(read)),
            pages_compared: count(compared),
            compares_all: compared >= pages,
        })
    };
    let it = Judgement::OF_BUILT_IN;
    Ok(MeaningTrial::Fit {
        fit: Box::new(fit(&fits.fit).await?),
        fewer: match &fits.fewer {
            None => None,
            Some(fewer) => Some(Box::new(fit(fewer).await?)),
        },
        built_in_found: found((it.right, it.wrong, it.wrong_elsewhere)),
    })
}

fn found((right, wrong, elsewhere): (usize, usize, usize)) -> MeaningFound {
    MeaningFound {
        right: count(right),
        answered: count(Judgement::ENGLISH),
        wrong: count(wrong),
        unanswered: count(Judgement::UNANSWERED),
        wrong_in_others: count(elsewhere),
        unanswered_in_others: count(Judgement::FOREIGN),
    }
}

fn count(of: usize) -> u32 {
    u32::try_from(of).unwrap_or(u32::MAX)
}

/// About how long it takes for so many pages, and a minute at least.
fn minutes(for_a_piece: Duration, pages: u64) -> u32 {
    let pages = u32::try_from(pages).unwrap_or(u32::MAX);
    let all = for_a_piece.saturating_mul(pages.saturating_mul(TEXTS));
    u32::try_from(all.as_millis().div_ceil(60_000).max(1)).unwrap_or(u32::MAX)
}

fn problem(stuck: Stuck) -> MeaningProblem {
    match stuck {
        Stuck::Provider(broken) => MeaningProblem::Provider {
            failure: failure(broken),
        },
        Stuck::KeyClosed => MeaningProblem::KeyUnreadable,
        Stuck::NoAddress => MeaningProblem::NoAddress,
        Stuck::OtherSize(numbers) => MeaningProblem::OtherNumbers {
            numbers: count(numbers),
        },
        Stuck::OtherModel => MeaningProblem::OtherModel,
    }
}

fn unfit(why: &Unfit) -> MeaningUnfit {
    match why {
        Unfit::Stuck(stuck) => MeaningUnfit::Problem {
            problem: problem(stuck.clone()),
        },
        Unfit::Size(numbers) | Unfit::OtherSize(numbers) => MeaningUnfit::Numbers {
            numbers: count(*numbers),
        },
        Unfit::ReadsTooLittle => MeaningUnfit::ReadsTooLittle,
        Unfit::NoDirection
        | Unfit::TellsNothingApart(NoThreshold::Incomplete | NoThreshold::NoDifference) => {
            MeaningUnfit::TellsNothingApart
        }
        Unfit::TellsNothingApart(NoThreshold::TooFewRight { right }) => MeaningUnfit::TooFewRight {
            right: count(*right),
            of: count(Judgement::ENGLISH),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_long_it_takes_is_rounded_up() {
        let piece = Duration::from_millis(100);
        for (pages, expected) in [(0, 1), (1, 1), (150, 1), (151, 2), (10_000, 67)] {
            assert_eq!(minutes(piece, pages), expected, "{pages}");
        }
        assert!(minutes(Duration::MAX, u64::MAX) > 1_000_000);
    }
}
