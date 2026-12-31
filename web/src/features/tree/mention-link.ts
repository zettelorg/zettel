import { parseText } from "@/api/boundary";
import type { BlockId } from "@/api/types";

/**
 * A mention in the text of a page, in the address of that page: `/w/family/p/plan-…#mention=…`. An
 * id has no letter that an address would have to say in another way.
 */
const START = "mention=";

export const mentionHash = (mention: BlockId): string => `${START}${mention}`;

/** The mention that an address names, or `null`. `hash` is without its sign, as the router has it. */
export const mentionIn = (hash: string): BlockId | null =>
  hash.startsWith(START) ? parseText("BlockId", hash.slice(START.length)) : null;
