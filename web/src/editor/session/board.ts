import type { PageId, PresentPerson } from "@/api/types";

import type { CopyOffer, UnsentText } from "./copy-offer";
import type { OfferReason } from "./machine";
import type { SaveState } from "./save-state";

/**
 * What the open pages say about themselves, for whoever draws it. It holds words and no documents, and
 * needs nothing of the editor's code: a screen can ask it before that code is loaded.
 */

/** A page's own word on its changes, and who else has it open. */
export interface PageNews {
  save: SaveState;
  present: readonly PresentPerson[];
}

/** Changes of a page that would be gone with the pages if they were closed now. */
export interface UnsentPage extends UnsentText {
  page: PageId;
}

/** How much a tab has that would be gone with its pages. */
export interface UnsavedWork {
  /** Pages with changes that the server has not stored. */
  pages: number;
  /** Files that are on their way to the server. */
  uploads: number;
}

export const NO_WORK: UnsavedWork = { pages: 0, uploads: 0 };

export const isNoWork = ({ pages, uploads }: UnsavedWork): boolean => pages + uploads === 0;

/**
 * The wait before the pages are closed while something is not saved, here or in another tab. It ends
 * by itself when everything is, and the person can end it either way before that.
 */
export interface Leaving {
  /** The changes of this tab that are not saved, for copying. */
  unsent: readonly UnsentPage[];
  /** Files of this tab that are on their way. */
  uploads: number;
  /** What the other tabs of this browser say they have. */
  elsewhere: UnsavedWork;
  /** `true`: close the pages and lose what is not saved. `false`: keep everything open. */
  decide: (leave: boolean) => void;
}

/** The person chose to keep the pages open, because of changes that are not saved. */
export class KeptOpen extends Error {
  constructor() {
    super("The pages stay open: they have changes that are not saved");
    this.name = "KeptOpen";
  }
}

const sameUnsent = (a: UnsentText | null, b: UnsentText | null): boolean =>
  a?.text === b?.text && a?.others === b?.others;

/** Whether two states say the same to whoever reads them. */
function sameSave(a: SaveState, b: SaveState): boolean {
  if (a.is === "unsaved" && b.is === "unsaved") return a.why === b.why && a.since === b.since;
  if (a.is === "stopped" && b.is === "stopped")
    return a.why === b.why && sameUnsent(a.unsent, b.unsent);
  return a.is === b.is;
}

/** The reasons after which the document goes on, with the unsent text in it. */
const STILL_IN_THE_TAB: ReadonlySet<OfferReason> = new Set<OfferReason>(["refused", "signed_out"]);

const OPENING: PageNews = { save: { is: "opening" }, present: [] };

const pages = new Map<PageId, PageNews>();
const listeners = new Set<() => void>();
let offers: readonly CopyOffer[] = [];
let leaving: Leaving | null = null;
let made = 0;

function changed(): void {
  for (const listener of [...listeners]) listener();
}

export const board = {
  subscribe: (listener: () => void): (() => void) => {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  },

  /** What a page says. One that is not open says that it is opening. */
  news: (page: PageId): PageNews => pages.get(page) ?? OPENING,

  tell: (page: PageId, { save, present }: PageNews): void => {
    const was = pages.get(page);
    // The same words as before are the same object as before, so that nothing is drawn again.
    const kept = was !== undefined && sameSave(was.save, save) ? was.save : save;
    if (was?.save === kept && was.present === present) return;
    pages.set(page, { save: kept, present });
    changed();
  },

  forget: (page: PageId): void => {
    if (pages.delete(page)) changed();
  },

  /** The text that is on screen for copying, oldest first. */
  offers: (): readonly CopyOffer[] => offers,

  /**
   * Puts unsent text on screen. It stays until the person closes it. An offer for a document that
   * has one on screen already takes its place: it has all that the first one had, for another
   * reason. An offer of a document that was given up since is never replaced.
   */
  offer: (offer: Omit<CopyOffer, "id">): void => {
    made += 1;
    const same = (one: CopyOffer) => one.page === offer.page && one.document === offer.document;
    offers = [...offers.filter((one) => !same(one)), { ...offer, id: made }];
    changed();
  },

  /**
   * Everything of a document is stored after all: an offer that said its text was still in the tab,
   * waiting to be saved, is no longer true and goes. One for a document that was given up stays,
   * since that text is nowhere else.
   */
  stored: (page: PageId, document: number): void => {
    const waited = (one: CopyOffer) =>
      one.page === page && one.document === document && STILL_IN_THE_TAB.has(one.why);
    if (!offers.some(waited)) return;
    offers = offers.filter((one) => !waited(one));
    changed();
  },

  closeOffer: (id: number): void => {
    offers = offers.filter((offer) => offer.id !== id);
    changed();
  },

  leaving: (): Leaving | null => leaving,

  /** Shows the wait before the pages are closed, as it is now, or ends it with `null`. */
  setLeaving: (next: Leaving | null): void => {
    leaving = next;
    changed();
  },

  /** The person at this browser changes: nothing of the last one stays on screen. */
  erase: (): void => {
    pages.clear();
    offers = [];
    leaving?.decide(false);
    changed();
  },
};
