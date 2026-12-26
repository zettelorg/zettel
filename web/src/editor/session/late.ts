import type * as Y from "yjs";

import { bodyOf } from "../collab/body";
import { type CopyOffer, unsentIn, type UnsentText } from "./copy-offer";

/** How long a document that was given up still takes typing, for the one after it. */
export const HOLD_MS = 1000;

/** A key that writes, with what was held down with it. */
export interface Key {
  key: string;
  code: string;
  shiftKey: boolean;
  altKey: boolean;
}

export interface LateHost {
  /** The offer for the document that was given up last, with these changes that came after. */
  offerOf: (late: readonly Uint8Array[]) => Omit<CopyOffer, "id"> | null;
  show: (offer: Omit<CopyOffer, "id">) => void;
  /** The words that the document of now has unsent. */
  unsent: () => string;
  changed: () => void;
}

type Holding =
  | { is: "idle" }
  /**
   * The document on screen was given up a moment ago and still takes typing. `keys` is `null` once
   * something was done to it that cannot be typed again: a caret moved, a word composed, a paste.
   */
  | { is: "open"; doc: Y.Doc; updates: Uint8Array[]; keys: Key[] | null }
  /** The next document has its text. What was typed is about to be typed into it. */
  | { is: "waiting"; text: string; keys: readonly Key[]; offer: () => void };

/**
 * What somebody types in the moment after their document was given up, before the next one has its
 * text. It goes into the old document, where they see it, so the focus never leaves the text and no
 * key is caught anywhere. Then the same keys are typed into the next document. Whatever does not get
 * there that way is put on offer: when the moment is over, when it was more than plain typing, and
 * when the next document does not read the same after it. Until then it counts as unsaved work.
 */
export class Late {
  private readonly host: LateHost;
  private state: Holding = { is: "idle" };
  private timer: ReturnType<typeof setTimeout> | undefined;

  constructor(host: LateHost) {
    this.host = host;
  }

  /** `doc` was given up, stays on screen, and took typing until now. */
  begin(doc: Y.Doc): void {
    // Given up twice in a row: the same document is on screen, and its moment goes on.
    if (this.state.is === "open") return;
    this.end();
    this.state = { is: "open", doc, updates: [], keys: [] };
    this.wait();
  }

  /** Whether the document on screen was given up and still takes typing. */
  get isOpen(): boolean {
    return this.state.is === "open";
  }

  /** What was typed late and is in no document that sends and in no offer, or `null`. */
  get unsent(): UnsentText | null {
    const { state } = this;
    if (state.is === "waiting") return { text: state.text, others: 0 };
    if (state.is === "idle" || state.updates.length === 0) return null;
    return unsentIn(bodyOf(state.doc), state.updates);
  }

  /** A change was made in a document that is not the current one. */
  edit(doc: Y.Doc, update: Uint8Array): void {
    if (this.state.is !== "open" || this.state.doc !== doc) return;
    this.state.updates.push(update);
    this.host.changed();
  }

  /** A key that writes was pressed in the text. */
  key(key: Key): void {
    if (this.state.is === "open") this.state.keys?.push(key);
  }

  /** Something happened in the text that cannot be typed again. */
  unclear(): void {
    if (this.state.is === "open") this.state.keys = null;
  }

  /** The next document has its text, and the old one is about to go. */
  ready(): void {
    if (this.state.is !== "open") return;
    const { doc, updates, keys } = this.state;
    const offer = this.offerFor(updates);
    if (keys === null || updates.length === 0) {
      this.rest();
      offer();
      return;
    }
    this.state = { is: "waiting", text: unsentIn(bodyOf(doc), updates).text, keys, offer };
    this.wait();
  }

  /** The keys to type into the document of now, or `null` when there are none. */
  take(): readonly Key[] | null {
    return this.state.is === "waiting" ? this.state.keys : null;
  }

  /** The keys were typed. If the document does not read as the old one did, the words are offered. */
  typed(): void {
    if (this.state.is !== "waiting") return;
    const { text, offer } = this.state;
    this.rest();
    if (this.host.unsent() !== text) offer();
  }

  /** The moment is over. What is still here goes on offer. */
  private end(): void {
    const { state } = this;
    this.rest();
    if (state.is === "open") this.offerFor(state.updates)();
    if (state.is === "waiting") state.offer();
    if (state.is !== "idle") this.host.changed();
  }

  /** Shows these late changes with what was on offer of their document before. Read now. */
  private offerFor(updates: readonly Uint8Array[]): () => void {
    const offer = updates.length === 0 ? null : this.host.offerOf(updates);
    return () => {
      if (offer !== null) this.host.show(offer);
    };
  }

  private wait(): void {
    clearTimeout(this.timer);
    this.timer = setTimeout(() => this.end(), HOLD_MS);
  }

  private rest(): void {
    clearTimeout(this.timer);
    this.state = { is: "idle" };
  }

  close(): void {
    clearTimeout(this.timer);
  }
}
