import type { AiCheck, AiConnection, AiModel, AiOverview, AiSettings } from "@/api/types";
import { testId } from "@/test/ids";

/** Nothing of this is anybody's: the address is one of those that are kept for examples. */
export const cloud = { origin: "https://api.example.org", place: "outside" } as const;
export const home = { origin: "http://192.168.1.20:11434", place: "own_network" } as const;

export function aModel(name: string, changes: Partial<AiModel> = {}): AiModel {
  return { name, tools: "unknown", context_tokens: null, ...changes };
}

export function aConnection(changes: Partial<AiConnection> = {}): AiConnection {
  return {
    id: testId("AiConnectionId", 1),
    name: "Paid",
    provider: "compatible",
    address: "https://api.example.org/v1",
    destination: cloud,
    key: { state: "set", last_four: "6789" },
    models: [aModel("large", { tools: "yes", context_tokens: 200_000 })],
    reach: { to: "made_by_admins" },
    person_daily_tokens: 300_000,
    workspace_daily_tokens: 3_000_000,
    check: { state: "never" },
    ...changes,
  };
}

export const family = {
  id: testId("WorkspaceId", 1),
  name: "Family",
  maker: "server_admin",
} as const;
export const work = { id: testId("WorkspaceId", 2), name: "Work", maker: "somebody_else" } as const;

export function anOverview(changes: Partial<AiOverview> = {}): AiOverview {
  return {
    secret_key: "set",
    connections: [aConnection()],
    workspaces: [family, work],
    ...changes,
  };
}

export const running: AiCheck = { state: "running" };

export function theSettings(changes: Partial<AiSettings> = {}): AiSettings {
  return {
    choice: null,
    offers: [
      {
        connection_id: testId("AiConnectionId", 1),
        name: "Paid",
        destination: cloud,
        models: [aModel("large", { tools: "yes" }), aModel("small", { tools: "no" })],
        person_daily_tokens: 300_000,
        workspace_daily_tokens: 3_000_000,
      },
    ],
    ...changes,
  };
}
