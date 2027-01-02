//! What a writer changes about the assistant: their own space, their own agreement and their own conversations,
//! and what the workspace or the server uses, if that is theirs to say.

use std::collections::BTreeMap;

use anyhow::anyhow;
use proptest::prelude::Rng;
use serde_json::{Value, json};
use zettel_api::{
    AiConnection, AiConnectionId, AiConversation, AiConversationId, AiConversationTurns,
    AiRevision, AiTurnNow, AiTurnState, Space, SpaceAssistant, SpaceId,
};
use zettel_e2e::{CallError, Member, Person};
use zettel_test_support::fixtures::AssistantWorld;

/// The writer's own name for a connection, as for a page.
type Key = u32;

/// What the workspace of a writer may choose between. The first is what it uses at the beginning.
pub(super) const MODELS: [&str; 2] = [AssistantWorld::MODEL, "made-up-small"];

/// One change about the assistant. Each is possible with the notes that it was made for.
#[derive(Debug, Clone, Copy)]
pub(super) enum AiChange {
    /// Their space, to the assistant.
    Open,
    Close,
    /// That their text goes where the workspace sends it.
    Agree,
    Withdraw,
    /// The other model, for the whole workspace.
    Choose,
    /// A connection of the server to a provider.
    Connect,
    /// Another name and other models for it.
    Reconnect(Key),
    Disconnect(Key),
    /// A conversation with the assistant, in which nothing is asked yet.
    Talk,
    /// A question in it. Nobody answers where the provider should be, so it ends at once, and is there.
    Ask(Key),
    /// Another title for it.
    Retitle(Key),
    Forget(Key),
}

/// What is new with a change about the assistant, by the id that the answer says.
#[derive(Debug, Clone, Copy)]
pub(super) enum New {
    Connection(AiConnectionId),
    Conversation(AiConversationId),
}

impl AiChange {
    /// Whether it changes what the server has, which only an admin of the server may.
    pub(super) fn is_of_the_server(self) -> bool {
        match self {
            Self::Connect | Self::Reconnect(_) | Self::Disconnect(_) => true,
            Self::Open | Self::Close | Self::Agree | Self::Withdraw | Self::Choose => false,
            // A conversation is its person's, in their workspace.
            Self::Talk | Self::Ask(_) | Self::Retitle(_) | Self::Forget(_) => false,
        }
    }
}

/// What the owner of a workspace has chosen for it. Nobody else there chooses.
#[derive(Debug, Clone, Copy)]
struct Choice {
    connection: AiConnectionId,
    /// Which of [`MODELS`].
    model: usize,
    /// Each time is a line in the log.
    times: u32,
}

#[derive(Debug, Clone)]
struct Connected {
    /// `None` for one whose id was in an answer that never came. Nobody changes it.
    id: Option<AiConnectionId>,
    name: String,
    models: usize,
}

#[derive(Debug, Clone)]
struct Talked {
    /// `None` for one whose id was in an answer that never came. Nobody changes it.
    id: Option<AiConversationId>,
    title: String,
    questions: u32,
}

/// What one writer has made of the assistant.
#[derive(Debug, Clone, Default)]
pub(super) struct Notes {
    is_open: bool,
    /// How often the space was opened or closed: each time is a line in the log.
    turns: u32,
    has_agreed: bool,
    choice: Option<Choice>,
    /// Whether they are the admin of the server as well, who alone connects it to a provider.
    connects: bool,
    connections: BTreeMap<Key, Connected>,
    talks: BTreeMap<Key, Talked>,
}

impl Notes {
    /// Of the owner of a workspace that uses `connection`. They have agreed already.
    pub(super) fn of_the_owner(connection: AiConnectionId) -> Self {
        Self {
            has_agreed: true,
            choice: Some(Choice {
                connection,
                model: 0,
                times: 0,
            }),
            ..Self::default()
        }
    }

    /// Of somebody who is the admin of the server as well.
    pub(super) fn of_an_admin_of_the_server() -> Self {
        Self {
            connects: true,
            ..Self::default()
        }
    }

    /// Whether the choice of the workspace is in [`Notes::picture`].
    pub(super) fn chooses(&self) -> bool {
        self.choice.is_some()
    }

