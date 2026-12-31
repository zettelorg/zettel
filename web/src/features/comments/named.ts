import { useInfiniteQuery } from "@tanstack/react-query";
import { useMemo } from "react";

import type { PageId, Person } from "@/api/types";

import { threadsQuery, useWhere } from "./queries";

const NOBODY: readonly Person[] = [];

/**
 * The people whom the open comments of a page name to this reader, each once: for a guest, who may
 * not ask who is in the workspace, they are the ones to mention.
 */
export function useNamedInComments(page: PageId): readonly Person[] {
  const { data } = useInfiniteQuery(threadsQuery(useWhere(page), "open"));
  return useMemo(() => {
    if (data === undefined) return NOBODY;
    const people = data.pages.flatMap((part) => part.named.people);
    return [...new Map(people.map((person) => [person.user_id, person])).values()];
  }, [data]);
}
