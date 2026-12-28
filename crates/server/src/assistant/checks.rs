//! Checks of connections, which run in the background: a model at home may have to be loaded first, which takes longer
//! than anybody waits for an answer.
//!
//! What came of the last one is kept in memory only. It is about one moment, and a provider's words are in it.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::{Mutex, MutexGuard, PoisonError};

use time::OffsetDateTime;
use tokio::sync::Semaphore;
use tokio_util::sync::{CancellationToken, DropGuard};
use zettel_ai::check::{Checked, LongText, UsesTools, check, context_of};
use zettel_ai::{Broken, Endpoint, FoundModel, Trouble};
use zettel_api::{
    AiAddress, AiCheck, AiConnectionId, AiFailure, AiLongText, AiModel, AiModelCheck, AiModelList,
    AiModelName, AiModelResult, AiTools, AiTrouble,
};
use zettel_db::InstanceAdmin;

use crate::AppState;

/// So many run at a time, and the others wait.
const AT_A_TIME: usize = 4;

#[derive(Debug)]
enum Slot {
    /// The check ends with it.
    Running {
        _end: DropGuard,
    },
    Done(Box<AiCheck>),
}

#[derive(Debug)]
pub(super) struct Checks {
    slots: Mutex<HashMap<AiConnectionId, Slot>>,
    turns: Semaphore,
}

impl Default for Checks {
    fn default() -> Self {
        Self {
            slots: Mutex::default(),
            turns: Semaphore::new(AT_A_TIME),
        }
    }
}

/// What to check.
pub(super) struct Wanted {
    pub(super) id: AiConnectionId,
    pub(super) address: AiAddress,
    pub(super) endpoint: Endpoint,
    pub(super) model: Option<AiModelName>,
}

impl Checks {
    fn slots(&self) -> MutexGuard<'_, HashMap<AiConnectionId, Slot>> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn of(&self, id: AiConnectionId) -> AiCheck {
        match self.slots().get(&id) {
            None => AiCheck::Never,
            Some(Slot::Running { .. }) => AiCheck::Running,
            Some(Slot::Done(check)) => check.as_ref().clone(),
        }
    }

    /// Ends the check of a connection that is another one by now, and forgets what came of the last one.
    pub(super) fn forget(&self, id: AiConnectionId) {
        self.slots().remove(&id);
    }

    /// `None` if one is running already.
    fn begin(&self, id: AiConnectionId) -> Option<CancellationToken> {
        let mut slots = self.slots();
        let slot = slots.entry(id);
        if let Entry::Occupied(slot) = &slot
            && matches!(slot.get(), Slot::Running { .. })
        {
            return None;
        }
        let token = CancellationToken::new();
        let _end = token.clone().drop_guard();
        slot.insert_entry(Slot::Running { _end });
        Some(token)
    }

    /// Keeps what came of a check, unless it was ended. A new one may be running by then.
    fn end(&self, id: AiConnectionId, token: &CancellationToken, check: AiCheck) {
        let mut slots = self.slots();
        if !token.is_cancelled()
            && let Some(slot) = slots.get_mut(&id)
        {
            *slot = Slot::Done(Box::new(check));
        }
    }
}

/// Begins to check a connection. If somebody has done so already, there is nothing to do.
pub(super) fn start(state: &AppState, admin: InstanceAdmin, wanted: Wanted) {
    let Some(token) = state.assistant().checks.begin(wanted.id) else {
        return;
    };
    let state = state.clone();
    // What waits for the last sockets when the server stops waits for this as well.
    state.sockets().clone().spawn(async move {
        let work = run(&state, &admin, &wanted, &token);
        tokio::select! {
            () = token.cancelled() => {}
            () = state.shutdown().cancelled() => {}
            () = work => {}
        }
    });
}

