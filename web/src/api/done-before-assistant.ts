import { never, nothing, type Again, type Change } from "./done-before-kinds";
import type { Ask } from "./found-again";
import { itemsOf } from "./list";
import type { AiConnectionId, AiConversationId, Made, WorkspaceId } from "./types";

/**
 * Where the answer of a change to the assistant or to a conversation with it is once more. A part
 * of `done-before.ts`, which says what that is for.
 */

/** The changes of this table, with those to the model that reads the pages for search. What a space gives the assistant is a change to the space. */
type Here = Extract<Change, `${string}/assistant/${string}` | `${string}/admin/meaning${string}`>;

const idOf = {
  connection: (made: Made | null) =>
    made?.kind === "ai_connection" ? made.connection_id : undefined,
  conversation: (made: Made | null) =>
    made?.kind === "ai_conversation" ? made.conversation_id : undefined,
};

async function connection(ask: Ask, connection_id: AiConnectionId | undefined) {
  const { connections } = await ask("GET /api/admin/assistant", {});
  return connections.find(({ id }) => id === connection_id);
}

/** A conversation with the assistant, in the list of the caller's own. */
async function conversation(
  ask: Ask,
  workspace_id: WorkspaceId,
  conversation_id: AiConversationId | undefined,
) {
  const all = await itemsOf(
    ask("GET /api/workspaces/{workspace_id}/assistant/conversations", {
      path: { workspace_id },
    }),
  );
  return all.find(({ id }) => id === conversation_id);
}

export const assistant: { [Route in Here]: Again<Route> } = {
  "DELETE /api/admin/assistant/connections/{connection_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/assistant/agreement": nothing,
  "DELETE /api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}": nothing,
  "PATCH /api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}": ({
    ask,
    input: { path },
  }) => conversation(ask, path.workspace_id, path.conversation_id),
  "POST /api/admin/assistant/connections": ({ ask, made }) =>
    connection(ask, idOf.connection(made)),
  "POST /api/admin/assistant/connections/{connection_id}/check": never,
  "POST /api/admin/meaning/trial": never,
  "POST /api/workspaces/{workspace_id}/assistant/conversations": ({ ask, input, made }) =>
    conversation(ask, input.path.workspace_id, idOf.conversation(made)),
  // It is the last question of the conversation: another one could not be asked before that has ended.
  "POST /api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}/turns": async ({
    ask,
    input: { path },
  }) => {
    const talk = await ask(
      "GET /api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}",
      { path, query: { after: null, limit: 1 } },
    );
    const last = talk.items[0];
    return (
      last &&
      ask(
        "GET /api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}/turns/{turn_id}",
        { path: { ...path, turn_id: last.id }, query: { seen: null } },
      )
    );
  },
  "POST /api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}/turns/{turn_id}/stop":
    nothing,
  "PUT /api/admin/meaning": ({ ask }) => ask("GET /api/admin/meaning", {}),
  "PUT /api/admin/assistant/connections/{connection_id}": ({ ask, input }) =>
    connection(ask, input.path.connection_id),
  "PUT /api/workspaces/{workspace_id}/assistant/agreement": nothing,
  "PUT /api/workspaces/{workspace_id}/assistant/settings": nothing,
};
