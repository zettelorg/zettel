import type * as Y from "yjs";

import type { PageId } from "@/api/types";

import { bodyOf } from "../collab/body";
import {
  blockTexts,
  type CopyOffer,
  movedIn,
  textToOffer,
  unsentIn,
  type UnsentText,
} from "./copy-offer";
import type { OfferReason } from "./machine";

/** How long a document that was given up still takes typing. */
export const HOLD_MS = 1000;

export interface LateHost {
  page: PageId;
  /** Shows text for copying until the person closes it. */
  offer: (offer: Omit<CopyOffer, "id">) => void;
  changed: () => void;
}

/** The document that was given up and is still on screen, with everything it says of itself. */
interface Held {
  doc: Y.Doc;
  /** Why it was given up, which is what its offer says. */
  why: OfferReason;
  /** Its changes that were not stored when it was given up. */
  before: readonly Uint8Array[];
  /** How its blocks read then: one that is only moved since has nothing new in it. */
  texts: ReadonlyMap<string, string>;
  /** Those made in it since. */
  late: Uint8Array[];
}

/**
 * What somebody types in the moment after their document was given up, before the next one has its
 * text. It goes into the old document, where they see it, so the focus never leaves the text and no
 * key is caught anywhere. When the moment is over, by whatever end, all of it goes on offer, as one
 * offer with what that document had unsent before. Nothing is typed again for anybody: where the
 * words belong in the next document, only the person knows. Until then they count as unsaved work.
 *
 * It keeps the document, the reason and the changes from its own beginning. Whatever is given up
 * after that is another document, which nobody has seen.
 */
export class Late {
  private readonly host: LateHost;
  private held: Held | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;

  constructor(host: LateHost) {
    this.host = host;
  }

  /** `doc` was given up for `why`, stays on screen, and took typing until now. */
  begin(doc: Y.Doc, why: OfferReason, before: readonly Uint8Array[]): void {
    // Given up twice in a row: the same document is on screen, and its moment goes on.
    if (this.held !== null) return;
    this.held = { doc, why, before, texts: blockTexts(bodyOf(doc)), late: [] };
    this.timer = setTimeout(() => this.end(), HOLD_MS);
  }

  /** Whether the document on screen was given up and still takes typing. */
  get isOpen(): boolean {
    return this.held !== null;
  }

  /** What was typed late and is in no document that sends and in no offer yet, or `null`. */
  get unsent(): UnsentText | null {
    const { held } = this;
    if (held === null || held.late.length === 0) return null;
    return unsentIn(bodyOf(held.doc), held.late, this.moved(held));
  }

  /** A change was made in a document that is not the current one. */
  edit(doc: Y.Doc, update: Uint8Array): void {
    if (this.held?.doc !== doc) return;
    this.held.late.push(update);
    this.host.changed();
  }

  /** The moment is over. Call it while the document can still be read. */
  end(): void {
    const { held } = this;
    if (held === null) return;
    this.close();
    const { doc, why, before, late } = held;
    if (late.length > 0) {
      const unsent = textToOffer(bodyOf(doc), why, [...before, ...late], this.moved(held));
      this.host.offer({ page: this.host.page, document: doc.clientID, why, ...unsent });
    }
    this.host.changed();
  }

  /**
   * The blocks that were only moved since, which have nothing new in them. None when the document
   * had unsent changes before: a block that is written anew by a move holds those words too, and
   * they are nowhere but in the offer.
   */
  private moved({ doc, before, texts, late }: Held) {
    return before.length > 0 ? undefined : movedIn(bodyOf(doc), late, texts);
  }

  /** Forgets everything, without a word. */
  close(): void {
    clearTimeout(this.timer);
    this.held = null;
  }
}
