//! Checks of connections, which run in the background: a model at home may have to be loaded first, which takes longer
//! than anybody waits for an answer.
//!
//! What came of the last one is kept in memory only. It is about one moment, and a provider's words are in it.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use time::OffsetDateTime;
use tokio::sync::Semaphore;
use tokio_util::sync::{CancellationToken, DropGuard};
use zettel_ai::check::{Checked, LongText, UsesTools, check, context_of};
use zettel_ai::{Broken, Endpoint, FoundModel, Trouble};
use zettel_api::{
    AiCheck, AiConnectionId, AiFailure, AiLongText, AiModel, AiModelCheck, AiModelList,
    AiModelName, AiModelResult, AiSaid, AiTools, AiTrouble,
};
use zettel_db::assistant::StoredConnection;
use zettel_db::{InstanceAdmin, in_time};

use crate::AppState;

/// So many run at a time, and the others wait.
const AT_A_TIME: usize = 4;

#[derive(Debug)]
enum Slot {
    /// The check of this number, which ends with `_end`.
    Running { number: u64, _end: DropGuard },
    /// What came of the check of this connection.
    Done(Box<(StoredConnection, AiCheck)>),
}

#[derive(Debug)]
pub(super) struct Checks {
    slots: Mutex<HashMap<AiConnectionId, Slot>>,
    turns: Semaphore,
    /// The number of the next check.
    numbers: AtomicU64,
}

impl Default for Checks {
    fn default() -> Self {
        Self {
            slots: Mutex::default(),
            turns: Semaphore::new(AT_A_TIME),
            numbers: AtomicU64::new(0),
        }
    }
}

/// What to check.
pub(super) struct Wanted {
    /// As it was when the check was asked for.
    pub(super) connection: StoredConnection,
    pub(super) endpoint: Endpoint,
    pub(super) model: Option<AiModelName>,
}

impl Checks {
    fn slots(&self) -> MutexGuard<'_, HashMap<AiConnectionId, Slot>> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What is known of a connection. What came of a check that was asked for before the connection was changed, and
    /// began after that, is not about this one.
    pub(super) fn of(&self, connection: &StoredConnection) -> AiCheck {
        match self.slots().get(&connection.id) {
            None => AiCheck::Never,
            Some(Slot::Running { .. }) => AiCheck::Running,
            Some(Slot::Done(done)) => match &**done {
                (checked, check) if checked.is_the_way_of(connection) => check.clone(),
                _ => AiCheck::Never,
            },
        }
    }

    pub(super) fn is_any_running(&self) -> bool {
        let slots = self.slots();
        slots
            .values()
            .any(|slot| matches!(slot, Slot::Running { .. }))
    }

    /// Ends the check of a connection that is another one by now, and forgets what came of the last one.
    pub(super) fn forget(&self, id: AiConnectionId) {
        self.slots().remove(&id);
    }

    /// `None` if one is running already. Otherwise the number of the new one, and what ends it.
    fn begin(&self, id: AiConnectionId) -> Option<(u64, CancellationToken)> {
        let mut slots = self.slots();
        let slot = slots.entry(id);
        if let Entry::Occupied(slot) = &slot
            && matches!(slot.get(), Slot::Running { .. })
        {
            return None;
        }
        let token = CancellationToken::new();
        let _end = token.clone().drop_guard();
        let number = self.numbers.fetch_add(1, Ordering::Relaxed);
        slot.insert_entry(Slot::Running { number, _end });
        Some((number, token))
    }

    /// Keeps what came of a check of `connection`, unless it was ended. A new one may be running by then.
    fn end(&self, connection: &StoredConnection, token: &CancellationToken, check: AiCheck) {
        let mut slots = self.slots();
        if !token.is_cancelled()
            && let Some(slot) = slots.get_mut(&connection.id)
        {
            *slot = Slot::Done(Box::new((connection.clone(), check)));
        }
    }
}

/// The place of a check that is running. However the check ends, also by a panic: if nothing came of it, the place
/// is free for the next one. Without this the connection would be "being checked" until the server starts anew.
struct Place<'a> {
    checks: &'a Checks,
    id: AiConnectionId,
    number: u64,
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        let mut slots = self.checks.slots();
        // Another check may be running by now, which is not this one's to end.
        let is_ours = matches!(
            slots.get(&self.id),
            Some(Slot::Running { number, .. }) if *number == self.number
        );
        if is_ours {
            slots.remove(&self.id);
        }
    }
}

