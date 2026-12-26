import { behaviourOf } from "@/api/errors";
import type { PageId, PageNode, Space } from "@/api/types";

import { readTree, type TreeSource } from "./load";
import { buildTree, patchTree, type Tree } from "./model";
import { applyPending, type PendingKind, type PendingOp } from "./pending";
import { Tickets, type Ticket } from "./sync";

/** The tree as the server last said it, in a form that can be saved and read back. */
export interface TreeSnapshot {
  pages: readonly PageNode[];
  complete: boolean;
}

export interface StoreHooks {
  /** These pages are gone for the reader: whatever else is kept about them must go too. */
  gone: (ids: readonly PageId[]) => void;
  /** What the server said has changed, and `snapshot()` gives it. */
  saved: () => void;
  /** The spaces as the server just said them, for whoever else keeps them. */
  spaces: (spaces: readonly Space[]) => void;
}

/** Calls `again` later, the later the more often it has failed in a row. */
export type Retry = (again: () => void, failures: number) => void;

/** The pages of the open workspace, as far as they are loaded. */
export type TreeState =
  | { status: "loading" }
  | {
      status: "ready";
      /** The pages the reader can open, with the changes the server has not answered yet. */
      tree: Tree;
      /** False when the workspace has more pages than the browser holds: some are missing. */
      complete: boolean;
    };

const loading: TreeState = { status: "loading" };

/** Everything the screen shows of the tree. A new object whenever any of it changes. */
export interface TreeView {
  state: TreeState;
  /** Whether there are a tree and its spaces to show. Until then both are empty. */
  loaded: boolean;
  /**
   * The spaces the reader can open. They belong to the tree: a page at the top of a space is
   * listed under it, so the two are read together and change on screen in one step.
   */
  spaces: readonly Space[];
  /** False when the workspace has more pages than the browser holds. */
  complete: boolean;
  /** The last attempt to read the tree failed, and another one is on its way. */
  failed: boolean;
  /** The pages, with the changes the server has not answered yet. */
  tree: Tree;
  pending: ReadonlyMap<PageId, PendingKind>;
  ops: readonly PendingOp[];
}

interface Loading {
  ticket: Ticket;
  /** Something changed that only another reading of the whole tree is sure to include. */
  dirty: boolean;
  stop: AbortController;
}

/**
 * The pages of one workspace in this browser. Two things only ever change it: what the server
 * says, and the list of changes the person made that the server has not answered yet. The tree on
 * screen is the first with the second applied.
 *
 * Answers and events arrive in any order. Each request is a `Ticket`, and an answer is believed
 * only about the pages nothing newer was heard of since the request was sent, so the tree ends as
 * the server has it whatever the order. `store.property.test.ts` runs that against a network in
 * which everything is late.
 */
export class TreeStore {
  readonly #source: TreeSource;
  readonly #hooks: StoreHooks;
  readonly #retry: Retry;
  readonly #tickets = new Tickets();
  readonly #listeners = new Set<() => void>();
  #base: Tree = buildTree([]);
  #ops: readonly PendingOp[] = [];
  #loaded = false;
  #spaces: readonly Space[] = [];
  #spacesKnown = false;
  /** How many times the spaces were asked for. Only the answer to the last question is believed. */
  #spacesAsked = 0;
  #complete = true;
  #failed = false;
  #failures = 0;
  #loading: Loading | null = null;
  /** Nothing is connected: no event comes, so nothing is asked for and no answer is believed. */
  #halted = true;
  #view: TreeView | null = null;

  constructor(source: TreeSource, hooks: StoreHooks, retry: Retry) {
    this.#source = source;
    this.#hooks = hooks;
    this.#retry = retry;
  }

  subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  view = (): TreeView => {
    this.#view ??= this.#draw();
    return this.#view;
  };

  #draw(): TreeView {
    const shown = applyPending(this.#base, this.#ops);
    const complete = this.#complete;
    const loaded = this.#loaded && this.#spacesKnown;
    return {
      state: loaded ? { status: "ready", tree: shown.tree, complete } : loading,
      loaded,
      spaces: this.#spaces,
      complete,
      failed: this.#failed,
      ops: this.#ops,
      ...shown,
    };
  }