    /// A change of this kind, if there is something to do it with. Whoever has no say in what a kind is about
    /// changes something of their own instead, so that every kind is possible for everybody.
    pub(super) fn think_of(&self, kind: u32, dice: &mut impl Rng) -> Option<AiChange> {
        let space = if self.is_open {
            AiChange::Close
        } else {
            AiChange::Open
        };
        let agreement = if self.has_agreed {
            AiChange::Withdraw
        } else {
            AiChange::Agree
        };
        let known = self.connections.iter().filter(|(_, it)| it.id.is_some());
        let known: Vec<Key> = known.map(|(key, _)| *key).collect();
        let talks = self.talks.iter().filter(|(_, it)| it.id.is_some());
        let talks: Vec<Key> = talks.map(|(key, _)| *key).collect();
        let at = usize::try_from(dice.next_u32()).unwrap();
        let one = |of: &[Key]| of.get(at.checked_rem(of.len())?).copied();
        Some(match kind {
            0 => space,
            1 => agreement,
            2 if self.chooses() => AiChange::Choose,
            2 => space,
            6 => AiChange::Talk,
            7 => AiChange::Retitle(one(&talks)?),
            8 => AiChange::Forget(one(&talks)?),
            _ if !self.connects => agreement,
            3 => AiChange::Connect,
            4 => AiChange::Reconnect(one(&known)?),
            _ => AiChange::Disconnect(one(&known)?),
        })
    }

    /// A question in one of their conversations, if they have agreed to ask anything.
    pub(super) fn ask(&self, dice: &mut impl Rng) -> Option<AiChange> {
        let talks = self.talks.iter().filter(|(_, it)| it.id.is_some());
        let talks: Vec<Key> = talks.map(|(key, _)| *key).collect();
        let at = usize::try_from(dice.next_u32()).unwrap();
        let talk = talks.get(at.checked_rem(talks.len())?)?;
        self.has_agreed.then_some(AiChange::Ask(*talk))
    }

    /// The notes after a change. `key` and `name` are for a connection or a conversation that is new or gets
    /// another name, and `made` is its id, if the answer says so.
    pub(super) fn change(&mut self, change: AiChange, key: Key, name: String, made: Option<New>) {
        let (connection, conversation) = match made {
            Some(New::Connection(id)) => (Some(id), None),
            Some(New::Conversation(id)) => (None, Some(id)),
            None => (None, None),
        };
        match change {
            AiChange::Open | AiChange::Close => {
                self.is_open = matches!(change, AiChange::Open);
                self.turns += 1;
            }
            AiChange::Agree => self.has_agreed = true,
            AiChange::Withdraw => self.has_agreed = false,
            AiChange::Choose => {
                if let Some(choice) = &mut self.choice {
                    choice.model = other(choice.model);
                    choice.times += 1;
                }
            }
            AiChange::Connect => {
                let models = 1;
                let new = Connected {
                    id: connection,
                    name,
                    models,
                };
                self.connections.insert(key, new);
            }
            AiChange::Reconnect(connection) => {
                self.connections.entry(connection).and_modify(|it| {
                    it.name = name;
                    it.models = other_number(it.models);
                });
            }
            AiChange::Disconnect(connection) => {
                self.connections.remove(&connection);
            }
            AiChange::Talk => {
                let id = conversation;
                let questions = 0;
                self.talks.insert(
                    key,
                    Talked {
                        id,
                        title: name,
                        questions,
                    },
                );
            }
            AiChange::Ask(talk) => {
                self.talks.entry(talk).and_modify(|it| it.questions += 1);
            }
            AiChange::Retitle(talk) => {
                self.talks.entry(talk).and_modify(|it| it.title = name);
            }
            AiChange::Forget(talk) => {
                self.talks.remove(&talk);
            }
        }
    }

    /// The same lines that [`PICTURE`] makes of the database.
    pub(super) fn picture(&self) -> Vec<String> {
        let state = if self.is_open { "open" } else { "closed" };
        let space = format!("space {state} after {} turns", self.turns);
        let agreed = self.has_agreed.then(|| "agreed".to_owned());
        let choice = self.choice.map(|choice| {
            let (model, times) = (MODELS[choice.model], choice.times);
            format!("model {model} after {times} choices")
        });
        let connections = self.connections.values().map(|it| {
            let (name, models) = (&it.name, it.models);
            format!("connection {name} with {models} models for 1 workspaces")
        });
        let talks = self.talks.values();
        let talks =
            talks.map(|it| format!("conversation {} with {} questions", it.title, it.questions));
        let lines = [Some(space), agreed, choice].into_iter().flatten();
        lines.chain(connections).chain(talks).collect()
    }
}

