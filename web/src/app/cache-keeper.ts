import { dehydrate, hashKey, hydrate, type QueryClient } from "@tanstack/react-query";
import type { PersistedClient } from "@tanstack/react-query-persist-client";

import { keys } from "@/api/keys";
import type { Me, SessionState, WorkspaceSummary } from "@/api/types";
import { BUILD } from "@/lib/build";
import { onErase } from "@/lib/erasers";
import { signedOutHere } from "@/lib/signed-out";
import { readStored, writeStored } from "@/lib/storage";

import { diskOwner } from "./erase";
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
 * - Seven days from the server's last answer, and reading renews nothing: a copy is only written
 *   after the server has answered, with the time of that answer. Within the seven days the app
 *   starts from it as often as it is opened, with or without the server.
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
const TREE_QUIET_MS = 10_000;
/** And at the latest this long after a change, however many follow. */
const TREE_LATEST_MS = 60_000;
/** The note. Its text is the address of the workspace that was saved last. */
const MARK = "cache";

export interface KeeperOptions {
  client: QueryClient;
  /** The address of the workspace the browser shows, if it shows one. */
  slugInAddress: () => string | null;
  /** A session was read back: the server has to say whether it still holds. */
  confirm: () => void;
}

const sessionHash = hashKey(keys.session);

/** What of a workspace is in its small copy, besides the session. */
const smallKeys = ({ id }: WorkspaceSummary) => [
  keys.spaces(id),
  keys.recent(id),
  keys.favorites(id),
];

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
  /** When the server last answered, as far as this page knows. */
  #answeredAt = 0;
  /** The server has answered since the page started: only then is there anything new to write. */
  #heardServer = false;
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
    const slug = this.#slugInAddress() ?? (mark === "" ? null : mark);
    if (owner === null || !mine || slug === null) return;
    void this.#then(() => sweepOld(owner));
    const saved = await readCopy(owner, slug);
    if (saved === null) return;
    if (!isCopyOf(saved, owner)) {
      await dropWorkspace(owner, slug);
      return;
    }
    hydrate(this.#client, saved.clientState, {
      defaultOptions: { queries: { gcTime: Infinity } },
    });
    this.#marked = true;
    this.#answeredAt = saved.timestamp;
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
      if (answered) this.#answered();
      this.#mark();
      this.#kept = null;
      this.#afterSession(answered);
      return;
    }
    const kept = this.#keptOf().get(queryHash);
    if (kept === undefined) return;
    if (kept.tree) this.#treeChanged(kept.workspace);
    else {
      if (answered) this.#answered();
      this.#small = kept.workspace;
      this.#smallTimer ??= setTimeout(() => void this.flush("small"), SAVE_EVERY_MS);
    }
  }

  #answered(): void {
    this.#answeredAt = Date.now();
    this.#heardServer = true;
  }

  /** The tree in the cache is another one. It comes from the server, by way of the sidebar. */
  #treeChanged(workspace: WorkspaceSummary): void {
    const tree = this.#client.getQueryData(keys.tree(workspace.id));
    if (tree === undefined || tree === this.#treeReadBack) return;
    this.#answered();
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
    return this.#marked && !this.#stopped && this.#heardServer;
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
    await writeCopy(me.user_id, workspace.slug, this.#copy(workspace));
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
    await writeTree(me.user_id, workspace.slug, tree, this.#answeredAt, () => this.#mayWrite());
    await this.#written(me, workspace);
  }

  /** The disk may have been erased while this was written, and the copy came after the erasing. */
  async #written(me: Me, workspace: WorkspaceSummary): Promise<void> {
    if (this.#mayWrite()) writeStored(MARK, workspace.slug);
    else await dropWorkspace(me.user_id, workspace.slug);
  }

  /**
   * The session and the small lists, as they were last answered. A list that could not be asked
   * for again keeps what it had: a failed question is no reason to forget the answer before it.
   */
  #copy(workspace: WorkspaceSummary): PersistedClient {
    const wanted = new Set([sessionHash, ...smallKeys(workspace).map((key) => hashKey(key))]);
    const state = dehydrate(this.#client, {
      shouldDehydrateQuery: (query) =>
        query.state.data !== undefined && wanted.has(query.queryHash),
      shouldDehydrateMutation: () => false,
    });
    const queries = state.queries.map((query) => ({
      ...query,
      state: {
        ...query.state,
        status: "success" as const,
        fetchStatus: "idle" as const,
        error: null,
        fetchFailureCount: 0,
        fetchFailureReason: null,
        isInvalidated: false,
      },
    }));
    return { buster: BUILD, timestamp: this.#answeredAt, clientState: { ...state, queries } };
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

/** Whether an answer says that the account it is about is disabled, as a password reset's does. */
function saysDisabled(answer: unknown): boolean {
  return (
    typeof answer === "object" &&
    answer !== null &&
    "account" in answer &&
    answer.account === "disabled"
  );
}
