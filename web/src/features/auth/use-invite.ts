import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";
import { useState, type SubmitEvent } from "react";

import { parseText } from "@/api/boundary";
import { invitePreviewQuery } from "@/api/invite-preview";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { ApiErrorCode, InviteeAccount, InviteToken, WorkspaceSummary } from "@/api/types";
import { addWorkspace, completeSignIn, useSession } from "@/app/session";

import { accountProblem, readAccount } from "./AccountFields";
import { linkToken } from "./fragment-token";
import { useFormRequest } from "./use-form-request";
import { useShown } from "./use-shown";

/** The token of an invite link, which an admin of a workspace makes for somebody. */
export const inviteLink = linkToken("/invite", (raw) => parseText("InviteToken", raw));

/**
 * What the invite offers to whoever is signed in. While it is being accepted, and once it is,
 * nothing is asked: the account that joins is signed in on the way, and the server has no answer
 * about a used invite but that it is over. The page keeps what it showed.
 */
export function useInvitePreview(token: InviteToken, serial: number, joining: boolean) {
  const session = useSession();
  const person = session.state === "authenticated" ? session.me.user_id : null;
  return useQuery({
    ...invitePreviewQuery(token, serial, person),
    enabled: !joining,
    placeholderData: keepPreviousData,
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
  const isShown = useShown();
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
      // Somebody who went elsewhere while the server was answering stays there, as a member.
      if (!isShown()) return;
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
