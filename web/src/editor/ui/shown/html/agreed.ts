import { digest } from "lib0/hash/sha256";

import { parseId } from "@/api/boundary";
import type { BlockId, PageId } from "@/api/types";
import { readStored, writeStored } from "@/lib/storage";

import { createRandomId, readId } from "../../../schema/ids";

/**
 * What this person has said about the scripts of a source, and what became of them. A yes is about
 * exactly one source, by its hash, in one block of one page: any change of it, by anybody, is a new
 * question. It is kept in this browser until they sign out.
 *
 * What is kept is a list of entries with a field for each part, and an answer is found by comparing
 * every part. No two parts are ever written as one text, so nothing that somebody puts into one of
 * them can pass for another.
 */
const NAME = "html-scripts";

/** The oldest are forgotten, and asked about again. */
const MOST = 500;

/** Why scripts that had a yes were stopped. With that the yes is gone. */
export type Halt = "endless" | "flooded" | "greedy";

const HALTS = {
  endless: "endless",
  flooded: "flooded",
  greedy: "greedy",
} as const satisfies { [Why in Halt]: Why };

const haltOf = (says: string): Halt | null =>
  Object.entries(HALTS).find(([name]) => name === says)?.[1] ?? null;

/** A yes, by a name of its own: what happens to scripts that ran by an older yes is not about it. */
export interface Yes {
  yes: string;
}

export type Says = Yes | Halt;

/**
 * Which block. `page` is `null` in a document that is on no server, and `id` for a block without a
 * name. Nothing is kept about either.
 */
export interface BlockName {
  page: PageId | null;
  id: BlockId | null;
}

/** One source in one block. */
export interface Source {
  page: PageId;
  block: BlockId;
  /** SHA-256 of the source, in hex. */
  hash: string;
}

interface Kept extends Source {
  says: Says;
}

const HASH = /^[0-9a-f]{64}$/;

/**
 * Of the text as the browser holds it, unit by unit: two texts that differ anywhere have two hashes.
 * Not the hash of the browser, which it offers only to a page with HTTPS.
 */
export function hashOf(html: string): string {
  const units = new Uint8Array(html.length * 2);
  for (let at = 0; at < html.length; at++) {
    const unit = html.charCodeAt(at);
    units[at * 2] = unit >> 8;
    units[at * 2 + 1] = unit & 0xff;
  }
  return [...digest(units)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

const field = (from: object, name: string): unknown =>
  Object.entries(from).find(([key]) => key === name)?.[1];

const text = (value: unknown): string | undefined =>
  typeof value === "string" ? value : undefined;

/** A source as something that was stored names it, `null` when a part of it is not what it has to be. */
export function readSource(from: object): Source | null {
  const page = parseId("PageId", text(field(from, "page")));
  const block = readId(field(from, "block"));
  const hash = text(field(from, "hash"));
  if (page === null || block === null || hash === undefined || !HASH.test(hash)) return null;
  return { page, block, hash };
}

function readSays(says: unknown): Says | null {
  if (typeof says === "string") return haltOf(says);
  if (typeof says !== "object" || says === null) return null;
  const yes = text(field(says, "yes"));
  return yes === undefined ? null : { yes };
}

function readKept(entry: unknown): Kept[] {
  if (typeof entry !== "object" || entry === null) return [];
  const [source, says] = [readSource(entry), readSays(field(entry, "says"))];
  return source === null || says === null ? [] : [{ ...source, says }];
}

/** What a stored text is the list of. Anything else is an empty one. */
export function parseList(stored: string | null): unknown[] {
  try {
    const list: unknown = JSON.parse(stored ?? "[]");
    return Array.isArray(list) ? list : [];
  } catch {
    return [];
  }
}

const all = (): Kept[] => parseList(readStored(NAME)).flatMap(readKept);

export const isSame = (one: Source, other: Source): boolean =>
  one.page === other.page && one.block === other.block && one.hash === other.hash;

/** The source of a block that has a name, `null` for one that has none. */
export const sourceOf = ({ page, id }: BlockName, html: string): Source | null =>
  page === null || id === null ? null : { page, block: id, hash: hashOf(html) };

/** What is kept about a source: a yes, why its scripts were stopped, or nothing. */
export const saysAbout = (source: Source | null): Says | null =>
  (source && all().find((kept) => isSame(kept, source))?.says) ?? null;

/** Keeps what is said about a source from now on. `null` forgets it. */
export function keep(source: Source | null, says: Says | null): void {
  if (source === null) return;
  const others = all().filter((kept) => !isSame(kept, source));
  const list = says === null ? others : [...others, { ...source, says }].slice(-MOST);
  writeStored(NAME, list.length === 0 ? null : JSON.stringify(list));
}

/** A yes that is given now. */
export const newYes = (): Yes => ({ yes: createRandomId() });

/** The yes that scripts ran by is taken back for that reason, unless another was given since. */
export function lose(source: Source, by: Yes, why: Halt): void {
  const says = saysAbout(source);
  if (typeof says === "object" && says?.yes === by.yes) keep(source, why);
}
