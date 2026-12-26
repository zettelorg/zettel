import type * as Y from "yjs";

import type { PageId } from "@/api/types";

import { bodyOf } from "../collab/body";
import { type CopyOffer, givesUp, textToOffer, unsentIn, type UnsentText } from "./copy-offer";
import type { OfferReason } from "./machine";

export interface OfferHost {
  page: PageId;
  /** The document that the socket fills. */
  doc: () => Y.Doc;
  /** Its own changes that are not stored, oldest first. */
  updates: () => Uint8Array[];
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
  /** The document whose unsent changes are in an offer that outlives it. */
  private keptAt: Y.Doc | null = null;
  /** Why the unsent changes of the document are on offer while it stays, and as which words. */
  private shown: { why: OfferReason; text: string } | null = null;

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
    return this.keptAt === this.host.doc();
  }

  get isShown(): boolean {
    return this.shown !== null;
  }

  /** Puts what is unsent on screen, or all of the page when the server was put back under it. */
  make(why: OfferReason): void {
    const doc = this.host.doc();
    const kept = givesUp(why);
    const unsent = textToOffer(bodyOf(doc), why, this.host.updates());
    // The same words for the same reason are on screen already, or were put away by the person.
    if (!kept && this.shown?.why === why && this.shown.text === unsent.text) return;
    if (kept) this.keptAt = doc;
    this.shown = kept ? null : { why, text: unsent.text };
    this.host.offer({ page: this.host.page, document: doc.clientID, why, kept, ...unsent });
  }

  /** Keeps an offer for a document that stays at what is unsent now: more, less, or nothing. */
  follow(): void {
    if (this.shown === null) return;
    const { unsent } = this;
    if (unsent === null) this.shown = null;
    else if (unsent.text !== this.shown.text) this.make(this.shown.why);
  }

  /** The document was given up. Whatever was offered of it stays as it is. */
  givenUp(): void {
    this.shown = null;
  }
}
