import { PATIENCE } from "@/lib/patience";
import type { PageId, PageNode, Space } from "@/api/types";

import { readTree, type TreeSource } from "./load";
import { allOf, asError, isWorthAnotherTry, type Loading } from "./reading";
import { buildTree, patchTree, type Tree } from "./model";
import { Held } from "./held";
import { applyPending, type PendingOp } from "./pending";
import { SpacesKept } from "./spaces-kept";
import { Tickets, type Ticket } from "./sync";
import { Wanted } from "./wanted";
import {
  loading,
  type Retry,
  type StoreHooks,
  type TreeSnapshot,
  type TreeView,
  type Unknown,
} from "./tree-state";

export type { Retry, StoreHooks, TreeSnapshot, TreeState, TreeView } from "./tree-state";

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
  readonly #spaces: SpacesKept;
  #complete = true;
  #failed = false;
  #failures = 0;
  #loading: Loading | null = null;
  readonly #held = new Held();
  readonly #wanted = new Wanted();
  /** Nothing is connected: no event comes, so nothing is asked for and no answer is believed. */
  #halted = true;
  #view: TreeView | null = null;

  constructor(source: TreeSource, hooks: StoreHooks, retry: Retry) {
    this.#source = source;
    this.#hooks = hooks;
    this.#retry = retry;
    this.#spaces = new SpacesKept(source.spaces, hooks.spaces);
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
    const loaded = this.#loaded && this.#spaces.known;
    return {
      state: loaded ? { status: "ready", tree: shown.tree, complete } : loading,
      loaded,
      spaces: this.#spaces.list,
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
    const seeded = this.#spaces.seed(spaces);
    if (tree === undefined && !seeded) return;
    if (tree !== undefined) {
      this.#base = patchTree(buildTree(tree.pages), [...this.#base.byId.values()], []);
      this.#loaded = true;
      this.#complete = tree.complete;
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
    this.#spaces.forgetQuestions();
    this.#held.clear();
    this.#giveUp();
    this.#loading = null;
  }

  /** Gives a reading up that is on its way: its answer is not waited for any more. */
  #giveUp(): void {
    clearTimeout(this.#loading?.deadline);
    this.#loading?.stop.abort();
  }

  /**
   * Reads the whole tree and the spaces anew, now: after `ready`, when the connection is new and
   * whatever was asked over the old one is not believed any more. A reading that is on its way is
   * given up. What is read `alongside` is waited for too, so that it changes on screen in the
   * same step.
   */
  reload = (alongside: Promise<unknown> | null = null): void => {
    this.#halted = false;
    this.#giveUp();
    this.#tickets.touchAll(null);
    void this.#load(alongside);
  };

  /**
   * Much has changed, or what the reader may open: the tree is read again. A reading that is on
   * its way is finished and shown first, and then the tree is read once more. Giving it up would
   * let changes that come faster than a reading takes keep the tree from ever being read, with
   * what was taken away still on screen. Every request has a time limit, so a reading that gets
   * no answer does not hold this up for long.
   */
  changedMuch(alongside: Promise<unknown> | null = null): void {
    const loading = this.#loading;
    if (loading === null) {
      this.reload(alongside);
      return;
    }
    this.#tickets.touchAll(loading.ticket);
    loading.again = [...(loading.again ?? []), alongside];
    // A reading may take as long as the line needs, but not once what is on screen may show
    // what was taken away: from now it has `PATIENCE` to finish, and is then given up for a
    // new one.
    loading.deadline ??= setTimeout(() => {
      if (this.#loading === loading) this.reload(allOf(loading.again ?? []));
    }, PATIENCE);
  }

  /** The spaces changed, and nothing else: asks for them. */
  spacesChanged(): void {
    if (this.#halted) return;
    this.#spaces.readAgain().then(
      (isShown) => {
        if (isShown) this.#changed();
      },
      (error: unknown) => {
        this.#recover(error);
        this.#changed();
      },
    );
  }

  /** These pages changed: asks for them. */
  changed(ids: readonly PageId[]): void {
    this.#refresh(ids, null);
  }

  /**
   * A screen shows this page, so the tree holds it and the pages above it until the result is
   * called, also a row of a database, which no reading of the tree brings. They are asked for.
   */
  want(id: PageId): () => void {
    this.#ask(this.#wanted.add(id, this.#base));
    return () => {
      const rows = this.#wanted.drop(id, this.#base);
      if (rows.length === 0) return;
      this.#base = patchTree(this.#base, [], rows);
      this.#hooks.saved();
      this.#changed();
    };
  }

  /** Asks for pages that a screen needs and that no reading of the tree brings. */
  #ask(ids: readonly PageId[] = this.#wanted.missing(this.#base)): void {
    if (this.#loaded && ids.length > 0) this.#refresh(ids, null, "show");
  }

  /** These pages are gone for the reader, at once and without a question. */
  removed(ids: readonly PageId[]): void {
    this.#tickets.touch(ids);
    this.#held.forget(ids);
    this.#patch([], ids);
    this.#changed();
  }

  /** Shows a change the person just made. `settle` or `fail` ends it. */
  begin(op: PendingOp): void {
    this.#held.begin(op);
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
    this.#patch(this.#held.release(op, []), []);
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
    const held = this.#held.release(op, ids);
    if (!ids.every((id) => ticket.fresh(id))) {
      this.#patch(held, []);
      this.#refresh(ids, () => this.#drop(op), "show");
      this.#changed();
      return;
    }
    this.#tickets.touch(ids);
    this.#patch([...held, ...changed], removed);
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
    if (changed.length === 0 && removed.length === 0) return;
    const gone = removed.filter((id) => this.#base.byId.has(id));
    const come = changed.flatMap(({ id }) => (this.#base.byId.has(id) ? [] : [id]));
    this.#base = patchTree(this.#base, changed, removed);
    if (gone.length > 0) this.#hooks.gone(gone);
    if (come.length > 0) this.#hooks.appeared(come);
    this.#hooks.saved();
  }

  /** Asks for pages, and runs `then` in the same step in which the answer is shown, or fails. */
  #refresh(ids: readonly PageId[], then: (() => void) | null, unknown: Unknown = "hold"): void {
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
      (pages) => end(() => this.#land(ticket, ids, pages, unknown)),
      (error: unknown) => end(() => this.#recover(error)),
    );
  }

  /** The answer about `ids`: a page that is missing from it is gone for the reader. */
  #land(ticket: Ticket, ids: readonly PageId[], pages: readonly PageNode[], unknown: Unknown) {
    const found = new Map(this.#wanted.sift(pages, this.#base).map((page) => [page.id, page]));
    const fresh = ids.filter((id) => ticket.fresh(id));
    const here = fresh.flatMap((id) => found.get(id) ?? []);
    const shown =
      unknown === "show" ? here : this.#held.sift(here, (id) => this.#base.byId.has(id));
    const gone = fresh.filter((id) => !found.has(id));
    this.#patch(shown, gone);
    // A page that came may be below a row, which is asked for in its turn.
    this.#ask();
  }

  async #load(alongside: Promise<unknown> | null): Promise<void> {
    const loading: Loading = {
      ticket: this.#tickets.open(),
      again: null,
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
        readTree(this.#source, loading.stop.signal, { between: this.#between }),
        this.#spaces.read(),
        alongside,
      ]);
      read = { tree, spaces };
    } catch (error) {
      failure = error;
    }
    this.#tickets.close(loading.ticket);
    clearTimeout(loading.deadline);
    // Given up for a newer reading, or halted: the newer one, or the next `ready`, has the word.
    if (loading.stop.signal.aborted) return;
    this.#loading = null;
    if (read === null) this.#recover(failure);
    else {
      if (read.spaces !== null) this.#spaces.show(read.spaces);
      this.#swap(loading, read.tree.pages, read.tree.complete);
    }
    this.#changed();
  }

  /**
   * A part of the tree could not be read. It is asked for again later, unless the session or the
   * workspace is gone, and the screen says meanwhile that the pages could not be loaded.
   */
  #between = (failures: number, error: unknown): Promise<void> => {
    if (!isWorthAnotherTry(error)) return Promise.reject(asError(error));
    this.#failed = true;
    this.#changed();
    return new Promise((resolve) => {
      this.#retry(resolve, failures);
    });
  };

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
    // A row that is open is in no reading of the tree: it stays, and is asked for again.
    const rows = this.#wanted.keep(byId, this.#base);
    const gone = [...this.#base.byId.keys()].filter((id) => !byId.has(id));
    const come = this.#loaded ? [...byId.keys()].filter((id) => !this.#base.byId.has(id)) : [];
    // A page that was held back and heard of again while the parts were read is not in `byId`
    // (the tree does not have it yet), and must not be lost: it stays held.
    this.#held.keepOnly(loading.ticket.stale);
    this.#base = buildTree(byId.values());
    this.#loaded = true;
    this.#complete = complete;
    this.#failed = false;
    this.#failures = 0;
    if (gone.length > 0) this.#hooks.gone(gone);
    if (come.length > 0) this.#hooks.appeared(come);
    this.#hooks.saved();
    if (loading.again !== null) this.reload(allOf(loading.again));
    else this.#ask(rows);
  }

  /**
   * After a request that failed, the tree may lack a change, and nothing else would bring it: the
   * whole tree is read again, later. Not when the session or the workspace is gone, which ends
   * the socket too. `ready` follows the next sign-in.
   */
  #recover(error: unknown): void {
    if (this.#halted) return;
    this.#failed = true;
    if (!isWorthAnotherTry(error)) return;
    this.#failures += 1;
    this.#retry(this.reload, this.#failures);
  }
}
