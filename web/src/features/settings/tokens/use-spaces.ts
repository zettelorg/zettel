import { useQueries, useQuery } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import { spacesQuery } from "@/api/spaces";
import type { Audience, Space } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { spaceLabel } from "@/features/tree";

/** The spaces the person can open, for the names of the tokens' places and for choosing one. */
export function useSpaces() {
  return useQuery(spacesQuery(useWorkspace().id));
}

/** "read by 5 people, 1 of them a guest": the people a program would be writing for. */
export function readBy({ readers, guests }: Pick<Audience, "readers" | "guests">): string {
  if (readers <= 1) return "read by you alone";
  const some = guests === 1 ? ", 1 of them a guest" : `, ${guests} of them guests`;
  return `read by ${readers} people${guests === 0 ? "" : some}`;
}

/** A space to choose for a token, with who reads it once that is known. */
export interface SpaceChoice {
  space: Space;
  /** As it is called everywhere: the person's own private space is "Private". */
  name: string;
  /** `null` until the server has said, and when it does not say. */
  readers: string | null;
}

/**
 * What is known of the person's spaces. While they are on their way, and when they could not be
 * loaded, there is no list: an empty one would say "you have no spaces", and leave the whole
 * workspace as the only place for a token.
 */
export type SpaceChoices =
  | { status: "loading" }
  | { status: "failed"; error: Error; retry: () => void; retrying: boolean }
  | { status: "ready"; spaces: readonly SpaceChoice[] };

/** The spaces, or `undefined` as long as they are not known, whatever the reason. */
export function knownSpaces(choices: SpaceChoices): readonly SpaceChoice[] | undefined {
  return choices.status === "ready" ? choices.spaces : undefined;
}

/**
 * The person's spaces, each with how many people read it, so that a space is chosen knowing who
 * reads what a program writes there. The numbers are asked for together, and only while `wanted`:
 * the list of tokens needs the names alone.
 */
export function useSpaceChoices(wanted: boolean): SpaceChoices {
  const { id } = useWorkspace();
  const me = useMe().user_id;
  const asked = useSpaces();
  const spaces = asked.data ?? [];
  const audiences = useQueries({
    queries: spaces.map((space) => ({
      queryKey: keys.spaceAudience(id, space.id),
      queryFn: ({ signal }: { signal: AbortSignal }) =>
        request(
          "GET /api/workspaces/{workspace_id}/spaces/{space_id}/audience",
          { path: { workspace_id: id, space_id: space.id } },
          signal,
        ),
      enabled: wanted,
      staleTime: 30_000,
      // A number that is missing is left out of the choice, which says nothing wrong.
      meta: { handles: "all" } as const,
    })),
  });
  if (asked.data === undefined) {
    if (asked.error === null) return { status: "loading" };
    const retry = () => void asked.refetch();
    return { status: "failed", error: asked.error, retry, retrying: asked.isRefetching };
  }
  return {
    status: "ready",
    spaces: spaces.map((space, index) => {
      const audience = audiences[index]?.data;
      return {
        space,
        name: spaceLabel(space, me),
        readers: audience === undefined ? null : readBy(audience),
      };
    }),
  };
}
