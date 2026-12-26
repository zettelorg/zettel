import type * as Y from "yjs";

import type { PageId } from "@/api/types";

import { bodyOf } from "../collab/body";
import { type CopyOffer, textToOffer, unsentIn, type UnsentText } from "./copy-offer";
import { givesUp } from "./given-up";
import type { OfferReason } from "./machine";

export interface OfferHost {
  page: PageId;
  /** The document that the socket fills. */
  doc: () => Y.Doc;
  /** Its own changes that are not stored, oldest first. */
  updates: () => Uint8Array[];
  /** Another number whenever those, or the text around them, may have changed. */
  revision: () => number;
  /** Shows text for copying until the person closes it. */
  offer: (offer: Omit<CopyOffer, "id">) => void;
}

/**
 * What of a page view is on screen for copying. Every letter that was typed and is not stored is
 * either in a document that still sends, or in an offer that shows what is unsent now: an offer for
 * a document that stays follows it, and one for a document that is given up keeps its words for good.
 */
export class Offering {
  private readonly host: OfferHost;
  /** The document that was given up last, why, and which of its changes were not stored then. */
  private given: { doc: Y.Doc; why: OfferReason; updates: Uint8Array[] } | null = null;
  /** Why the unsent changes of the document are on offer while it stays, if they are. */
  private following: OfferReason | null = null;
  /** The revision that the offer was last made at: reading a long page at every key is too much. */
  private madeAt = -1;

  constructor(host: OfferHost) {
    this.host = host;
  }

  /** What of the document is not stored, in words, or `null` when everything is. */
  get unsent(): UnsentText | null {
    const updates = this.host.updates();
    return updates.length === 0 ? null : unsentIn(bodyOf(this.host.doc()), updates);
  }

  /** Whether the document that is about to go has its unsent changes in an offer that stays. */
  get isKept(): boolean {
    return this.given?.doc === this.host.doc();
  }

  /** Whether an offer follows what the document has unsent. */
  get isFollowing(): boolean {
    return this.following !== null;
  }

  private offerOf(doc: Y.Doc, why: OfferReason, updates: readonly Uint8Array[]) {
    const unsent = textToOffer(bodyOf(doc), why, updates);
    return { page: this.host.page, document: doc.clientID, why, ...unsent };
  }

  /**
   * Puts what is unsent on screen, or all of the page when the server was put back under it. The
   * board knows whether just this was shown before, or put away.
   */
  make(why: OfferReason): void {
    const doc = this.host.doc();
    const updates = this.host.updates();
    const kept = givesUp(why);
    if (kept) this.given = { doc, why, updates };
    this.following = kept ? null : why;
    this.madeAt = this.host.revision();
    this.host.offer(this.offerOf(doc, why, updates));
  }

  /** Keeps an offer for a document that stays at what is unsent now: more, less, or nothing. */
  follow(): void {
    if (this.following === null || this.madeAt === this.host.revision()) return;
    if (this.host.updates().length === 0) this.following = null;
    else this.make(this.following);
  }

  /** The document is given up. Whatever was offered of it stays as it is. */
  givenUp(): void {
    this.following = null;
    const doc = this.host.doc();
    // Nothing of it was unsent. What is typed into it from now on would be.
    if (this.given?.doc !== doc) this.given = { doc, why: "started_over", updates: [] };
  }

  /** The offer for the document that was given up last, with what was changed in it after that. */
  withLate(late: readonly Uint8Array[]): Omit<CopyOffer, "id"> | null {
    if (this.given === null) return null;
    const { doc, why, updates } = this.given;
    return this.offerOf(doc, why, [...updates, ...late]);
  }
}
