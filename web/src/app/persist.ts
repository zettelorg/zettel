import { dehydrate, hashKey, hydrate, QueryClient } from "@tanstack/react-query";
import type { PersistedClient } from "@tanstack/react-query-persist-client";
import { del, delMany, get, keys as savedKeys, set } from "idb-keyval";

import { restored } from "@/api/boundary";
import { keys } from "@/api/keys";
import type { Me, SessionState, WorkspaceSummary } from "@/api/types";
import { BUILD } from "@/lib/build";
import { onErase } from "@/lib/erasers";
import { signedOutHere } from "@/lib/signed-out";
import { readStored, writeStored } from "@/lib/storage";

import { diskOwner } from "./erase";
import { queryClient } from "./query-client";
import { sessionQuery } from "./session";

/**
 * A copy of what the app starts from, on this browser's disk: who is signed in, and of the
 * workspace they were in its pages, spaces, recent pages and favourites. With it the sidebar and
 * the quick switcher are there before the server has answered, and without a connection.
 *
 * It holds titles, so every rule here is about whose they are:
 *
 * - It is kept in `idb-keyval`'s default store, under the person's and the workspace's name. That
 *   store is the one every sign-out empties, also on a page that never loaded this code.
 * - A note in the storage says that the disk may hold a copy. Whatever erases the person's data
 *   takes the note with it, and a page that finds it gone stops writing for good: after a sign-out
 *   the server never heard of the person is still signed in and the page goes on, but nothing is
 *   written again.
 * - Nothing is read back for another person, after a sign-out, from another build, or after seven
 *   days.
 * - A session that has ended leaves the copy: the browser is still that person's, and they sign in
 *   again above what they were looking at. But the copy of a workspace goes as soon as the server
 *   says that they are no longer in it, and every copy when it says that the account is disabled.
 */

/** How long a copy is good for. */
export const MAX_AGE_MS = 7 * 24 * 60 * 60 * 1000;
/** A burst of changes is written once. Writing copies everything, the tree included. */
const SAVE_EVERY_MS = 2000;
/** The note. Its text is the address of the workspace that was saved last. */
const MARK = "cache";
/** Where every copy begins, whoever and whatever it is of. */
const PREFIX = "zettel:";

const keyOf = (person: string, slug: string) => `${PREFIX}${person}:${slug}`;

export interface KeeperOptions {
  client: QueryClient;
  /** The address of the workspace the browser shows, if it shows one. */
  slugInAddress: () => string | null;
  /** A session was read back: the server has to say whether it still holds. */
  confirm: () => void;
}

/** What one page of the app keeps on disk, and reads back when it starts. */
export class CacheKeeper {
  readonly #client: QueryClient;
  readonly #slugInAddress: () => string | null;
  readonly #confirm: () => void;
  #started: Promise<void> | null = null;
  /** The workspace whose data changed last. */
  #workspace: WorkspaceSummary | null = null;
  #workspaces: ReadonlyMap<string, WorkspaceSummary> | null = null;
  /** The person as the session last named them, with the workspaces they were in. */
  #known: Me | null = null;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #writing: Promise<void> = Promise.resolve();
  /** This page has seen the note, or written it: if it is gone, somebody erased the disk. */
  #marked = false;
  /** Nothing is written any more: the person's data was erased, or there is no database. */
  #stopped = false;