  /** What the server said, without the pending changes. */
  snapshot(): TreeSnapshot {
    return { pages: [...this.#base.byId.values()], complete: this.#complete };
  }

  /** Shows a tree and spaces that were saved earlier, until the server has answered. */
  seed(saved: TreeSnapshot | undefined, spaces: readonly Space[] | undefined): void {
    const tree = this.#loaded ? undefined : saved;
    const known = this.#spacesKnown ? undefined : spaces;
    if (tree === undefined && known === undefined) return;
    if (tree !== undefined) {
      this.#base = patchTree(buildTree(tree.pages), [...this.#base.byId.values()], []);
      this.#loaded = true;
      this.#complete = tree.complete;
    }
    if (known !== undefined) {
      this.#spaces = known;
      this.#spacesKnown = true;
    }
    this.#changed();
  }

  /**
   * The socket is gone. What is on its way is not believed any more, and nothing is asked for
   * until `reload`, which follows the next `ready`. The tree stays as it is.
   */
  halt(): void {
    this.#halted = true;
    this.#tickets.touchAll(null);
    this.#spacesAsked += 1;
    this.#loading?.stop.abort();
    this.#loading = null;
  }

  /**
   * Reads the whole tree and the spaces again, now: after `ready` and `resync`, and when what the
   * reader may open has changed. Whatever is on its way was asked before this, so it is not
   * believed any more, and a reading that is on its way is given up: it must never be waited for,
   * or pages that were taken away would stay on screen for as long as it takes. What is read
   * `alongside` is waited for too, so that it changes on screen in the same step.
   */
  reload = (alongside: Promise<unknown> | null = null): void => {
    this.#halted = false;
    this.#loading?.stop.abort();
    this.#tickets.touchAll(null);
    void this.#load(alongside);
  };

  /**
   * A change too large to list. A reading that is on its way is not given up for it, or a row of
   * such changes would keep the tree from ever being read: its parts are still newer than what is
   * shown, so they are shown, and the tree is read once more.
   */
  treeChanged(): void {
    if (this.#loading === null) {
      this.reload();
      return;
    }
    this.#tickets.touchAll(this.#loading.ticket);
    this.#loading.dirty = true;
  }

  /** The spaces changed, and nothing else: asks for them. */
  spacesChanged(): void {
    if (this.#halted) return;
    this.#readSpaces().then(
      (spaces) => {
        if (spaces === null) return;
        this.#showSpaces(spaces);
        this.#changed();
      },
      (error: unknown) => {
        this.#recover(error);
        this.#changed();
      },
    );
  }

  /** The spaces, or `null` when they were asked for again before this answer came. */
  async #readSpaces(): Promise<readonly Space[] | null> {
    this.#spacesAsked += 1;
    const asked = this.#spacesAsked;
    const spaces = await this.#source.spaces();
    return asked === this.#spacesAsked ? spaces : null;
  }

  #showSpaces(spaces: readonly Space[]): void {
    this.#spaces = spaces;
    this.#spacesKnown = true;
    this.#hooks.spaces(spaces);
  }

  /** These pages changed: asks for them. */
  changed(ids: readonly PageId[]): void {
    this.#refresh(ids, null);
  }

  /** These pages are gone for the reader, at once and without a question. */
  removed(ids: readonly PageId[]): void {
    this.#tickets.touch(ids);
    this.#patch([], ids);
    this.#changed();
  }

  /** Shows a change the person just made. `settle` or `fail` ends it. */
  begin(op: PendingOp): void {
    this.#ops = [...this.#ops, op];
    this.#changed();
  }

  /** For the request of a change, taken when it is sent. */
  ticket(): Ticket {
    return this.#tickets.open();
  }

  /** The server refused the change, or never answered: it is no longer shown. */
  fail(op: PendingOp | null, ticket: Ticket): void {
    this.#tickets.close(ticket);
    this.#drop(op);
    this.#changed();
  }

  /**
   * The server made the change, and answered with the pages as they are now. If nothing newer was
   * heard about them meanwhile, the answer is the tree's new state and the pending change ends in
   * the same step. Otherwise the answer may be older than what is known: the pages are asked for
   * again, and the pending change is shown until that answer is there. It costs one more request,
   * and never shows an older state over a newer one.
   */
  settle(
    op: PendingOp | null,
    ticket: Ticket,
    changed: readonly PageNode[],
    removed: readonly PageId[],
  ): void {
    this.#tickets.close(ticket);
    const ids = [...changed.map(({ id }) => id), ...removed];
    if (!ids.every((id) => ticket.fresh(id))) {
      this.#refresh(ids, () => this.#drop(op));
      return;
    }
    this.#tickets.touch(ids);
    this.#patch(changed, removed);
    this.#drop(op);
    this.#changed();
  }

