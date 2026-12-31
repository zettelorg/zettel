import { useState } from "react";

import { ApiError, DoneBefore, errorCode } from "@/api/errors";
import type { Made } from "@/api/types";

interface RemakeOptions<Id> {
  /** The id of what was made, when it is the kind of thing that this makes. */
  idOf: (made: Made) => Id | null;
  /** Takes it back, so that a secret nobody has seen opens nothing. */
  takeBack: (id: Id) => Promise<unknown>;
}

/**
 * For making something whose secret is shown once. The answer with the secret can get lost on its
 * way although the thing was made: the server says so when the browser asks again by itself, and
 * says which one it is. Nobody has seen that secret and nobody will, so the next attempt takes
 * the thing back before it makes another.
 *
 * Only while that is certain. A `DoneBefore` with nothing but `news` is of a request that was made
 * before and may have been for another wish: what it made can have been found in its list by now,
 * got a new link, and be in use. That is never taken back.
 *
 *     send: (token) => remake.instead(() => request("POST …/tokens", …))
 */
export function useRemake<Id>({ idOf, takeBack }: RemakeOptions<Id>) {
  const [unseen, setUnseen] = useState<Id | null>(null);
  return {
    /** Whether the next attempt takes something back first. */
    needed: unseen !== null,
    /**
     * The person has left the form that said so. From then on they can find the thing in its list and
     * put it to use, so it is theirs to end there, and no later attempt takes it back.
     */
    letBe: () => setUnseen(null),
    instead: async <Answer>(make: () => Promise<Answer>): Promise<Answer> => {
      if (unseen !== null) {
        await takeBack(unseen).catch((error: unknown) => {
          // Somebody has taken it back meanwhile.
          if (errorCode(error) !== "not_found") throw error;
        });
        setUnseen(null);
      }
      try {
        return await make();
      } catch (error) {
        const made = unseenIn(error);
        if (made !== null) setUnseen(idOf(made));
        throw error;
      }
    },
  };
}

/** What was made by this attempt, and whose secret nobody can have seen. */
function unseenIn(error: unknown): Made | null {
  if (!(error instanceof ApiError)) return null;
  if (error instanceof DoneBefore && error.lost === "news") return null;
  return error.body?.made ?? null;
}

/** For what makes an invite. */
export const inviteId = (made: Made) => (made.kind === "invite" ? made.invite_id : null);

/** For what makes an API token. */
export const tokenId = (made: Made) => (made.kind === "token" ? made.token_id : null);

/** For what makes a public link. */
export const publicLinkId = (made: Made) =>
  made.kind === "public_link" ? made.public_link_id : null;
