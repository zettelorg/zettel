import * as Y from "yjs";

import { createRandomId, type CreateId } from "../schema/ids";
import { Copies } from "./copies";
import { type Edit, Lineage, noEdit } from "./lineage";
import { collectLostContent, type DeleteSet, type LostRun } from "./lostContent";
import { blockId, blocksOf } from "./blocks";
import { fromHeldText, type HeldText, placeRuns, type PutBack, toHeldText } from "./rescue";
import { collectTaken, type Step, wasAliveBefore } from "./undone";
import { restoreBlock } from "./restoreBlock";

/** Marks the guard's own changes. They are ordinary edits, and have to be sent like any other. */
export const mergeGuardOrigin = { name: "mergeGuard" };

export interface MergeGuardOptions {
  createId?: CreateId;
}

/**
 * Repairs what Yjs cannot express. Moving a block (or joining it, or turning it into code) deletes
 * it and inserts a copy. So text that somebody types into the original meanwhile is deleted unseen,
 * and two people who move the same block leave two copies, which `Copies` resolves.
 *
 * An update lists exactly the ids its author deleted. Anything else that dies with the block was never
 * seen by them, so it is put into the copy, or into a new block if there is none. Everybody rescues
 * their own text. The server does it for whoever is away, always in a new block.
 *
 * Needs the bytes the other client sent. An update that a server encoded again after applying it
 * lists the unseen ids too, and then nothing can be rescued.
 *
 * For people who may edit the page only: a repair is an edit.
 */
export class MergeGuard {
  private readonly doc: Y.Doc;
  private readonly fragment: Y.XmlFragment;
  private readonly createId: CreateId;
  private lost: LostRun[] = [];
  private blocksChanged = false;
  private readonly listeners = new Set<(putBack: readonly PutBack[]) => void>();
  private readonly watchers = new Set<() => () => void>();
  private readonly copies: Copies;
  private readonly lineage: Lineage;
  private edit = noEdit();

  constructor(fragment: Y.XmlFragment, { createId = createRandomId }: MergeGuardOptions = {}) {
    if (!fragment.doc) throw new Error("The fragment must belong to a document");
    this.doc = fragment.doc;
    this.fragment = fragment;
    this.createId = createId;
    this.copies = new Copies(fragment);
    this.lineage = new Lineage(fragment);
    // An undo of Yjs 13.6 fails when it comes to a block it has restored before and that Yjs has cleared
    // since somebody else deleted it. This keeps only what is deleted while the page is open.
    this.doc.gc = false;
    this.doc.on("afterTransaction", (transaction: Y.Transaction) => {
      if (transaction.origin instanceof Y.UndoManager) return;
      this.edit = this.lineage.observe(transaction);
    });
  }

  /** Use this instead of `Y.applyUpdate` for everything that comes from the network. */
  applyUpdate(update: Uint8Array, origin: unknown): void {
    this.applyBatch([update], origin);
  }

  /**
   * Tells what this client typed and the guard has put back. The server keeps the text until it hears
   * that, and puts back itself what is not named. Called before the document reports the update that
   * brings the text. Returns how to stop.
   */
  onPutBack(tell: (putBack: readonly PutBack[]) => void): () => void {
    this.listeners.add(tell);
    return () => this.listeners.delete(tell);
  }

  /**
   * `watch` is called before every change from outside, and what it returns after the change and its
   * repairs. Returns how to stop that.
   */
  aroundChanges(watch: () => () => void): () => void {
    this.watchers.add(watch);
    return () => this.watchers.delete(watch);
  }

  /** Several updates in one transaction: a replay is drawn once and costs one repair. */
  applyBatch(updates: readonly Uint8Array[], origin: unknown): void {
    const finish = Array.from(this.watchers, (watch) => watch());
    const deletions = updates.map((update) => Y.decodeUpdate(update).ds);
    const inspect = (transaction: Y.Transaction) => this.inspect(transaction, deletions);
    this.doc.on("afterTransaction", inspect);
    try {
      const apply = () => updates.forEach((update) => Y.applyUpdate(this.doc, update, origin));
      Y.transact(this.doc, apply, origin, false);
    } finally {
      this.doc.off("afterTransaction", inspect);
    }
    this.repair();
    for (const done of finish) done();
  }

