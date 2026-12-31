import { useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { itemsOf } from "@/api/list";
import { request } from "@/api/request";
import type { ApiToken, NewApiToken, TokenReach } from "@/api/types";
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
      itemsOf(
        request(
          "GET /api/workspaces/{workspace_id}/tokens",
          { path: { workspace_id: id } },
          signal,
        ),
      ),
  });
}

/** What a new token was to be: in which workspace, by name, and for which place. */
interface Wanted {
  workspace: string;
  reach: TokenReach["kind"];
}

/** What "not found" means for each place: only a space can have gone. */
const placeGone: Record<TokenReach["kind"], string> = {
  space: "This space is gone, or you can no longer open it. Choose another place for the token.",
  workspace:
    "The server did not find this workspace. Close this, and look whether you are still in it.",
};

export const scopeRefusals = refusalsAbout<Wanted>(
  [
    "forbidden",
    ({ workspace }) =>
      `Your role in ${workspace} does not allow a token that may do this. Choose a narrower one.`,
  ],
  ["not_found", ({ reach }) => placeGone[reach]],
);

/** A token that was just made, with the secret that the server says only this once. */
export interface Made {
  token: ApiToken;
  secret: Secret;
}

/** Makes a token. Its secret is handed to `show`; the mutation itself keeps nothing of it. */
export function useCreateToken(show: (made: Made) => void) {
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
    send: async (wanted: NewApiToken) => {
      const created = await remake.instead(() =>
        request("POST /api/workspaces/{workspace_id}/tokens", {
          path: { workspace_id: id },
          body: wanted,
        }),
      );
      const { token } = created;
      show({
        token,
        secret: { kind: "api_token", value: created.secret, expiresAt: token.expires_at },
      });
    },
    notDone: ({ name }) => `The token “${name}” was not made.`,
    unknown: ({ name }) => `We don't know if the token “${name}” was made.`,
    known: ({ reach }) => whileHere(scopeRefusals.about({ workspace, reach: reach.kind })),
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
    unknown: (token) => `We don't know if “${token.name}” was revoked.`,
    known: () => whileHere(revokeRefusals),
    settled: (_nothing, error) => settle(client, error, keys.tokens(id)),
  });
}