async fn run(state: &AppState, admin: &InstanceAdmin, wanted: &Wanted, token: &CancellationToken) {
    let checks = &state.assistant().checks;
    let Ok(_turn) = checks.turns.acquire().await else {
        return;
    };
    let listed = wanted.endpoint.models().await;
    let model = match &wanted.model {
        Some(model) => Some(try_model(&wanted.endpoint, model, &listed).await),
        None => None,
    };
    let found = learned(&listed, model.as_ref());
    if !found.is_empty() {
        let noted = state
            .db()
            .note_ai_models(admin, wanted.id, &wanted.address, &found)
            .await;
        if let Err(error) = noted {
            tracing::warn!("what a check has found out is not stored: {error:#}");
        }
    }
    let check = AiCheck::Done {
        at: OffsetDateTime::now_utc().into(),
        list: match listed {
            Ok(models) => AiModelList::Listed {
                models: models.into_iter().filter_map(found_model).collect(),
            },
            Err(broken) => AiModelList::Failed {
                failure: failure(broken),
            },
        },
        model,
    };
    checks.end(wanted.id, token, check);
}

async fn try_model(
    endpoint: &Endpoint,
    name: &AiModelName,
    listed: &Result<Vec<FoundModel>, Broken>,
) -> AiModelCheck {
    let (nobody_there, context) = match listed {
        Ok(models) => (None, context_of(models, name.as_str())),
        // Asking once more would only make somebody wait.
        Err(broken) => match broken.trouble {
            Trouble::NotReached | Trouble::AddressNotAllowed | Trouble::KeyRefused => {
                (Some(broken.clone()), None)
            }
            // Some have no list, and answer all the same.
            Trouble::NoCredit
            | Trouble::Busy
            | Trouble::ModelUnknown
            | Trouble::BadAnswer
            | Trouble::Refused => (None, None),
        },
    };
    let result = match nobody_there {
        Some(broken) => AiModelResult::Failed {
            failure: failure(broken),
        },
        None => {
            // Any number that is another one each time.
            let any = usize::from(uuid::Uuid::new_v4().as_bytes()[0]);
            result(check(endpoint, name.as_str(), context, any).await)
        }
    };
    AiModelCheck {
        model: name.clone(),
        result,
    }
}

/// What is worth keeping of models: whether they use tools, and how much they read.
fn learned(listed: &Result<Vec<FoundModel>, Broken>, tried: Option<&AiModelCheck>) -> Vec<AiModel> {
    let listed = listed.iter().flatten().cloned();
    let mut found: Vec<AiModel> = listed.filter_map(found_model).collect();
    found.retain(|model| model.tools != AiTools::Unknown || model.context_tokens.is_some());
    if let Some(AiModelCheck { model, result }) = tried
        && let AiModelResult::Answered { tools, .. } = result
    {
        let known = found.iter().position(|it| it.name == *model);
        let known = known.map(|at| found.swap_remove(at));
        found.push(AiModel {
            name: model.clone(),
            tools: *tools,
            context_tokens: known.and_then(|model| model.context_tokens),
        });
    }
    found
}

/// `None` for a name that no model can have here.
fn found_model(model: FoundModel) -> Option<AiModel> {
    Some(AiModel {
        name: AiModelName::try_from(model.name).ok()?,
        tools: if model.uses_tools {
            AiTools::Yes
        } else {
            AiTools::Unknown
        },
        context_tokens: model.context_tokens.filter(|tokens| *tokens > 0),
    })
}

fn result(checked: Checked) -> AiModelResult {
    match checked.answer {
        Err(broken) => AiModelResult::Failed {
            failure: failure(broken),
        },
        Ok(()) => AiModelResult::Answered {
            tools: match checked.uses_tools {
                UsesTools::Yes => AiTools::Yes,
                UsesTools::No => AiTools::No,
                UsesTools::Unknown => AiTools::Unknown,
            },
            long_text: match checked.long_text {
                LongText::Kept => AiLongText::Kept,
                LongText::Forgotten => AiLongText::Forgotten,
                LongText::NotTried => AiLongText::NotTried,
            },
        },
    }
}

fn failure(broken: Broken) -> AiFailure {
    AiFailure {
        why: match broken.trouble {
            Trouble::NotReached => AiTrouble::NotReached,
            Trouble::AddressNotAllowed => AiTrouble::AddressNotAllowed,
            Trouble::KeyRefused => AiTrouble::KeyRefused,
            Trouble::NoCredit => AiTrouble::NoCredit,
            Trouble::Busy => AiTrouble::Busy,
            Trouble::ModelUnknown => AiTrouble::ModelUnknown,
            Trouble::BadAnswer => AiTrouble::BadAnswer,
            Trouble::Refused => AiTrouble::Refused,
        },
        said: broken.said,
    }
}
