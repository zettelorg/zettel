import { hydrate, QueryClient } from "@tanstack/react-query";
import type { PersistedClient } from "@tanstack/react-query-persist-client";
import { delMany, get, getMany, keys as savedKeys, set } from "idb-keyval";

import { restored, restoredPages, restoredTreeHead } from "@/api/boundary";
import { keys } from "@/api/keys";
import type { SavedTreeHead } from "@/api/saved-tree";
import type { PageNode, SessionState } from "@/api/types";
import { BUILD } from "@/lib/build";

/**
 * Where the copy of a workspace is on this browser's disk, in `idb-keyval`'s default store, which
 * every sign-out empties:
 *
 * - `zettel:<person>:<slug>`: who is signed in, the spaces, recent pages and favourites. Small,
 *   and written whenever one of them changes.
 * - `zettel:<person>:<slug>:tree`: the head of the tree, written last, so that a tree whose
 *   parts were not all written is no tree.
 * - `zettel:<person>:<slug>:tree:<n>`: its pages, in parts. A workspace can have a hundred
 *   thousand of them, and one write of all would hold up the page for a tenth of a second.
 *
 * The small copy and the head of the tree each say when the server last named the person before
 * they were written. Reading never renews that, so each ends seven days after that answer,
 * however often it is read, and what is left of a workspace without them goes with them.
 */

/** How long a copy is good for after the server last answered. */
export const MAX_AGE_MS = 7 * 24 * 60 * 60 * 1000;
/** How many pages go into one part: one write of so many takes a few milliseconds. */
export const TREE_PART = 4000;
/** Where every copy begins, whoever and whatever it is of. */
const PREFIX = "zettel:";

const copyKey = (person: string, slug: string) => `${PREFIX}${person}:${slug}`;
const treeKey = (person: string, slug: string) => `${copyKey(person, slug)}:tree`;
const partKey = (person: string, slug: string, part: number) => `${treeKey(person, slug)}:${part}`;

/** Whose a key is, and of which workspace. `null` for a key that is no copy's. */
function ownerOf(key: IDBValidKey): { person: string; slug: string } | null {
  if (typeof key !== "string" || !key.startsWith(PREFIX)) return null;
  const [person, slug] = key.slice(PREFIX.length).split(":");
  return person === undefined || slug === undefined ? null : { person, slug };
}

const isFresh = ({ buster, timestamp }: { buster: string; timestamp: number }, now: number) =>
  buster === BUILD && now - timestamp <= MAX_AGE_MS;

/** Lets the page draw and answer between two writes. */
const pause = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

/**
 * Removes every copy that `keep` does not want: `keep(person, slug)` is asked for each one.
 * A copy is removed whole, with its tree.
 */
export async function sweep(keep: (person: string, slug: string) => boolean): Promise<void> {
  const unwanted = (await savedKeys()).filter((key) => {
    const owner = ownerOf(key);
    return owner !== null && !keep(owner.person, owner.slug);
  });
  if (unwanted.length > 0) await delMany(unwanted);
}

/** Removes what is kept of one workspace. */
export function dropWorkspace(person: string, slug: string): Promise<void> {
  return sweep((whose, which) => whose !== person || which !== slug);
}

/**
 * The small copy of a workspace, or `null` when there is none that is this build's and recent.
 * One that is not is removed, with its tree.
 */
export async function readCopy(person: string, slug: string): Promise<PersistedClient | null> {
  const saved = restored(await get(copyKey(person, slug)));
  if (saved !== null && isFresh(saved, Date.now())) return saved;
  await dropWorkspace(person, slug);
  return null;
}

/**
 * Removes what is too old of the person's, or another build's, whatever workspace it is of: a
 * workspace whose small copy is, with its tree, and a tree whose head is, or that has none.
 */