/// The other one of [`MODELS`].
fn other(model: usize) -> usize {
    1 - model
}

/// One model, or two.
fn other_number(models: usize) -> usize {
    3 - models
}

/// Who makes the change, and where.
pub(super) struct Hands<'a> {
    pub(super) member: &'a Member,
    /// The same person as the admin of the server, if they are that.
    pub(super) root: Option<&'a Person>,
    pub(super) space: SpaceId,
}

/// One question of a person is answered at a time. The last one ends by itself, or has ended with its server, or is stopped
/// here if the answer to its `COMMIT` was lost.
async fn until_nothing_runs(notes: &Notes, member: &Member) -> Result<(), CallError> {
    for talk in notes.talks.values().filter_map(|it| it.id) {
        loop {
            let read = member.call("get_assistant_conversation", &[&talk]);
            let read: AiConversationTurns = read.get().await?;
            let last = read.items.first();
            let Some(running) = last.filter(|it| it.state == AiTurnState::Running) else {
                break;
            };
            // It answers when there is something new.
            let next = member.call("get_assistant_turn", &[&talk, &running.id]);
            let next: AiTurnNow = next.query("seen", "1").get().await?;
            if next.turn.state == AiTurnState::Running && next.revision == AiRevision::MIN {
                // Nobody answers it: it is stored, and the server never heard that it is. Its person stops it.
                let stop = member.call("cancel_assistant_turn", &[&talk, &running.id]);
                stop.done().await?;
            }
        }
    }
    Ok(())
}

/// Asks the server for a change to a conversation of the writer, and says which one is new with it.
async fn send_talk(
    notes: &Notes,
    change: AiChange,
    member: &Member,
    title: &str,
) -> Result<Option<New>, CallError> {
    let id = |talk: Key| {
        let id = notes.talks.get(&talk).and_then(|it| it.id);
        id.ok_or_else(|| anyhow!("{change:?} of a conversation that nobody knows"))
    };
    let title = json!({ "title": title });
    match change {
        AiChange::Ask(talk) => {
            let talk = id(talk)?;
            until_nothing_runs(notes, member).await?;
            let ask = member.call("start_assistant_turn", &[&talk]);
            let ask = ask.body(&json!({ "question": "Is it there?" }));
            ask.get::<AiTurnNow>().await?;
            Ok(None)
        }
        AiChange::Retitle(talk) => {
            let rename = member.call("rename_assistant_conversation", &[&id(talk)?]);
            rename.body(&title).get::<AiConversation>().await?;
            Ok(None)
        }
        AiChange::Forget(talk) => {
            let delete = member.call("delete_assistant_conversation", &[&id(talk)?]);
            delete.done().await?;
            Ok(None)
        }
        AiChange::Talk
        | AiChange::Open
        | AiChange::Close
        | AiChange::Agree
        | AiChange::Withdraw
        | AiChange::Choose
        | AiChange::Connect
        | AiChange::Reconnect(_)
        | AiChange::Disconnect(_) => {
            let begin = member.call("create_assistant_conversation", &[]);
            let made: AiConversation = begin.body(&title).get().await?;
            Ok(Some(New::Conversation(made.id)))
        }
    }
}

