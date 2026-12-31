import * as Y from "yjs";

import { elapsed } from "@/lib/elapsed";

import { copyId, createRandomId, type CreateId } from "../schema/ids";
import type { Beside, Found } from "./beside";
import { Copies } from "./copies";
import { type Meaning, readMeaning, type Write } from "./edits";
import { deleteSpans, hasChanged, wasThereBefore } from "./changes";
import { Halves } from "./halves";
import { units } from "./inlineContent";
import { lastAttribute, nameOf } from "./inlinePieces";
import { type Joined, joinTexts } from "./joinTexts";
import { Lineage } from "./lineage";
import { collectLostContent, type DeleteSet, type LostRun } from "./lostContent";
import { blockId, blocksOf, isInside, removeBlock } from "./blocks";
import { fromHeldText, type HeldText, placeRuns, type PutBack, toHeldText } from "./rescue";
import { judge, type Outcome, type Reverted, type Step, uselessBlocks } from "./undone";
import { type Heard, readHeard, Received } from "./received";
import { restoreBlocks } from "./restoreBlock";
import type { Link } from "./spans";
import { LeftBehind, ownSpans } from "./leftBehind";

/** What was put right after an undo, and the text that came back only then. */
export type Undone = Outcome & { born: PutBack[] };

/** Marks the guard's own changes. They are ordinary edits, and have to be sent like any other. */
export const mergeGuardOrigin = { name: "mergeGuard" };

/** Sees every change, and has the guard `learn` from it in the middle of that. */
export interface Tracker {
  observe: (transaction: Y.Transaction, heard: readonly Heard[], learn: () => void) => void;
}

export interface MergeGuardOptions {
  createId?: CreateId;
  /** Milliseconds, that only go forward. */
  now?: () => number;
}

