import { digest } from "lib0/hash/sha256";

import type { PageId } from "@/api/types";
import { readStored, writeStored } from "@/lib/storage";

/**
 * The sources whose scripts this person has let run. The answer is about exactly that source, by its
 * hash: any change of it, by anybody, is a new question. It is kept in this browser until they sign
 * out. The block and its page are part of the name, so an answer is never about another place.
 */
const NAME = "html-scripts";

/** The oldest are forgotten, and asked about again. */
const MOST = 500;

/** `page` is `null` in a document that is on no server. There an answer is not kept. */
export interface BlockName {
  page: PageId | null;
  id: string;
}

/** What a block is called in this browser, `null` for one that has no name. */
export const nameOf = ({ page, id }: BlockName): string | null =>
  page === null || id === "" ? null : `${page}/${id}`;

/** Not of the browser: it offers its own only to a page with HTTPS. */
const hashOf = (html: string): string =>
  [...digest(new TextEncoder().encode(html))]
    .map((byte) => byte.toString(16).padStart(2, "0"))
    .join("");

const all = (): string[] => (readStored(NAME) ?? "").split(" ").filter(Boolean);

/** The answer about a source in a block, for as long as somebody asks about the same one. */
export function answerFor(block: BlockName, html: string) {
  const name = nameOf(block);
  const answer = name === null ? null : `${name}/${hashOf(html)}`;
  return {
    isYes: (): boolean => answer !== null && all().includes(answer),
    /** Keeps a yes, or takes it back. */
    keep: (isYes: boolean): void => {
      if (answer === null) return;
      const others = all().filter((other) => other !== answer);
      const names = isYes ? [...others, answer].slice(-MOST) : others;
      writeStored(NAME, names.length === 0 ? null : names.join(" "));
    },
  };
}
