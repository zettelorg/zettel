import { parseId } from "@/api/boundary";
import type { UserId } from "@/api/types";

/** Somebody who can be mentioned, as the person who writes may see them. */
export interface PersonEntry {
  id: UserId;
  name: string;
  /** What tells two people of one name apart, such as an address. Empty where nothing may be told. */
  hint: string;
}

/**
 * The people of the workspace, as far as the server tells this person of them. The text stores ids
 * only: a name depends on who reads, and changes.
 */
export interface PeopleDirectory {
  /** What somebody is called, or `null` if this person may not know, or they have left. */
  find: (id: UserId) => string | null;
  /** Calls back when a name has come or changed. */
  subscribe: (listener: () => void) => () => void;
  /** The people that the words find. Without words, the first ones. */
  search: (query: string) => readonly PersonEntry[];
}

/** What is asked of it by whoever draws a mention. */
export type Names = Pick<PeopleDirectory, "find" | "subscribe">;

/** What stands for a person whose name this reader may not know. */
const SOMEBODY = "somebody";

/** What the person is called whom a mention names, by the id that it has in the text. */
export function nameOf(userId: unknown, names: Pick<Names, "find"> | null | undefined): string {
  const id = parseId("UserId", String(userId));
  return (id && names?.find(id)) ?? SOMEBODY;
}
