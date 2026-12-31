import type * as Y from "yjs";

import type { PageId } from "@/api/types";

import { bodyOf } from "../collab/body";
import {
  type CopyOffer,
  textToOffer,
  unsentIn,
  type UnsentLines,
  unsentLinesIn,
  type UnsentText,
  wholeText,
} from "./copy-offer";
import { givesUp } from "./given-up";
import type { OfferReason } from "./machine";
import type { Maker } from "./view";

export interface OfferHost {
  page: PageId;
  /** The document that the socket fills. */
  doc: () => Y.Doc;
  /** Its own changes that are not stored, oldest first. */
  updates: () => Uint8Array[];
  /** Another number whenever those, or the text around them, may have changed. */
  revision: () => number;
  /** Whether text of the page has been on screen in this tab. */
  seen: () => boolean;
  maker: () => Maker;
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
  /** The document whose unsent changes are in an offer that outlives it, and why. */
  private given: { doc: Y.Doc; why: OfferReason } | null = null;
  /** Why the unsent changes of the document are on offer while it stays, if they are. */
  private following: OfferReason | null = null;
  /** The revision that the offer was last made at: reading a long page at every key is too much. */
  private madeAt = -1;
  /** The lines as they were read last, of which document, and at which revision. */
  private read: { doc: Y.Doc; revision: number; lines: UnsentLines | null } | null = null;

  constructor(host: OfferHost) {
    this.host = host;
  }

  /** What of the document is not stored, in words, or `null` when everything is. */
  get unsent(): UnsentText | null {
    const updates = this.host.updates();
    return updates.length === 0 ? null : unsentIn(bodyOf(this.host.doc()), updates);
  }

  /**
   * The words of it line by line, for whoever writes them down. Asked for every few seconds while
   * something is unsent, so the document is read only when something in it has changed.
   */
  get lines(): UnsentLines | null {
    const [doc, revision] = [this.host.doc(), this.host.revision()];
    if (this.read?.doc !== doc || this.read.revision !== revision) {
      const updates = this.host.updates();
      const lines = updates.length === 0 ? null : unsentLinesIn(bodyOf(doc), updates);
      this.read = { doc, revision, lines };
    }
    return this.read.lines;
  }

  /** Whether the document that is about to go has its unsent changes in an offer that stays. */
  get isKept(): boolean {
    return this.given?.doc === this.host.doc();
  }

  /** Whether an offer follows what the document has unsent. */
  get isFollowing(): boolean {
    return this.following !== null;
  }

  /**
   * Puts what is unsent on screen, or all of the page when the server was put back under it. The
   * board knows whether just this was shown before, or put away.
   */
  make(reason: OfferReason): void {
    const doc = this.host.doc();
    const why = reason === "gone" ? this.gone() : reason;
    if (why === null) return;
    const kept = givesUp(why);
    if (kept) this.given = { doc, why };
    this.following = kept ? null : why;
    this.madeAt = this.host.revision();
    const unsent = textToOffer(bodyOf(doc), why, this.host.updates());
    this.host.offer({ page: this.host.page, document: doc.clientID, why, ...unsent });
  }

  /**
   * How a page that is gone is offered. The server says "gone" also of a page that the person may
   * not read any more, so all of its text is only for whoever made it. Of anybody else's page the
   * unsent words are offered and no more, as when it may not be read.
   *
   * Of an own page: with something that was never saved, as that. Else as text that was saved, and
   * only if it has been on screen here: nobody is shown a page out of nowhere. It need not be on
   * screen now. A request may have found no page a moment before the socket did, and the page view
   * is gone by then.
   */
  private gone(): OfferReason | null {
    const isUnsent = this.host.updates().length > 0;
    if (this.host.maker() !== "me") return isUnsent ? "gone" : null;
    if (isUnsent) return "gone_own";
    return this.host.seen() && wholeText(bodyOf(this.host.doc())) !== "" ? "gone_saved" : null;
  }

  /** Keeps an offer for a document that stays at what is unsent now: more, less, or nothing. */
  follow(): void {
    if (this.following === null || this.madeAt === this.host.revision()) return;
    if (this.host.updates().length === 0) this.following = null;
    else this.make(this.following);
  }

  /** The document is given up. Whatever was offered of it stays as it is. Says why it was. */
  givenUp(): OfferReason {
    this.following = null;
    // Without unsent changes nothing was offered, and nothing says more than that it started over.
    return this.isKept && this.given ? this.given.why : "started_over";
  }
}
