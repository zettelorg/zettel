//! What many cases send, or leave out.

use serde_json::Value;
use zettel_test_support::fixtures::Actor;

use super::world::World;

pub(super) fn no_params(_: &World) -> Vec<(&'static str, String)> {
    Vec::new()
}

/// For a route with nothing in its path but the workspace.
pub(super) fn in_workspace(world: &World) -> Vec<(&'static str, String)> {
    vec![("workspace_id", world.a.id.0.to_string())]
}

pub(super) fn no_query(_: &World) -> String {
    String::new()
}

/// For a list whose parts are asked for with `before`, newest first: everything.
pub(super) fn before_the_end(_: &World) -> String {
    "?before=ffffffff-ffff-7fff-bfff-ffffffffffff".to_owned()
}

/// For a list whose parts are asked for with `after`: everything.
pub(super) fn after_the_start(_: &World) -> String {
    "?after=00000000-0000-7000-8000-000000000000".to_owned()
}

pub(super) fn no_body(_: &World) -> Value {
    Value::Null
}

pub(super) fn id_of(actor: &Actor) -> String {
    actor.id.0.to_string()
}
