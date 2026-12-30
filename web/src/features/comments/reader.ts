import { useMemo } from "react";

import type { NamedInComments, UserId } from "@/api/types";
import type { CommentFieldProps } from "@/editor";
import type { BlockSources } from "@/features/blocks";

import { useSources } from "./sources";

/** Who reads the comments of the page, and what they may do with them. */
export interface Who {
  /** Whether they may start threads, answer, resolve and reopen, and change what they wrote. */
  writes: boolean;
  /** Whether they may delete what others wrote, and whole threads. */
  rules: boolean;
  me: { id: UserId; name: string };
  /** The pages that a field offers behind "[[" and "@". */
  pages: CommentFieldProps["pages"];
}

/** The same, with what the answers of the server named: the people and pages in what is shown. */
export interface Reader extends Who {
  named: readonly NamedInComments[];
  sources: BlockSources;
}

const NOBODY: readonly NamedInComments[] = [];

/** The reader of a list, or of one thread, which names more people than its list did. */
export function useReader(who: Who, named: readonly NamedInComments[] | undefined): Reader {
  const all = named ?? NOBODY;
  const sources = useSources(all);
  return useMemo(() => ({ ...who, named: all, sources }), [who, all, sources]);
}
