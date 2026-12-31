//! What many cases send.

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

/// For a list that has the newest first: everything, up to what every list gives at once.
pub(super) fn after_the_newest(_: &World) -> String {
    "?after=ffffffff-ffff-7fff-bfff-ffffffffffff&limit=20".to_owned()
}

/// The same for one that has the oldest first.
pub(super) fn after_the_start(_: &World) -> String {
    "?after=00000000-0000-7000-8000-000000000000&limit=20".to_owned()
}

/// The same for one that goes by the time at which something happened: after a moment in the year 2100.
pub(super) fn after_the_latest(_: &World) -> String {
    "?after=4102444800000000_00000000-0000-7000-8000-000000000000&limit=20".to_owned()
}

pub(super) fn no_body(_: &World) -> Value {
    Value::Null
}

pub(super) fn id_of(actor: &Actor) -> String {
    actor.id.0.to_string()
}
