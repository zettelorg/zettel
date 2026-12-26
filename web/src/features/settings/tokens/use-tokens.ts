import { useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { ApiToken, NewApiToken } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { tokenId, useRemake } from "@/features/changes";

import { useChange } from "../shared/change";
import { refusals, refusalsAbout } from "../shared/refusals";
import type { Secret } from "../shared/secret";
import { settle } from "../shared/settle";
import { useWhileHere } from "../shared/viewer";

/** The viewer's own tokens for this workspace. Nobody sees another person's. */
export function useTokens() {
  const { id } = useWorkspace();
  return useQuery({
    queryKey: keys.tokens(id),
    queryFn: ({ signal }) =>
      request("GET /api/workspaces/{workspace_id}/tokens", { path: { workspace_id: id } }, signal),
  });
}

/** About the workspace, by name. */
export const scopeRefusals = refusalsAbout<string>([
  "forbidden",
  (workspace) =>
    `Your role in ${workspace} does not allow a token that may do this. Choose a narrower one.`,
]);

/** Makes a token. Its secret is handed to `show`; the mutation itself keeps nothing of it. */
export function useCreateToken(show: (secret: Secret) => void) {
  const { id, name: workspace } = useWorkspace();
  const client = useQueryClient();
  const whileHere = useWhileHere();
  const remake = useRemake({
    idOf: tokenId,
    takeBack: (token_id) =>
      request("DELETE /api/workspaces/{workspace_id}/tokens/{token_id}", {
        path: { workspace_id: id, token_id },
      }),
  });
  const change = useChange({
    send: async (token: NewApiToken) => {
      const created = await remake.instead(() =>
        request("POST /api/workspaces/{workspace_id}/tokens", {
          path: { workspace_id: id },
          body: token,
        }),
      );
      show({ kind: "api_token", value: created.secret, expiresAt: created.token.expires_at });
    },
    notDone: ({ name }) => `The token “${name}” was not made.`,
    known: () => whileHere(scopeRefusals.about(workspace)),
    settled: (_nothing, error) => settle(client, error, keys.tokens(id)),
  });
  return { ...change, remakes: remake.needed };
}

export const revokeRefusals = refusals(["not_found", "This token is gone already."]);

/** Ends a token. The row goes when the server says so, not before. */
export function useRevokeToken() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  const whileHere = useWhileHere();
  return useChange({
    send: (token: ApiToken) =>
      request("DELETE /api/workspaces/{workspace_id}/tokens/{token_id}", {
        path: { workspace_id: id, token_id: token.id },
      }),
    notDone: (token) => `“${token.name}” was not revoked.`,
    known: () => whileHere(revokeRefusals),
    settled: (_nothing, error) => settle(client, error, keys.tokens(id)),
  });
}