  constructor({ client, slugInAddress, confirm }: KeeperOptions) {
    this.#client = client;
    this.#slugInAddress = slugInAddress;
    this.#confirm = confirm;
    onErase(() => this.#stop());
  }

  /**
   * Reads the copy back, and keeps it current from then on. The result is done when the cache
   * holds whatever the disk had for this person, and never fails: without a database the app
   * works without a copy. Every call gives the same result.
   */
  start(): Promise<void> {
    this.#started ??= this.#start();
    return this.#started;
  }

  async #start(): Promise<void> {
    this.#client.getQueryCache().subscribe(({ type, query }) => {
      if (type === "added" || type === "updated" || type === "removed")
        this.#heard(query.queryHash);
    });
    this.#client.getMutationCache().subscribe(({ mutation }) => {
      if (mutation?.state.status === "success" && saysDisabled(mutation.state.data)) {
        void this.forgetAll();
      }
    });
    // A page that is about to go writes what was still waiting.
    window.addEventListener("pagehide", () => void this.flush());
    try {
      await this.#restore();
    } catch {
      // No database, as in some private windows, or one that does not answer.
      this.#stopped = true;
    }
  }

  /** The person as the cache has them, if the disk is theirs. */
  #person() {
    const owner = diskOwner();
    const session = this.#client.getQueryData<SessionState>(keys.session);
    const me = session?.state === "authenticated" ? session.me : null;
    return owner !== null && me?.user_id === owner ? me : null;
  }

  async #restore(): Promise<void> {
    const owner = diskOwner();
    const mark = readStored(MARK);
    const slug = this.#slugInAddress() ?? (mark === "" ? null : mark);
    if (owner === null || slug === null) return;
    const key = keyOf(owner, slug);
    // Without the note the disk was erased, or never written: what is there is nobody's to read.
    const saved = mark === null || signedOutHere() ? null : restored(await get(key));
    if (saved === null || !isGood(saved, owner)) {
      await del(key);
      return;
    }
    hydrate(this.#client, saved.clientState, {
      defaultOptions: { queries: { gcTime: MAX_AGE_MS } },
    });
    this.#marked = true;
    this.#confirm();
  }

  /** Something in the cache changed. Only the session and what is kept of a workspace matter. */
  #heard(queryHash: string): void {
    if (queryHash === sessionHash) {
      this.#mark();
      this.#workspaces = null;
      this.#forgetLeft();
      return;
    }
    const workspace = this.#keptOf().get(queryHash);
    if (workspace === undefined) return;
    this.#workspace = workspace;
    this.#timer ??= setTimeout(() => void this.flush(), SAVE_EVERY_MS);
  }

  /**
   * The server has said who is signed in. A workspace that was theirs and is no longer among them
   * is over for the person: they were taken out of it, or it was deleted. Its copy is erased, and
   * what was read back of it leaves the cache. An answer that names nobody says nothing about it.
   */
  #forgetLeft(): void {
    const me = this.#person();
    const before = this.#known;
    if (me === null) return;
    this.#known = me;
    if (before?.user_id !== me.user_id) return;
    const still = new Set(me.workspaces.map(({ id }) => id));
    for (const workspace of before.workspaces) {
      if (still.has(workspace.id)) continue;
      for (const queryKey of keptKeys(workspace)) this.#client.removeQueries({ queryKey });
      void this.#erase(() => del(keyOf(me.user_id, workspace.slug)));
    }
  }

  /**
   * Erases every copy on this browser's disk, and writes none again from this page: the account
   * they are of is disabled.
   */
  forgetAll(): Promise<void> {
    this.#stopped = true;
    return this.#erase(async () => {
      const copies = (await savedKeys()).filter(
        (key) => typeof key === "string" && key.startsWith(PREFIX),
      );
      await delMany(copies);
    });
  }

  /** Erases after the write that is on its way, so that it is not written over again. */
  #erase(erase: () => Promise<void>): Promise<void> {
    this.#writing = this.#writing.then(erase).catch(() => {
      this.#stopped = true;
    });
    return this.#writing;
  }

  /** Which workspace each kept query belongs to, for the workspaces of whoever is signed in. */
  #keptOf(): ReadonlyMap<string, WorkspaceSummary> {
    this.#workspaces ??= new Map(
      (this.#person()?.workspaces ?? []).flatMap((workspace) =>
        keptKeys(workspace).map((key) => [hashKey(key), workspace]),
      ),
    );
    return this.#workspaces;
  }

  /**
   * Leaves the note as soon as somebody is signed in, before anything is written: whatever is
   * erased from then on, this page can tell.
   */
  #mark(): void {
    if (this.#marked || this.#stopped || this.#person() === null) return;
    this.#marked = true;
    if (readStored(MARK) === null) writeStored(MARK, "");
  }

  /** Whether the disk is still the person's to write to. Once it is not, it never is again. */
  #mayWrite(): boolean {
    if (this.#marked && readStored(MARK) === null) this.#stopped = true;
    return this.#marked && !this.#stopped;
  }

  /** Writes now what was waiting to be written. */
  flush(): Promise<void> {
    clearTimeout(this.#timer);
    this.#timer = undefined;
    this.#writing = this.#writing.then(() => this.#write()).catch(() => undefined);
    return this.#writing;
  }

  async #write(): Promise<void> {
    const me = this.#person();
    // As the session names it now: its address can have changed, and the person can have left it.
    const workspace = me?.workspaces.find(({ id }) => id === this.#workspace?.id);
    if (me === null || workspace === undefined || !this.#mayWrite()) return;
    const key = keyOf(me.user_id, workspace.slug);
    try {
      await set(key, this.#copy(workspace));
      // The disk was erased while this was written, and the copy came after the erasing.
      if (this.#mayWrite()) writeStored(MARK, workspace.slug);
      else await del(key);
    } catch {
      this.#stopped = true;
    }
  }

  #copy(workspace: WorkspaceSummary): PersistedClient {
    const wanted = new Set([sessionHash, ...keptKeys(workspace).map((key) => hashKey(key))]);
    return {
      buster: BUILD,
      timestamp: Date.now(),
      clientState: dehydrate(this.#client, {
        shouldDehydrateQuery: ({ queryHash, state }) =>
          state.status === "success" && wanted.has(queryHash),
        shouldDehydrateMutation: () => false,
      }),
    };
  }

  /** The person's data is being erased. A write that is on its way ends before the disk is emptied. */
  async #stop(): Promise<void> {
    this.#stopped = true;
    clearTimeout(this.#timer);
    this.#timer = undefined;
    await this.#writing;
  }
}

const sessionHash = hashKey(keys.session);

/** What of a workspace is kept, besides the session. */
const keptKeys = ({ id }: WorkspaceSummary) => [
  keys.tree(id),
  keys.spaces(id),
  keys.recent(id),
  keys.favorites(id),
];

/** Whether a copy is this build's, recent, and of the person the disk belongs to. */
function isGood(saved: PersistedClient, owner: string): boolean {
  if (saved.buster !== BUILD || Date.now() - saved.timestamp > MAX_AGE_MS) return false;
  // Read into a cache of its own first: nothing of somebody else's may reach the app's.
  const scratch = new QueryClient();
  hydrate(scratch, saved.clientState);
  const session = scratch.getQueryData<SessionState>(keys.session);
  return session?.state === "authenticated" && session.me.user_id === owner;
}

function slugInAddress(): string | null {
  const slug = /^\/w\/([^/]+)/.exec(window.location.pathname)?.[1];
  return slug === undefined ? null : decodeURIComponent(slug);
}

/** Whether an answer says that the account it is about is disabled, as a password reset's does. */
function saysDisabled(answer: unknown): boolean {
  return (
    typeof answer === "object" &&
    answer !== null &&
    "account" in answer &&
    answer.account === "disabled"
  );
}

/**
 * The session that was read back is as old as its copy. The server is asked, and the page goes on
 * meanwhile. If the session has ended, the sign-in dialog opens above the page, as it does for a
 * page that was open all along; a server that cannot be reached answers nothing, and the copy is
 * then all there is.
 */
function confirmSession(): void {
  void queryClient.query({ ...sessionQuery, staleTime: 0 }).catch(() => undefined);
}

const keeper = new CacheKeeper({
  client: queryClient,
  slugInAddress,
  confirm: confirmSession,
});

/**
 * Call it before the first question of who is signed in, and wait for it: the answer may be on
 * this browser's disk. The first call reads the copy back and starts the saving; every later one
 * has nothing left to wait for.
 */
export function restoreCache(): Promise<void> {
  return keeper.start();
}

/**
 * Erases every copy on this browser's disk. For an answer that the account is disabled, wherever
 * it arrives: the pages are no longer theirs to read.
 */
export function forgetCopies(): Promise<void> {
  return keeper.forgetAll();
}