/// Asks the server for a change, and says what is new with it. `name` is for a connection or a conversation.
pub(super) async fn send(
    notes: &Notes,
    change: AiChange,
    hands: &Hands<'_>,
    name: &str,
) -> Result<Option<New>, CallError> {
    let member = hands.member;
    let root = || {
        hands
            .root
            .ok_or_else(|| anyhow!("{change:?} is for the admin of the server"))
    };
    let id = |connection: Key| {
        let id = notes.connections.get(&connection).and_then(|it| it.id);
        id.ok_or_else(|| anyhow!("{change:?} of a connection that nobody knows"))
    };
    match change {
        AiChange::Open | AiChange::Close => {
            let assistant = if matches!(change, AiChange::Open) {
                SpaceAssistant::Open
            } else {
                SpaceAssistant::Closed
            };
            let turn = member.call("set_space_assistant", &[&hands.space]);
            let turn = turn.body(&json!({ "assistant": assistant }));
            turn.get::<Space>().await?;
        }
        AiChange::Agree => {
            let shown = json!({ "origin": AssistantWorld::ORIGIN });
            let agree = member.call("confirm_assistant", &[]).body(&shown);
            agree.done().await?;
        }
        AiChange::Withdraw => {
            let withdraw = member.call("drop_assistant_agreement", &[]);
            withdraw.done().await?;
        }
        AiChange::Choose => {
            let now = notes.choice.ok_or_else(|| anyhow!("nothing to choose"))?;
            let (connection, model) = (now.connection, MODELS[other(now.model)]);
            let choice = json!({ "choice": { "connection_id": connection, "model": model } });
            let choose = member.call("set_assistant_settings", &[]).body(&choice);
            choose.done().await?;
        }
        AiChange::Connect => {
            let wanted = wanted(member, name, 1);
            let add = root()?.call("add_assistant_connection", &[]).body(&wanted);
            let added: AiConnection = add.get().await?;
            return Ok(Some(New::Connection(added.id)));
        }
        AiChange::Reconnect(connection) => {
            let models = notes.connections.get(&connection).map_or(1, |it| it.models);
            let wanted = wanted(member, name, other_number(models));
            let change = root()?.call("change_assistant_connection", &[&id(connection)?]);
            change.body(&wanted).get::<AiConnection>().await?;
        }
        AiChange::Disconnect(connection) => {
            let delete = root()?.call("delete_assistant_connection", &[&id(connection)?]);
            delete.done().await?;
        }
        AiChange::Talk | AiChange::Ask(_) | AiChange::Retitle(_) | AiChange::Forget(_) => {
            return send_talk(notes, change, member, name).await;
        }
    }
    Ok(None)
}

/// A connection without a key, to where nobody is, for the workspace of the writer by its name.
fn wanted(member: &Member, name: &str, models: usize) -> Value {
    json!({
        "name": name,
        "provider": "compatible",
        "address": format!("{}/v1", AssistantWorld::ORIGIN),
        "key": { "change": "none" },
        "models": &["one", "two"][..models],
        "reach": { "to": "chosen", "workspace_ids": [member.workspace()] },
        "person_daily_tokens": 300_000,
        "workspace_daily_tokens": 3_000_000,
    })
}

/// Of the space `$1` and its workspace, of the person `$3` in it, and of the connections and their conversations whose
/// names begin with `$2`: one line for each thing that is stored about the assistant. The choice of the workspace only
/// if `$4` is true.
pub(super) const PICTURE: &str = "
    SELECT 'space ' || s.assistant || ' after ' || (
           SELECT count(*) FROM audit_log a WHERE a.subject_id = s.id
              AND a.action IN ('space_opened_to_assistant', 'space_closed_to_assistant')) || ' turns'
      FROM spaces s WHERE s.id = $1::uuid
    UNION ALL
    SELECT 'agreed' FROM ai_agreements g JOIN spaces s ON s.workspace_id = g.workspace_id
     WHERE s.id = $1::uuid AND g.user_id = $3::uuid
    UNION ALL
    SELECT 'model ' || w.model || ' after ' || (
           SELECT count(*) FROM audit_log a WHERE a.workspace_id = w.workspace_id
              AND a.action = 'assistant_switched_on' AND a.actor_id = $3::uuid) || ' choices'
      FROM ai_workspaces w JOIN spaces s ON s.workspace_id = w.workspace_id
     WHERE s.id = $1::uuid AND $4::boolean
    UNION ALL
    SELECT 'connection ' || c.name || ' with '
        || (SELECT count(*) FROM ai_models m WHERE m.connection_id = c.id) || ' models for '
        || (SELECT count(*) FROM ai_connection_workspaces w WHERE w.connection_id = c.id) || ' workspaces'
      FROM ai_connections c WHERE starts_with(c.name, $2 || '-')
    UNION ALL
    SELECT 'conversation ' || t.title || ' with '
        || (SELECT count(*) FROM ai_turns q WHERE q.conversation_id = t.id) || ' questions'
      FROM ai_conversations t
     WHERE t.user_id = $3::uuid AND starts_with(t.title, $2 || '-')";