export async function sweepOld(person: string): Promise<void> {
  const mine = (await savedKeys()).flatMap((key) => {
    const owner = ownerOf(key);
    return owner?.person === person ? [{ key, slug: owner.slug }] : [];
  });
  const slugs = [...new Set(mine.map(({ slug }) => slug))];
  const [copies, heads] = await Promise.all([
    getMany(slugs.map((slug) => copyKey(person, slug))),
    getMany(slugs.map((slug) => treeKey(person, slug))),
  ]);
  const now = Date.now();
  const whole = new Set<string>();
  const trees = new Set<string>();
  slugs.forEach((slug, at) => {
    const copy = restored(copies[at]);
    const head = restoredTreeHead(heads[at]);
    if (copy === null || !isFresh(copy, now)) whole.add(slug);
    else if (head === null || !isFresh(head, now)) trees.add(slug);
  });
  const old = mine
    .filter(
      ({ key, slug }) => whole.has(slug) || (trees.has(slug) && key !== copyKey(person, slug)),
    )
    .map(({ key }) => key);
  if (old.length > 0) await delMany(old);
}

/**
 * Writes the small copy. The head of a tree that is still good is dated with it: the copy is
 * dated by when the server last named the person, and that holds for their tree as well.
 */
export async function writeCopy(
  person: string,
  slug: string,
  copy: PersistedClient,
): Promise<void> {
  await set(copyKey(person, slug), copy);
  const head = restoredTreeHead(await get(treeKey(person, slug)));
  if (head === null || !isFresh(head, Date.now()) || head.timestamp >= copy.timestamp) return;
  await set(treeKey(person, slug), { ...head, timestamp: copy.timestamp });
}

/** The tree as it is kept in the cache. */
export interface TreeCopy {
  pages: readonly PageNode[];
  complete: boolean;
}

/**
 * Writes the tree in parts, one a task, and its head last. `still()` is asked between the parts:
 * when the answer is no, the rest is not written, and what was written is no tree without a head.
 */
export async function writeTree(
  person: string,
  slug: string,
  { pages, complete }: TreeCopy,
  timestamp: number,
  still: () => boolean,
): Promise<boolean> {
  const before = restoredTreeHead(await get(treeKey(person, slug)));
  const parts = Math.ceil(pages.length / TREE_PART);
  for (let part = 0; part < parts; part += 1) {
    if (part > 0) await pause();
    if (!still()) return false;
    await set(partKey(person, slug, part), pages.slice(part * TREE_PART, (part + 1) * TREE_PART));
  }
  if (!still()) return false;
  const head: SavedTreeHead = { buster: BUILD, timestamp, complete, parts, pages: pages.length };
  await set(treeKey(person, slug), head);
  // A tree that got shorter leaves parts behind that no head counts any more.
  const surplus = [];
  for (let part = parts; part < (before?.parts ?? 0); part += 1) {
    surplus.push(partKey(person, slug, part));
  }
  if (surplus.length > 0) await delMany(surplus);
  return true;
}

/** The tree of a workspace, or `null` when none was kept whole by this build in the last days. */
export async function readTree(person: string, slug: string): Promise<TreeCopy | null> {
  const head = restoredTreeHead(await get(treeKey(person, slug)));
  if (head === null || !isFresh(head, Date.now())) return null;
  const numbers = Array.from({ length: head.parts }, (_, part) => part);
  const parts = await getMany(numbers.map((part) => partKey(person, slug, part)));
  const pages: PageNode[] = [];
  for (const part of parts) {
    const read = restoredPages(part);
    if (read === null) return null;
    for (const page of read) pages.push(page);
  }
  return pages.length === head.pages ? { pages, complete: head.complete } : null;
}

/** Whether a copy holds the session of the person the disk belongs to. */
export function isCopyOf(saved: PersistedClient, owner: string): boolean {
  // Read into a cache of its own first: nothing of somebody else's may reach the app's.
  const scratch = new QueryClient();
  hydrate(scratch, saved.clientState);
  const session = scratch.getQueryData<SessionState>(keys.session);
  return session?.state === "authenticated" && session.me.user_id === owner;
}
