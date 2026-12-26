import { hashKey, hydrate, type QueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import type { Me, SessionState, WorkspaceSummary } from "@/api/types";
import { onErase } from "@/lib/erasers";
import { signedOutHere } from "@/lib/signed-out";
import { readStored, writeStored } from "@/lib/storage";

import { diskOwner } from "./erase";
import { saysDisabled, sessionHash, smallCopy, smallKeys } from "./persist-copy";
import {
  dropWorkspace,
  isCopyOf,
  readCopy,
  readTree,
  sweep,
  sweepOld,
  writeCopy,
  writeTree,
  type TreeCopy,
} from "./persist-store";

/**
 * A copy of what the app starts from, on this browser's disk: who is signed in, and of the
 * workspace they were in its pages, spaces, recent pages and favourites. With it the sidebar and
 * the quick switcher are there before the server has answered, and without a connection.
 * `persist-store.ts` says how it lies on the disk.
 *
 * It holds titles, so every rule here is about whose they are, and for how long:
 *
 * - Seven days from the last time the server named the person, and nothing else renews that:
 *   not reading, not another answer, and not an answer that the session is over. A copy is only
 *   written after the server has named them, with the time of that answer. Within the seven days
 *   the app starts from it as often as it is opened, with or without the server. A page that is
 *   open for longer asks again once a day, so that what it writes is not dated days back.
 * - A note in the storage says that the disk may hold a copy. Whatever erases the person's data
 *   takes the note with it, and a page that finds it gone stops writing for good.
 * - At every start whatever is not this person's is removed, and all of it after a sign-out. Once
 *   the server has said who is signed in, so is the copy of every workspace they are not in.
 * - A session that has ended leaves the copy: the browser is still that person's. An answer that
 *   the account is disabled removes every copy at once.
 */

/** A burst of changes to the small lists is written once. */
const SAVE_EVERY_MS = 2000;
/** The tree is written when it has not changed for this long: it is large, and changes in bursts. */
const TREE_QUIET_MS = 5000;
/** And at the latest this long after a change, however many follow. */
const TREE_LATEST_MS = 60_000;
/** A page that last heard its person named this long ago asks again before it writes on. */
const ASK_AGAIN_MS = 24 * 60 * 60 * 1000;
/** The note. Its text is the address of the workspace that was saved last. */
const MARK = "cache";

export interface KeeperOptions {
  client: QueryClient;
  /** The address of the workspace the browser shows, if it shows one. */
  slugInAddress: () => string | null;
  /** Asks the server who is signed in: a session that was read back may not hold any more. */
  confirm: () => void;
  /** The server has said that the session is over. The cache still names the person it was. */
  ended: () => boolean;
}

type Timer = ReturnType<typeof setTimeout> | undefined;

interface Kept {
  workspace: WorkspaceSummary;
  tree: boolean;
}

/** What one page of the app keeps on disk, and reads back when it starts. */
export class CacheKeeper {
  readonly #client: QueryClient;
  readonly #slugInAddress: () => string | null;
  readonly #confirm: () => void;
  readonly #ended: () => boolean;
  #started: Promise<void> | null = null;
  /** Which workspace each kept query is of, and whether it is its tree. */
  #kept: ReadonlyMap<string, Kept> | null = null;
  /** The person as the session last named them, with the workspaces they were in. */
  #known: Me | null = null;
  /** The workspaces whose small copy, and whose tree, wait to be written. */
  #small: WorkspaceSummary | null = null;
  #tree: WorkspaceSummary | null = null;
  #smallTimer: Timer;
  #treeTimer: Timer;
  /** When the tree that waits first changed. */
  #treeWaitsSince = 0;
  /** The tree that was read back from the disk: it is there already, and not written again. */
  #treeReadBack: unknown = undefined;
  #work: Promise<void> = Promise.resolve();
  /** When the server last named the person, as far as this page knows. */
  #namedAt = 0;
  /** It has named them since the page started: only then is there anything to write. */
  #named = false;
  /** When this page last asked to hear it again. */
  #askedAt = 0;
  /** This page has seen the note, or written it: if it is gone, somebody erased the disk. */
  #marked = false;
  /** Nothing is written any more: the person's data was erased, or there is no database. */
  #stopped = false;

  constructor({ client, slugInAddress, confirm, ended }: KeeperOptions) {
    this.#client = client;
    this.#slugInAddress = slugInAddress;
    this.#confirm = confirm;
    this.#ended = ended;
    onErase(() => this.#stop());
  }

  /**
   * Reads the copy back, and keeps it current from then on. The result is done when the cache
   * holds what the disk had of the person and their lists, and never fails: without a database
   * the app works without a copy. The tree follows by itself. Every call gives the same result.
   */
  start(): Promise<void> {
    this.#started ??= this.#start();
    return this.#started;
  }

  async #start(): Promise<void> {
    this.#client.getQueryCache().subscribe((event) => {
      if (event.type !== "added" && event.type !== "updated" && event.type !== "removed") return;
      // An answer of the server, and not something this page put into the cache itself.
      const answered =
        event.type === "updated" && event.action.type === "success" && event.action.manual !== true;
      this.#heard(event.query.queryHash, answered);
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
    // Without the note the disk was erased, or never written, and after a sign-out it should have
    // been: whatever is there is nobody's to read. Somebody else's never is.
    const mine = mark !== null && !signedOutHere();
    await sweep((person) => mine && person === owner);
    if (owner === null || !mine) return;
    // Whatever workspace this page shows, and if it shows none: what is too old goes.
    void this.#then(() => sweepOld(owner));
    const slug = this.#slugInAddress() ?? (mark === "" ? null : mark);
    const saved = slug === null ? null : await readCopy(owner, slug);
    if (slug === null || saved === null) return;
    if (!isCopyOf(saved, owner)) {
      await dropWorkspace(owner, slug);
      return;
    }
    hydrate(this.#client, saved.clientState, {
      defaultOptions: { queries: { gcTime: Infinity } },
    });
    this.#marked = true;
    this.#namedAt = saved.timestamp;
    void this.#then(() => this.#readTree(owner, slug));
    this.#confirm();
  }

  /** The tree is large, and nothing waits for it: the sidebar takes it when it is there. */
  async #readTree(owner: string, slug: string): Promise<void> {
    const workspace = this.#person()?.workspaces.find((one) => one.slug === slug);
    const tree = workspace === undefined ? null : await readTree(owner, slug);
    if (workspace === undefined || tree === null || this.#stopped) return;
    const queryKey = keys.tree(workspace.id);
    // The server's tree may have come meanwhile.
    if (this.#client.getQueryData(queryKey) !== undefined) return;
    this.#treeReadBack = tree;
    this.#client.setQueryData(queryKey, tree);
  }

  /** Something in the cache changed. Only the session and what is kept of a workspace matter. */
  #heard(queryHash: string, answered: boolean): void {
    if (queryHash === sessionHash) {
      // An answer that the session is over leaves the person in the cache, and names nobody.
      const named = answered && !this.#ended() && this.#person() !== null;
      this.#mark();
      this.#kept = null;
      if (named) this.#heardName();
      this.#afterSession(named);
      return;
    }
    const kept = this.#keptOf().get(queryHash);
    if (kept === undefined) return;
    this.#askAgain();
    if (kept.tree) this.#treeChanged(kept.workspace);
    else this.#smallChanged(kept.workspace);
  }

  #smallChanged(workspace: WorkspaceSummary): void {
    this.#small = workspace;
    this.#smallTimer ??= setTimeout(() => void this.flush("small"), SAVE_EVERY_MS);
  }

  /** The server has named the person. The copy of the workspace on screen is dated anew. */
  #heardName(): void {
    this.#namedAt = Date.now();
    this.#named = true;
    const slug = this.#slugInAddress() ?? readStored(MARK);
    const workspace = this.#person()?.workspaces.find((one) => one.slug === slug);
    if (workspace !== undefined) this.#smallChanged(workspace);
  }

  /** Something is about to be written with a date of days ago: the server is asked first. */
  #askAgain(): void {
    const now = Date.now();
    if (!this.#named || now - this.#namedAt < ASK_AGAIN_MS || now - this.#askedAt < ASK_AGAIN_MS) {
      return;
    }
    this.#askedAt = now;
    this.#confirm();
  }

  /** The tree in the cache is another one. It comes from the server, by way of the sidebar. */
  #treeChanged(workspace: WorkspaceSummary): void {
    const tree = this.#client.getQueryData(keys.tree(workspace.id));
    if (tree === undefined || tree === this.#treeReadBack) return;
    if (this.#tree === null) this.#treeWaitsSince = Date.now();
    this.#tree = workspace;
    const latest = this.#treeWaitsSince + TREE_LATEST_MS - Date.now();
    clearTimeout(this.#treeTimer);
    this.#treeTimer = setTimeout(
      () => void this.flush("tree"),
      Math.max(0, Math.min(TREE_QUIET_MS, latest)),
    );
  }

  /** Which workspace each kept query belongs to, for the workspaces of whoever is signed in. */
  #keptOf(): ReadonlyMap<string, Kept> {
    if (this.#kept !== null) return this.#kept;
    const kept = new Map<string, Kept>();
    for (const workspace of this.#person()?.workspaces ?? []) {
      for (const key of smallKeys(workspace)) kept.set(hashKey(key), { workspace, tree: false });
      kept.set(hashKey(keys.tree(workspace.id)), { workspace, tree: true });
    }
    this.#kept = kept;
    return kept;
  }

  /**
   * The session changed. A workspace that was the person's and is no longer among theirs is over
   * for them: what was read back of it leaves the cache. And when it was the server that said who
   * is signed in, every copy on the disk that is not of one of their workspaces is removed. An
   * answer that names nobody says nothing about any of it.
   */
  #afterSession(answered: boolean): void {
    const me = this.#person();
    const before = this.#known;
    if (me === null) return;
    this.#known = me;
    const mine = new Map(me.workspaces.map(({ id, slug }) => [id, slug]));
    if (before?.user_id === me.user_id) {
      for (const workspace of before.workspaces) {
        if (mine.has(workspace.id)) continue;
        for (const queryKey of [...smallKeys(workspace), keys.tree(workspace.id)]) {
          this.#client.removeQueries({ queryKey });
        }
      }
    }
    if (!answered) return;
    const slugs = new Set<string>(mine.values());
    void this.#then(() => sweep((person, slug) => person === me.user_id && slugs.has(slug)));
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
    return this.#marked && !this.#stopped && this.#named;
  }

  /** Does one thing after the other on the disk. A failure means that there is no database. */
  #then(work: () => Promise<void>): Promise<void> {
    this.#work = this.#work.then(work).catch(() => {
      this.#stopped = true;
    });
    return this.#work;
  }

  /** Writes now what was waiting to be written: the small copy, the tree, or both. */
  flush(what: "small" | "tree" | "all" = "all"): Promise<void> {
    if (what !== "tree") {
      clearTimeout(this.#smallTimer);
      this.#smallTimer = undefined;
      void this.#then(() => this.#writeSmall());
    }
    if (what !== "small") {
      clearTimeout(this.#treeTimer);
      void this.#then(() => this.#writeTree());
    }
    return this.#work;
  }

  /** The workspace as the session names it now, with the person, if its copy may be written. */
  #target(waiting: WorkspaceSummary | null) {
    const me = this.#person();
    // Its address can have changed, and the person can have left it.
    const workspace = me?.workspaces.find(({ id }) => id === waiting?.id);
    return me === null || workspace === undefined || !this.#mayWrite() ? null : { me, workspace };
  }

  async #writeSmall(): Promise<void> {
    const target = this.#target(this.#small);
    this.#small = null;
    if (target === null) return;
    const { me, workspace } = target;
    await writeCopy(me.user_id, workspace.slug, smallCopy(this.#client, workspace, this.#namedAt));
    await this.#written(me, workspace);
  }

  async #writeTree(): Promise<void> {
    const target = this.#target(this.#tree);
    this.#tree = null;
    const tree =
      target === null
        ? undefined
        : this.#client.getQueryData<TreeCopy>(keys.tree(target.workspace.id));
    if (target === null || tree === undefined) return;
    const { me, workspace } = target;
    await writeTree(me.user_id, workspace.slug, tree, this.#namedAt, () => this.#mayWrite());
    await this.#written(me, workspace);
  }

  /** The disk may have been erased while this was written, and the copy came after the erasing. */
  async #written(me: Me, workspace: WorkspaceSummary): Promise<void> {
    if (this.#mayWrite()) writeStored(MARK, workspace.slug);
    else await dropWorkspace(me.user_id, workspace.slug);
  }

  /**
   * Erases every copy on this browser's disk, and writes none again from this page: the account
   * they are of is disabled.
   */
  forgetAll(): Promise<void> {
    this.#stopped = true;
    return this.#then(() => sweep(() => false));
  }

  /** The person's data is being erased. What is on its way ends before the disk is emptied. */
  async #stop(): Promise<void> {
    this.#stopped = true;
    clearTimeout(this.#smallTimer);
    clearTimeout(this.#treeTimer);
    await this.#work;
  }
}