/**
 * Repairs what Yjs cannot express. Moving a block (or joining it, or turning it into code) deletes
 * it and inserts a copy. So text that somebody types into the original meanwhile is deleted unseen,
 * and two people who move the same block leave two copies, which `Copies` resolves.
 *
 * An update lists exactly the ids its author deleted. Anything else that dies with the block was never
 * seen by them, so it is put into the copy, or into a new block if there is none. Everybody rescues
 * their own text. The server does it for whoever is away, always in a new block. Text that is still alive, but
 * was left behind where the text around it has moved away, follows that: see `LeftBehind`.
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
  private readonly leftBehind: LeftBehind;
  private blocksChanged = false;
  private readonly listeners = new Set<(putBack: readonly PutBack[]) => void>();
  private readonly watchers = new Set<() => () => void>();
  private readonly settling = new Set<() => void>();
  private readonly copies: Copies;
  private readonly lineage: Lineage;
  private readonly received: Received;
  private tracker: Tracker | null = null;
  private readonly halves: Halves;
  private write: Write | null = null;
  /** The updates that are being applied. */
  private heard: readonly Heard[] = [];
  private edit: Meaning | null = null;
  private joined: Joined[] = [];
  private undoing: ((transaction: Y.Transaction) => Reverted | null) | null = null;
  private undone: Undone | null = null;
  /** How many changes of this client the document has reported, repairs included. */
  private changes = 0;
  /** The blocks that came with a click on an empty page. */
  private readonly unasked = new Set<string>();

  constructor(
    fragment: Y.XmlFragment,
    { createId = createRandomId, now = elapsed }: MergeGuardOptions = {},
  ) {
    if (!fragment.doc) throw new Error("The fragment must belong to a document");
    this.doc = fragment.doc;
    this.fragment = fragment;
    this.createId = createId;
    const changes = () => this.changes;
    this.lineage = new Lineage(fragment);
    this.copies = new Copies(fragment, this.lineage, changes);
    this.received = new Received(fragment, this.lineage);
    this.halves = new Halves(fragment, this.lineage, changes);
    this.leftBehind = new LeftBehind(fragment, this.lineage, now);
    // An undo of Yjs 13.6 fails when it comes to a block it has restored before and that Yjs has cleared
    // since somebody else deleted it. This keeps only what is deleted while the page is open.
    this.doc.gc = false;
    // Before anybody looks at the page: it is drawn once, and nothing else has touched it yet.
    this.doc.on("beforeObserverCalls", (transaction: Y.Transaction) => {
      this.undone = this.settleUndo(transaction);
      const joined = joinTexts(transaction, mergeGuardOrigin);
      this.link(joined.flatMap(({ copies }) => copies));
      this.joined.push(...joined);
    });
    this.doc.on("afterTransaction", (transaction: Y.Transaction) => {
      this.edit = this.write ? readMeaning(transaction, this.write, this.lineage) : null;
      if (transaction.meta.get("addToHistory") === false) {
        for (const name of this.edit?.added.blocks ?? []) this.unasked.add(name);
      }
      if (this.edit) {
        this.copies.drop(this.edit.removed.blocks);
        this.halves.note(transaction, this.edit.removed.text);
      }
      this.write = null;
      const learn = () => this.received.observe(transaction, this.heard);
      if (this.tracker) this.tracker.observe(transaction, this.heard, learn);
      else learn();
    });
    this.doc.on("update", (_update, _origin, _doc, { local }: Y.Transaction) => {
      if (!local) return;
      this.changes += 1;
      this.leftBehind.wrote();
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

  /**
   * Calls back when changes from outside are on the page and it is known which text of them is a copy
   * of which, and what had to be put right is. Returns how to stop that.
   */
  onSettled(listener: () => void): () => void {
    this.settling.add(listener);
    return () => this.settling.delete(listener);
  }

  /** Several updates in one transaction: a replay is drawn once and costs one repair. */
  applyBatch(updates: readonly Uint8Array[], origin: unknown): void {
    const finish = Array.from(this.watchers, (watch) => watch());
    this.hear(updates, () => {
      const named = Y.mergeDeleteSets(this.heard.map((one) => one.named));
      const inspect = (transaction: Y.Transaction) => this.inspect(transaction, named);
      this.doc.on("afterTransaction", inspect);
      try {
        this.apply(updates, origin);
      } finally {
        this.doc.off("afterTransaction", inspect);
      }
    });
    this.repair();
    for (const done of finish) done();
    this.settle();
  }

  /**
   * The same for somebody who may not change the page. A repair is an edit, so they make none. They
   * learn all the same which text is a copy of which, to follow what they have marked.
   */
  applyOnly(updates: readonly Uint8Array[], origin: unknown): void {
    this.hear(updates, () => this.apply(updates, origin));
    this.settle();
  }

  private settle(): void {
    for (const listener of this.settling) listener();
  }

  /** While `act` applies them it is known what each of the updates says. */
  private hear(updates: readonly Uint8Array[], act: () => void): void {
    this.heard = updates.map((update) => readHeard(update, this.doc.clientID));
    try {
      act();
    } finally {
      this.heard = [];
    }
  }

  private apply(updates: readonly Uint8Array[], origin: unknown): void {
    const all = () => updates.forEach((update) => Y.applyUpdate(this.doc, update, origin));
    Y.transact(this.doc, all, origin, false);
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

  /** Where the letters are now that were around a place, in the block with this name if they are there twice. */
  readonly find = (beside: Beside, name: string | null): Found | null =>
    this.leftBehind.find(beside, name);

  /** From now on somebody else learns with the guard where text goes. There is one of these. */
  track<Kind extends Tracker>(make: (body: Y.XmlFragment, lineage: Lineage) => Kind): Kind {
    const tracker = make(this.fragment, this.lineage);
    this.tracker = tracker;
    return tracker;
  }

  /** What somebody has just done in the editor. To be asked in `afterTransaction`. */
  get lastEdit(): Meaning | null {
    return this.edit;
  }

  /** The texts that were joined since the last call. */
  takeJoined(): Joined[] {
    const { joined } = this;
    this.joined = [];
    return joined;
  }

  /** The change that is being made is what somebody did in the editor. */
  expect(write: Write): void {
    this.write = write;
  }

  /** `revertedBy` tells what an undo or a redo reverts. Returns how to stop asking. */
  watchUndo(revertedBy: (transaction: Y.Transaction) => Reverted | null): () => void {
    this.undoing = revertedBy;
    return () => {
      this.undoing = null;
    };
  }

  /** What had to be put right after the undo or the redo that has just been made. */
  get lastUndo(): Undone | null {
    return this.undone;
  }

  private settleUndo(transaction: Y.Transaction): Undone | null {
    this.observeUndo(transaction);
    const reverted = this.undoing?.(transaction);
    if (!reverted) return null;
    const undone = this.afterUndo({ ...reverted, transaction });
    this.halves.noteUndo(transaction, reverted.takes.text);
    return undone;
  }

  /**
   * After an undo or a redo, in `beforeObserverCalls`. It can remove what somebody else still needs, or the
   * last copy of something that was only moved, restore what others have moved or deleted since, and
   * leave a block without an id for what they put into it. Also returns the text that came back only now.
   */
  afterUndo(step: Step): Undone {
    const outcome = judge(step, this.fragment, this.lineage);
    const { blocks, runs, unborn, unwanted } = outcome;
    const wasThere = (item: Y.Item) => wasThereBefore(step.transaction, item);
    const born: PutBack[] = [];
    this.doc.transact((transaction) => {
      deleteSpans(transaction, unwanted);
      for (const block of uselessBlocks(step, this.fragment)) removeBlock(block);
      restoreBlocks(this.fragment, blocks, wasThere);
      // The cells of a table are back with it.
      const back = new Set<unknown>(blocks);
      const missing = runs.filter(({ container }) => !isInside(container, back));
      // The server does not know of these, and has put back nothing of them.
      const unknown = (run: LostRun) => ({ ...run, client: null });
      this.place(missing.map(unknown));
      born.push(...this.place(unborn.map(unknown)));
      for (const block of blocksOf(this.fragment)) this.name(block);
      this.dropUnasked();
      this.copies.drop(step.takes.blocks);
      this.copies.resolve();
    }, mergeGuardOrigin);
    return { ...outcome, born };
  }

  /** An undo takes the id with the block, but leaves the block when others wrote in it. */
  private name(block: Y.XmlElement): void {
    if (blockId(block) !== null) return;
    const [name, id] = [nameOf(block), block._item?.id];
    block.setAttribute("id", name !== null && id ? copyId(name, id) : this.createId());
  }

  /** An empty line that nobody has asked for is of no use when a redo brings the page back. */
  private dropUnasked(): void {
    const blocks = blocksOf(this.fragment);
    const isUnused = (block: Y.XmlElement) =>
      this.unasked.has(blockId(block) ?? "") &&
      units(block).length === 0 &&
      (lastAttribute(block, "kind") ?? "paragraph") === "paragraph";
    const unused = blocks.length > 1 ? blocks.find(isUnused) : undefined;
    if (unused) removeBlock(unused);
  }

  /** Puts text back, and remembers of what it is a copy. */
  private place(runs: readonly LostRun[]): PutBack[] {
    const putBack = placeRuns(this.fragment, runs, this.createId, this.leftBehind);
    this.link(putBack.flatMap(({ links }) => links));
    return putBack;
  }

  private link(links: readonly Link[]): void {
    for (const { from, to } of links) this.lineage.add(from, to);
  }

  private observeUndo(transaction: Y.Transaction): void {
    const manager: unknown = transaction.origin;
    const undone = manager instanceof Y.UndoManager ? manager.currStackItem : null;
    if (undone) this.lineage.observeUndo(transaction, undone.deletions);
  }

  /**
   * To be called whenever changes of this client are stored. `except`: how many of those that the
   * document has reported still are not, which are the last ones.
   */
  stored({ except = 0 } = {}): void {
    const stored = this.changes - except;
    this.copies.forget(stored);
    this.halves.forget(stored);
    this.leftBehind.forget(stored);
  }

  private inspect(transaction: Y.Transaction, explicit: DeleteSet): void {
    if (transaction.local) return;
    this.blocksChanged ||= hasChanged(transaction, this.fragment);
    this.leftBehind.observe(transaction, this.heard);
    this.lost.push(
      ...collectLostContent({
        transaction,
        explicit,
        fragment: this.fragment,
        // Everybody rescues their own text, so that nothing is rescued twice.
        isOurs: (client) => client === this.doc.clientID,
      }),
      ...this.halves.lostIn(transaction, explicit),
    );
  }

  private rescue(runs: readonly LostRun[]): void {
    const isOwn = ({ client }: LostRun) => client === this.doc.clientID;
    // Text of a document that this one replaced has clocks of another client.
    const others = runs.filter((run) => !isOwn(run));
    this.place(others);
    this.tell(this.place(runs.filter(isOwn)));
  }

  private tell(putBack: readonly PutBack[]): void {
    if (putBack.length > 0) for (const listener of this.listeners) listener(putBack);
  }

  private repair(): void {
    // While a change is held back only half of a move is visible: the original may be gone with the
    // copy still to come, or the copy there with the original not deleted yet.
    if (this.isWaiting()) return;
    const behind = this.leftBehind.take();
    if (this.lost.length > 0 || behind.length > 0 || this.blocksChanged) this.put(behind);
    this.leftBehind.settled();
  }

  private put(behind: readonly LostRun[]): void {
    this.doc.transact((transaction) => {
      deleteSpans(transaction, behind.flatMap(ownSpans));
      // It was never gone from the page, so the server waits for nothing.
      this.tell(this.place(behind).map((one) => ({ ...one, clocks: [] })));
      this.rescue(this.lost);
      this.copies.resolve();
    }, mergeGuardOrigin);
    this.lost = [];
    this.blocksChanged = false;
  }
}
