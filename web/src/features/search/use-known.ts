import { useQuery } from "@tanstack/react-query";
import { useMemo } from "react";

import type { PageId, TagId, UserId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import type { Sources } from "@/features/home";

import { knownIn } from "./choices";
import type { Named } from "./filters";
import type { Known } from "./known";
import { peopleQuery } from "./people";
import { tagsQuery } from "./tags";

const noTags: readonly Named<TagId>[] = [];
const nobody: readonly Named<UserId>[] = [];

/**
 * What the filters of a search can name in the workspace on screen. Pages and spaces are there
 * already. Tags and people are asked for when somebody first writes `tag:` or `by:`, or presses
 * their button, and not before: opening the switcher asks the server nothing.
 */
export function useKnown(sources: Sources | null, onScreen: PageId | null, text: string): Known {
  const { id } = useWorkspace();
  const tags = useQuery({ ...tagsQuery(id), enabled: /(^|\s)tag:/i.test(text) }).data ?? noTags;
  const people = useQuery({ ...peopleQuery(id), enabled: /(^|\s)by:/i.test(text) }).data ?? nobody;
  return useMemo(
    () => knownIn({ sources, tags, people, onScreen }),
    [sources, tags, people, onScreen],
  );
}