  #drop(op: PendingOp | null): void {
    this.#ops = this.#ops.filter((pending) => pending !== op);
  }

  #changed(): void {
    this.#view = null;
    for (const listener of this.#listeners) listener();
  }

  #patch(changed: readonly PageNode[], removed: readonly PageId[]): void {
    const gone = removed.filter((id) => this.#base.byId.has(id));
    this.#base = patchTree(this.#base, changed, removed);
    if (gone.length > 0) this.#hooks.gone(gone);
    this.#hooks.saved();
  }

  /** Asks for pages, and runs `then` in the same step in which the answer is shown, or fails. */
  #refresh(ids: readonly PageId[], then: (() => void) | null): void {
    // A later question makes every earlier answer about these pages the older one.
    this.#tickets.touch(ids);
    const ticket = this.#tickets.open();
    const end = (apply: () => void) => {
      this.#tickets.close(ticket);
      apply();
      then?.();
      this.#changed();
    };
    if (this.#halted) {
      end(() => undefined);
      return;
    }
    this.#source.pages(ids).then(
      (pages) => end(() => this.#land(ticket, ids, pages)),
      (error: unknown) => end(() => this.#recover(error)),
    );
  }

  /** The answer about `ids`: a page that is missing from it is gone for the reader. */
  #land(ticket: Ticket, ids: readonly PageId[], pages: readonly PageNode[]): void {
    const found = new Map(pages.map((page) => [page.id, page]));
    const fresh = ids.filter((id) => ticket.fresh(id));
    this.#patch(
      fresh.flatMap((id) => found.get(id) ?? []),
      fresh.filter((id) => !found.has(id)),
    );
  }

  async #load(alongside: Promise<unknown> | null): Promise<void> {
    const loading: Loading = {
      ticket: this.#tickets.open(),
      dirty: false,
      stop: new AbortController(),
    };
    this.#loading = loading;
    let read: {
      tree: Awaited<ReturnType<typeof readTree>>;
      spaces: readonly Space[] | null;
    } | null = null;
    let failure: unknown = null;
    try {
      // Neither waits for the other, and both are shown together.
      const [tree, spaces] = await Promise.all([
        readTree(this.#source, loading.stop.signal),
        this.#readSpaces(),
        alongside,
      ]);
      read = { tree, spaces };
    } catch (error) {
      failure = error;
    }
    this.#tickets.close(loading.ticket);
    // Given up for a newer reading, or halted: the newer one, or the next `ready`, has the word.
    if (loading.stop.signal.aborted) return;
    this.#loading = null;
    if (read === null) this.#recover(failure);
    else {
      if (read.spaces !== null) this.#showSpaces(read.spaces);
      this.#swap(loading, read.tree.pages, read.tree.complete);
    }
    this.#changed();
  }

  /**
   * Puts the tree that was read in place of the one before, in one step. A page something newer
   * was heard of while the parts were read stays as it is known now.
   */
  #swap(loading: Loading, pages: readonly PageNode[], complete: boolean): void {
    const byId = new Map(pages.map((page) => [page.id, page]));
    for (const id of loading.ticket.stale) {
      const known = this.#base.byId.get(id);
      if (known === undefined) byId.delete(id);
      else byId.set(id, known);
    }
    const gone = [...this.#base.byId.keys()].filter((id) => !byId.has(id));
    this.#base = buildTree(byId.values());
    this.#loaded = true;
    this.#complete = complete;
    this.#failed = false;
    this.#failures = 0;
    if (gone.length > 0) this.#hooks.gone(gone);
    this.#hooks.saved();
    if (loading.dirty) this.reload();
  }

  /**
   * After a request that failed, the tree may lack a change, and nothing else would bring it: the
   * whole tree is read again, later. Not when the session or the workspace is gone, which ends
   * the socket too. `ready` follows the next sign-in.
   */
  #recover(error: unknown): void {
    if (this.#halted) return;
    this.#failed = true;
    const behaviour = behaviourOf(error);
    if (behaviour === "sign_in" || behaviour === "page") return;
    this.#failures += 1;
    this.#retry(this.reload, this.#failures);
  }
}
