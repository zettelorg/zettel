import { queryOptions, useSuspenseQuery } from "@tanstack/react-query";
import { notFound, useParams } from "@tanstack/react-router";

import { keys } from "@/api/keys";
import type { Me, SessionState, WorkspaceSummary } from "@/api/pending";
import { request } from "@/api/request";
import { leaveFor } from "@/lib/leave";

import { eraseLocalData, eraseSavedData } from "./erase";
import { signInPrompt } from "./sign-in-prompt";

export { eraseLocalData };

/**
 * Who is using this browser. The router loads it before the first screen. Invalidate
 * `keys.session` after a change to the person or their workspaces.
 */
export const sessionQuery = queryOptions({
  queryKey: keys.session,
  queryFn: async ({ client, signal }): Promise<SessionState> => {
    const now = await request("GET /api/session", {}, signal);
    const before = client.getQueryData<SessionState>(keys.session);
    if (before?.state !== "authenticated" || now.state === "authenticated") return now;
    // The session ended under an open page. The page stays, with what was typed into it, and the
    // dialog above it asks to sign in again.
    signInPrompt.open();
    return before;
  },
  staleTime: Infinity,
  gcTime: Infinity,
  // Without a session there is no screen, only the error screen, which says it already.
  meta: { handles: "all" },
});

export function useSession(): SessionState {
  return useSuspenseQuery(sessionQuery).data;
}

/** The person who is signed in. For screens that only they can reach. */
export function useMe(): Me {
  const session = useSession();
  if (session.state !== "authenticated") throw new Error("useMe() needs someone signed in");
  return session.me;
}

/**
 * The workspace in the address, for screens below `/w/$slug`. One the person is not a member of
 * shows "not found", the same as one that does not exist.
 */
export function useWorkspace(): WorkspaceSummary {
  const { slug } = useParams({ strict: false });
  const workspace = useMe().workspaces.find((one) => one.slug === slug);
  if (workspace === undefined) throw notFound();
  return workspace;
}

/**
 * Ends the session, erases this browser's copy of the data and loads the login page. When the
 * server cannot be told, the person is still signed in: this throws and the page stays, but
 * nothing remains on disk. Call it through `useMutation`, which then shows the error.
 */
export async function signOut(): Promise<void> {
  try {
    await request("POST /api/auth/logout", {});
  } catch (error) {
    await eraseSavedData();
    throw error;
  }
  await eraseLocalData();
  leaveFor("/login");
}
