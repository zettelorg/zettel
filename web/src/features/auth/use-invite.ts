import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";
import { useState, type SubmitEvent } from "react";

import { parseText } from "@/api/boundary";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { ApiErrorCode, InviteeAccount, InviteToken, WorkspaceSummary } from "@/api/types";
import { addWorkspace, completeSignIn, useSession } from "@/app/session";

import { accountProblem, readAccount } from "./AccountFields";
import { linkToken } from "./fragment-token";
import { useFormRequest } from "./use-form-request";

/** The token of an invite link, which an admin of a workspace makes for somebody. */
export const inviteLink = linkToken("/invite", (raw) => parseText("InviteToken", raw));

/**
 * What the invite is for, and who the server takes the person at this browser for. `serial` stands
 * for the token in the key, where a secret must not be, next to who is signed in.
 */
export function useInvitePreview(token: InviteToken, serial: number) {
  const session = useSession();
  // What the invite offers depends on who asks, so it is asked again for another person.
  const person = session.state === "authenticated" ? session.me.user_id : null;
  return useQuery({
    queryKey: [...keys.invitePreview, serial, person],
    queryFn: ({ signal }) => request("POST /api/auth/invites/preview", { body: { token } }, signal),
    staleTime: Infinity,
    gcTime: 0,
    // The page says whatever happens, in place of the invite.
    meta: { handles: "all" },
  });
}

const inputs = {
  "account.with.display_name": "display_name",
  "account.with.email": "email",
  "account.with.password": "password",
} as const;

const own = {
  email_taken: "An account with this address exists already. Sign in with it, then join.",
  conflict: "You are a member of this workspace already.",
};

/**
 * The new account has a session, by the cookie of the answer. `false` when this browser cannot
 * be told so: the account exists all the same, and the page then says how to get in.
 */
async function signInNewAccount(): Promise<boolean> {
  try {
    const session = await request("GET /api/session", {});
    if (session.state !== "authenticated") return false;
    await completeSignIn(session.me);
    return true;
  } catch {
    return false;
  }
}

/** Joins the workspace of an invite, as a new account or as the one that is signed in. */
export function useAcceptInvite(token: InviteToken) {
  const router = useRouter();
  const client = useQueryClient();
  /** Joined with a new account that could not be signed in here. */
  const [stranded, setStranded] = useState<WorkspaceSummary | null>(null);

  const form = useFormRequest({
    inputs,
    about: { email_taken: "email" },
    own,
    send: (account: InviteeAccount) =>
      request("POST /api/auth/invites/accept", { body: { token, account } }),
    done: async (workspace, account) => {
      if (account.kind === "current") addWorkspace(workspace);
      else if (!(await signInNewAccount())) {
        setStranded(workspace);
        return;
      }
      await router.navigate({ to: "/w/$slug", params: { slug: workspace.slug } });
      inviteLink.forget();
    },
    failed: (code: ApiErrorCode | null) => {
      // A member already: the invite is asked about again, and then says so itself.
      if (code === "conflict") void client.invalidateQueries({ queryKey: keys.invitePreview });
    },
  });

  return {
    ...form,
    stranded,
    joinAsCurrent: () => form.send({ kind: "current" }),
    joinAsNew: (event: SubmitEvent<HTMLFormElement>) => {
      event.preventDefault();
      const account = readAccount(new FormData(event.currentTarget));
      const problem = accountProblem(account);
      if (problem === null) form.send({ kind: "new", with: account });
      else form.refuse(problem);
    },
  };
}

export type AcceptInvite = ReturnType<typeof useAcceptInvite>;
