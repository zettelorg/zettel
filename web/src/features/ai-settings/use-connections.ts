import { useQuery, useQueryClient } from "@tanstack/react-query";

import { assistantSettingsKeys } from "@/api/assistant-settings-keys";
import { request } from "@/api/request";
import type {
  AiConnection,
  AiConnectionId,
  AiConnectionInput,
  AiModelName,
  AiOverview,
} from "@/api/types";
import { refusals, settle, useChange } from "@/features/settings";

/** How often the server is asked what came of a check that is running. */
const POLL_MS = 1000;

const isChecking = (overview: AiOverview | undefined) =>
  overview?.connections.some(({ check }) => check.state === "running") === true;

export function useConnections() {
  return useQuery({
    queryKey: assistantSettingsKeys.ofServer,
    queryFn: ({ signal }) => request("GET /api/admin/assistant", {}, signal),
    refetchInterval: ({ state }) => (isChecking(state.data) ? POLL_MS : false),
    // The page says in its own place that it could not be loaded.
    meta: { handles: "all" },
  });
}

/** What a connection would be saved as, unchanged. Its key stays where it is. */
export function inputOf(connection: AiConnection): AiConnectionInput {
  const { name, provider, address, models, reach } = connection;
  return {
    name,
    provider,
    address,
    key: { change: "keep" },
    models: models.map((model) => model.name),
    reach,
    person_daily_tokens: connection.person_daily_tokens,
    workspace_daily_tokens: connection.workspace_daily_tokens,
  };
}

const saveRefusals = refusals([
  "conflict",
  "The stored key was entered for another address or another kind of provider. Enter the key again.",
]);

export interface Saving {
  /** `null` for a new one. */
  id: AiConnectionId | null;
  input: AiConnectionInput;
}

function send({ id, input }: Saving): Promise<AiConnection> {
  return id === null
    ? request("POST /api/admin/assistant/connections", { body: input })
    : request("PUT /api/admin/assistant/connections/{connection_id}", {
        path: { connection_id: id },
        body: input,
      });
}

/** Adds a connection, or changes one. `done` gets it as the server has it now. */
export function useSaveConnection(done: (connection: AiConnection) => void) {
  const client = useQueryClient();
  return useChange({
    send,
    secret: true,
    notDone: ({ input }: Saving) => `The connection “${input.name}” was not saved.`,
    known: () => saveRefusals,
    done: (connection) => done(connection),
    settled: (_connection, error) => settle(client, error, assistantSettingsKeys.ofServer),
  });
}

export interface Checking {
  connection: AiConnection;
  /** `null` asks only which models there are. */
  model: AiModelName | null;
}

/** Begins a check. The list then says that it is running, and later what came of it. */
export function useCheckConnection() {
  const client = useQueryClient();
  return useChange({
    send: ({ connection, model }: Checking) =>
      request("POST /api/admin/assistant/connections/{connection_id}/check", {
        path: { connection_id: connection.id },
        body: { model },
      }),
    row: ({ connection }) => connection.id,
    notDone: ({ connection }) => `“${connection.name}” was not checked.`,
    known: () => refusals(["conflict", "Its key has to be entered again first."]),
    settled: (_nothing, error) => settle(client, error, assistantSettingsKeys.ofServer),
  });
}

export function useDeleteConnection() {
  const client = useQueryClient();
  return useChange({
    send: ({ id }: AiConnection) =>
      request("DELETE /api/admin/assistant/connections/{connection_id}", {
        path: { connection_id: id },
      }),
    notDone: ({ name }) => `The connection “${name}” was not deleted.`,
    settled: (_nothing, error) => settle(client, error, assistantSettingsKeys.ofServer),
  });
}
