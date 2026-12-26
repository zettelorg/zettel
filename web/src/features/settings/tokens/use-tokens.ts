import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { ApiTokenId, NewApiToken } from "@/api/types";
import { useWorkspace } from "@/app/session";

import { refusals, refusalsAbout, shownHere } from "../shared/refusals";
import type { Secret } from "../shared/secret";
import { settle } from "../shared/settle";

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
export const scopeRefusals = refusalsAbout<string>(
  [
    "forbidden",
    (workspace) =>
      `Your role in ${workspace} does not allow a token that may do this. Choose a narrower one.`,
  ],
  [
    "not_found",
    () =>
      "The space this token was to be for is gone, or you can no longer open it. Choose another place.",
  ],
);

/** Makes a token. Its secret is handed to `show`; the mutation itself keeps nothing of it. */
export function useCreateToken(show: (secret: Secret) => void) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: async (token: NewApiToken) => {
      const created = await request("POST /api/workspaces/{workspace_id}/tokens", {
        path: { workspace_id: id },
        body: token,
      });
      show({ kind: "api_token", value: created.secret, expiresAt: created.token.expires_at });
    },
    onSettled: (_nothing, error) => settle(client, error, keys.tokens(id)),
    meta: shownHere,
  });
}

export const revokeRefusals = refusals(["not_found", "This token is gone already."]);

/** Ends a token. The row goes when the server says so, not before. */
export function useRevokeToken() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: (token: ApiTokenId) =>
      request("DELETE /api/workspaces/{workspace_id}/tokens/{token_id}", {
        path: { workspace_id: id, token_id: token },
      }),
    onSettled: (_nothing, error) => settle(client, error, keys.tokens(id)),
    meta: shownHere,
  });
}