  /** Whether the document holds back a change because another one it needs has not arrived. */
  isWaiting(): boolean {
    const { pendingDs, pendingStructs } = this.doc.store;
    return pendingDs !== null || pendingStructs !== null;
  }

  /**
   * Rescued text that is not in the document yet, because the document is waiting. It exists nowhere
   * else. Whoever gives up this document must keep it and `restore` it in the next one.
   */
  held(): HeldText[] {
    return this.lost.map(toHeldText);
  }

  /** Puts text that another guard held into this document, now or when it stops waiting. */
  restore(held: readonly HeldText[]): void {
    this.lost.push(...held.map((text) => fromHeldText(text, this.fragment)));
    this.repair();
  }

  /** What the change that has just been made was meant to do. To be asked in `afterTransaction`. */
  get lastEdit(): Edit {
    return this.edit;
  }

  /**
   * After an undo or a redo. It can remove what somebody else still needs, or the last copy of
   * something that was only moved, restore a block that others have moved, and leave a block without
   * an id for what they put into it. Returns the text that is back.
   */
  afterUndo(step: Step): LostRun[] {
    const { blocks, runs } = collectTaken(step, this.fragment, this.lineage);
    this.doc.transact(() => {
      for (const block of blocks) {
        restoreBlock(this.fragment, block, (item) => wasAliveBefore(step, item));
      }
      // The cells of a table are back with it. Nobody but this client knows of the rest, so there is
      // nothing of the server's to look for.
      const inTables = (run: LostRun) => blocks.some((block) => isInside(run.container, block));
      for (const run of runs) {
        if (!inTables(run)) this.place([{ ...run, client: null }], run.client);
      }
      for (const block of blocksOf(this.fragment)) {
        if (blockId(block) === null) block.setAttribute("id", this.createId());
      }
      this.copies.resolve();
    }, mergeGuardOrigin);
    return runs;
  }

  /** Puts text back, and remembers of what `author` typed it is the copy. */
  private place(runs: readonly LostRun[], author: number | null): PutBack[] {
    const putBack = placeRuns(this.fragment, runs, this.createId);
    if (author === null) return putBack;
    for (const { original, written } of putBack.flatMap(({ copies }) => copies)) {
      const [[from, len], [to]] = [original, written];
      this.lineage.add(
        { client: author, clock: from, len },
        { client: this.doc.clientID, clock: to, len },
      );
    }
    return putBack;
  }

  /** To be called when everything this client changed so far is stored, its repairs included. */
  allStored(): void {
    this.copies.forget();
  }

  private inspect(transaction: Y.Transaction, deletions: DeleteSet[]): void {
    if (transaction.local) return;
    this.blocksChanged ||= changedTypes(transaction).has(this.fragment);
    const explicit = Y.mergeDeleteSets(deletions);
    this.lost.push(
      ...collectLostContent({
        transaction,
        explicit,
        fragment: this.fragment,
        // Everybody rescues their own text, so that nothing is rescued twice.
        isOurs: (client) => client === this.doc.clientID,
      }),
    );
  }

  private rescue(runs: readonly LostRun[]): void {
    const isOwn = ({ client }: LostRun) => client === this.doc.clientID;
    // Text of a document that this one replaced has clocks of another client.
    placeRuns(
      this.fragment,
      runs.filter((run) => !isOwn(run)),
      this.createId,
    );
    const putBack = this.place(runs.filter(isOwn), this.doc.clientID);
    if (putBack.length > 0) for (const tell of this.listeners) tell(putBack);
  }

  private repair(): void {
    // While a change is held back only half of a move is visible: the original may be gone with the
    // copy still to come, or the copy there with the original not deleted yet.
    if (this.isWaiting() || (this.lost.length === 0 && !this.blocksChanged)) return;
    this.doc.transact(() => {
      this.rescue(this.lost);
      this.copies.resolve();
    }, mergeGuardOrigin);
    this.lost = [];
    this.blocksChanged = false;
  }
}

/** Yjs types the keys more narrowly than what they are looked up with. */
const changedTypes = (transaction: Y.Transaction): ReadonlyMap<unknown, unknown> =>
  transaction.changed;

/** Whether the element is somewhere in the other one, and not that itself. */
function isInside(element: Y.XmlElement | null, outer: Y.XmlElement): boolean {
  let parent = element?.parent ?? null;
  while (parent instanceof Y.XmlElement && parent !== outer) parent = parent.parent;
  return parent === outer;
}
