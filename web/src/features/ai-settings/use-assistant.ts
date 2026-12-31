import { useQuery, useQueryClient } from "@tanstack/react-query";

import { assistantSettingsKeys } from "@/api/assistant-settings-keys";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import { spacesQuery } from "@/api/spaces";
import type { AiChoice, AiDestination, Space, SpaceAssistant } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { refusals, settle, useChange } from "@/features/settings";

const W = "/api/workspaces/{workspace_id}";

/** What the assistant of the workspace is for the reader, who is no guest. */
export function useStanding() {
  const { id } = useWorkspace();
  return useQuery({
    queryKey: keys.assistant(id),
    queryFn: ({ signal }) => request(`GET ${W}/assistant`, { path: { workspace_id: id } }, signal),
    meta: { handles: "all" },
  });
}

/** What an admin of the workspace may choose from, and what they chose. */
export function useAssistantSettings() {
  const { id } = useWorkspace();
  return useQuery({
    queryKey: assistantSettingsKeys.ofWorkspace(id),
    queryFn: ({ signal }) =>
      request(`GET ${W}/assistant/settings`, { path: { workspace_id: id } }, signal),
    meta: { handles: "all" },
  });
}

export function useSpaces() {
  const { id } = useWorkspace();
  return useQuery(spacesQuery(id));
}

/** Switches the assistant on with a choice, or off with `null`. */
export function useSwitch() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useChange({
    send: (choice: AiChoice | null) =>
      request(`PUT ${W}/assistant/settings`, { path: { workspace_id: id }, body: { choice } }),
    notDone: () => "The assistant was not changed.",
    known: () =>
      refusals([
        "not_found",
        "The admins of this server no longer offer this model. Choose another one.",
      ]),
    settled: (_nothing, error) => settle(client, error, keys.assistant(id)),
  });
}

/** Agrees that the reader's text goes to a destination, or takes that back with `null`. */
export function useAgreement() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useChange({
    send: (destination: AiDestination | null) => {
      const path = { workspace_id: id };
      return destination === null
        ? request(`DELETE ${W}/assistant/agreement`, { path })
        : request(`PUT ${W}/assistant/agreement`, { path, body: { origin: destination.origin } });
    },
    row: () => "agreement",
    notDone: () => "Nothing was changed.",
    known: () =>
      refusals(["conflict", "The text goes to another address by now. Look at it, then decide."]),
    settled: (_nothing, error) => settle(client, error, keys.assistant(id)),
  });
}

export interface Opening {
  space: Space;
  to: SpaceAssistant;
}

/** Opens a space to the assistant, or closes it. The list says so once the server has done it. */
export function useOpenSpace() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useChange({
    send: ({ space, to }: Opening) =>
      request(`PUT ${W}/spaces/{space_id}/assistant`, {
        path: { workspace_id: id, space_id: space.id },
        body: { assistant: to },
      }),
    row: ({ space }) => space.id,
    notDone: ({ space, to }) =>
      `“${space.name}” was not ${to === "open" ? "opened to" : "closed to"} the assistant.`,
    settled: (_space, error) => settle(client, error, keys.spaces(id)),
  });
}