/// Begins to check a connection. If somebody has done so already, there is nothing to do.
pub(super) fn start(state: &AppState, admin: InstanceAdmin, wanted: Wanted) {
    let Some((number, token)) = state.assistant().checks.begin(wanted.connection.id) else {
        return;
    };
    let state = state.clone();
    // What waits for the last sockets when the server stops waits for this as well.
    state.sockets().clone().spawn(async move {
        let _place = Place {
            checks: &state.assistant().checks,
            id: wanted.connection.id,
            number,
        };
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
        let noted = state.db().note_ai_models(admin, &wanted.connection, &found);
        // Until it is over nobody else can use this turn.
        match in_time(noted).await {
            Ok(true) => {}
            // It is another connection by now, and what came of this check says nothing about it.
            Ok(false) => return,
            Err(error) => tracing::warn!("what a check has found out is not stored: {error:#}"),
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
    checks.end(&wanted.connection, token, check);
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
            Trouble::NotReached
            | Trouble::AddressNotAllowed
            | Trouble::LeadsOutside
            | Trouble::KeyRefused => (Some(broken.clone()), None),
            // Some have no list, and answer all the same.
            Trouble::NoCredit
            | Trouble::Busy
            | Trouble::ModelUnknown
            | Trouble::TooLong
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

pub(crate) fn failure(broken: Broken) -> AiFailure {
    AiFailure {
        why: match broken.trouble {
            Trouble::NotReached => AiTrouble::NotReached,
            Trouble::AddressNotAllowed => AiTrouble::AddressNotAllowed,
            Trouble::LeadsOutside => AiTrouble::LeadsOutside,
            Trouble::KeyRefused => AiTrouble::KeyRefused,
            Trouble::NoCredit => AiTrouble::NoCredit,
            Trouble::Busy => AiTrouble::Busy,
            Trouble::ModelUnknown => AiTrouble::ModelUnknown,
            Trouble::BadAnswer => AiTrouble::BadAnswer,
            // Nothing of a check is long, but for the text that finds out how much a model reads.
            Trouble::TooLong | Trouble::Refused => AiTrouble::Refused,
        },
        // Nobody knows what a provider writes: what cannot be seen in it is written out.
        said: broken.said.as_deref().and_then(AiSaid::nearest),
    }
}

#[cfg(test)]
mod tests {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use zettel_api::{AiProvider, AiReach};
    use zettel_db::assistant::SealedKey;

    use super::*;

    fn connection(key: u8) -> StoredConnection {
        let address = |raw: &str| raw.to_owned().try_into().unwrap();
        StoredConnection {
            id: AiConnectionId(uuid::Uuid::nil()),
            name: "At home".to_owned().try_into().unwrap(),
            provider: AiProvider::Compatible,
            address: address("https://api.example.org/v1"),
            origin: address("https://api.example.org"),
            key: Some(SealedKey::new(vec![key; 60])),
            models: Vec::new(),
            reach: AiReach::MadeByAdmins,
            person_daily_tokens: 1,
            workspace_daily_tokens: 1,
        }
    }

    /// The check was asked for, the connection was changed, and only then the check began: nothing ended it.
    #[test]
    fn what_came_of_a_check_is_not_shown_of_another_connection() {
        let checks = Checks::default();
        let (old, new) = (connection(1), connection(2));
        checks.forget(new.id);
        let (_number, token) = checks.begin(old.id).unwrap();
        let done = AiCheck::Done {
            at: OffsetDateTime::UNIX_EPOCH.into(),
            list: AiModelList::Listed { models: Vec::new() },
            model: None,
        };
        checks.end(&old, &token, done.clone());
        assert_eq!(checks.of(&old), done);
        assert_eq!(checks.of(&new), AiCheck::Never);
        // One that was only renamed is the same.
        let renamed = StoredConnection {
            name: "Elsewhere".to_owned().try_into().unwrap(),
            ..old
        };
        assert_eq!(checks.of(&renamed), done);
    }

    #[test]
    fn a_check_that_ends_by_a_panic_leaves_its_place_to_the_next() {
        let checks = Checks::default();
        let connection = connection(1);
        let id = connection.id;
        let (number, _token) = checks.begin(id).unwrap();
        assert!(checks.begin(id).is_none());
        assert_eq!(checks.of(&connection), AiCheck::Running);
        let broken = catch_unwind(AssertUnwindSafe(|| {
            let _place = Place {
                checks: &checks,
                id,
                number,
            };
            panic!("a check that breaks");
        }));
        assert!(broken.is_err());
        assert_eq!(checks.of(&connection), AiCheck::Never);

        // The place of a newer check is not the older one's to give away, and what came of one stays.
        let (old, _token) = checks.begin(id).unwrap();
        checks.forget(id);
        let (new, token) = checks.begin(id).unwrap();
        let place = |number| Place {
            checks: &checks,
            id,
            number,
        };
        drop(place(old));
        assert_eq!(checks.of(&connection), AiCheck::Running);
        checks.end(&connection, &token, AiCheck::Never);
        drop(place(new));
        assert!(matches!(checks.slots().get(&id), Some(Slot::Done(_))));
    }

    #[test]
    fn the_words_of_a_provider_are_shown_with_what_cannot_be_seen_in_them() {
        let broken = Broken {
            trouble: Trouble::Refused,
            said: Some("no \u{202e}yek".to_owned()),
            wait: None,
        };
        let said = failure(broken).said.unwrap();
        assert_eq!(said.as_str(), "no ‹U+202E›yek");
    }
}
