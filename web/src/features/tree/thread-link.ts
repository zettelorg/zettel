import { parseId } from "@/api/boundary";
import type { ThreadId } from "@/api/types";

/**
 * A thread in the address of its page: `/w/family/p/plan-…#thread=…`. Behind the `#` it stays in
 * the browser: the server is not told which thread somebody follows a link to.
 */
const START = "thread=";

export const threadHash = (thread: ThreadId): string => `${START}${thread}`;

/** The thread that an address names, or `null`. `hash` is without its sign, as the router has it. */
export const threadIn = (hash: string): ThreadId | null =>
  hash.startsWith(START) ? parseId("ThreadId", hash.slice(START.length)) : null;
