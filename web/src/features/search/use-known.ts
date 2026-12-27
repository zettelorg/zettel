import { useQuery } from "@tanstack/react-query";
import { useMemo } from "react";

import type { PageId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import type { Sources } from "@/features/home";
import { tagsQuery } from "@/features/tags";

import { knownIn, type Asked } from "./choices";
import type { Known } from "./known";
import { peopleQuery } from "./people";

/** A list as a query has it: what it holds, that it is on its way, or that it could not be had. */
function asked<Entry>(query: { data: Entry[] | undefined; isError: boolean }): Asked<Entry> {
  if (query.data !== undefined) return query.data;
  return query.isError ? "unavailable" : "loading";
}

/**
 * What the filters of a search can name in the workspace on screen. Pages and spaces are there
 * already. Tags and people are asked for when somebody first writes `tag:` or `by:`, or presses
 * their button, and not before: opening the switcher asks the server nothing. Until they are
 * there, a filter that names one is not read, and nothing is searched in its place.
 */
export function useKnown(sources: Sources | null, onScreen: PageId | null, text: string): Known {
  const { id } = useWorkspace();
  const tags = asked(useQuery({ ...tagsQuery(id), enabled: /(^|\s)tag:/i.test(text) }));
  const people = asked(useQuery({ ...peopleQuery(id), enabled: /(^|\s)by:/i.test(text) }));
  return useMemo(
    () => knownIn({ sources, tags, people, onScreen }),
    [sources, tags, people, onScreen],
  );
}
