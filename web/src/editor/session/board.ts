import type { PageId, PresentPerson } from "@/api/types";

import type { CopyOffer, UnsentText } from "./copy-offer";
import { isKept } from "./given-up";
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
  /** Pages with changes that the server has not stored, and texts on offer that are nowhere else. */
  pages: number;
  /** Files that are on their way to the server. */
  uploads: number;
}

export const NO_WORK: UnsavedWork = { pages: 0, uploads: 0 };

export const isNoWork = ({ pages, uploads }: UnsavedWork): boolean => pages + uploads === 0;

/** What the other tabs of the browser have, as far as they say. */
export interface Elsewhere extends UnsavedWork {
  /** Tabs that have something unsaved and do not answer: asleep, or busy. */
  silent: number;
}

export const NOWHERE: Elsewhere = { ...NO_WORK, silent: 0 };

/** What the person is about to do that would take what is unsaved out of the browser. */
export type WayOut = "sign_out" | "sign_in" | "delete_account";

/**
 * The question before everything unsaved goes from the browser, here and in other tabs. While
 * something may still be saved it is a wait that ends by itself; the person can end it either way.
 */
export interface Leaving {
  way: WayOut;
  /**
   * What of this tab is not saved, for copying: changes of open pages, and texts on offer. Nothing
   * for somebody who is about to sign in: it may be another person's.
   */
  unsent: readonly UnsentPage[];
  /** Files of this tab that are on their way. */
  uploads: number;
  elsewhere: Elsewhere;
  /** Whether waiting can help: something is still being sent. */
  waits: boolean;
  /** `true`: go on and lose what is not saved. `false`: keep everything as it is. */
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
  if (a.is === "cut_off" && b.is === "cut_off") return a.why === b.why;
  if (a.is === "stopped" && b.is === "stopped")
    return a.why === b.why && sameUnsent(a.unsent, b.unsent);
  return a.is === b.is;
}

const OPENING: PageNews = { save: { is: "opening" }, present: [] };

const pages = new Map<PageId, PageNews>();
/** What waits outside of the documents, such as a comment on its way, by a name for each. */
const held = new Map<string, UnsentPage>();
const listeners = new Set<() => void>();

/**
 * What became of the offer for one document's unsent text. It is put away as the offer it is: for
 * its reason, with its words. Another reason or other words make another offer, which is open.
 */
type Shown = { is: "open"; offer: CopyOffer } | { is: "put_away"; offer: CopyOffer };

/** One for each document that has had an offer, oldest first. */
let shown: readonly Shown[] = [];
/** The open ones, kept as one list for whoever draws them. */
let offers: readonly CopyOffer[] = [];
const keyOf = ({ page, document }: Pick<CopyOffer, "page" | "document">) => `${page} ${document}`;
const sameOffer = (a: Omit<CopyOffer, "id">, b: Omit<CopyOffer, "id">): boolean =>
  a.why === b.why && a.text === b.text && a.others === b.others;
let leaving: Leaving | null = null;
let made = 0;

/**
 * An offer for a document that was given up, with every line of the one that it takes the place
 * of. Those words are nowhere else, so an offer may never follow one with fewer of them: whatever
 * the new one leaves out is kept.
 */
function withWordsOf(was: CopyOffer, next: Omit<CopyOffer, "id">): Omit<CopyOffer, "id"> {
  const lines = was.text.split("\n").filter((line) => line !== "" && !next.text.includes(line));
  if (lines.length === 0) return next;
  return { ...next, text: [next.text, ...lines].filter((line) => line !== "").join("\n") };
}

function show(next: readonly Shown[]): void {
  shown = next;
  offers = next.flatMap((one) => (one.is === "open" ? [one.offer] : []));
  changed();
}

const withoutDocument = (document: Pick<CopyOffer, "page" | "document">): Shown[] =>
  shown.filter(({ offer }) => keyOf(offer) !== keyOf(document));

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
   * has had one takes its place: it has all that the first one had, as it is now. Of a document that
   * was given up it never has fewer words than the first one: see `withWordsOf`. The very same
   * offer changes nothing: one that is open stays open, and one that was put away stays put away.
   */
  offer: (next: Omit<CopyOffer, "id">): void => {
    const was = shown.find((one) => keyOf(one.offer) === keyOf(next));
    const offer = was?.is === "open" && isKept(was.offer) ? withWordsOf(was.offer, next) : next;
    if (was && sameOffer(was.offer, offer)) return;
    made += 1;
    show([...withoutDocument(offer), { is: "open", offer: { ...offer, id: made } }]);
  },

  /**
   * Everything of a document is stored after all: an offer that followed it has nothing left to
   * show and goes, put away or not. One for a document that was given up stays, since that text is
   * nowhere else.
   */
  stored: (page: PageId, document: number): void => {
    const key = keyOf({ page, document });
    const followed = ({ offer }: Shown) => !isKept(offer) && keyOf(offer) === key;
    if (shown.some(followed)) show(shown.filter((one) => !followed(one)));
  },

  /**
   * The person has seen the offer and puts it away. The text of a document that was given up is
   * gone with it. The text of one that stays is still in that document.
   */
  closeOffer: (id: number): void => {
    const closed = shown.flatMap((one): Shown[] => {
      if (one.is !== "open" || one.offer.id !== id) return [one];
      return isKept(one.offer) ? [] : [{ is: "put_away", offer: one.offer }];
    });
    show(closed);
  },

  /** Closes the offer of one document, as the person does. */
  closeOfferOf: (page: PageId, document: number): void => {
    const key = keyOf({ page, document });
    for (const { id } of offers.filter((offer) => keyOf(offer) === key)) board.closeOffer(id);
  },

  /** The reason of the offer for this document that the person has put away, or `null`. */
  putAway: (page: PageId, document: number): OfferReason | null => {
    const key = keyOf({ page, document });
    const one = shown.find(({ is, offer }) => is === "put_away" && keyOf(offer) === key);
    return one?.offer.why ?? null;
  },

  /** Somebody else holds words of the person that are not stored, or `null`: none under that name any more. */
  hold: (name: string, words: UnsentPage | null): void => {
    if (words !== null) held.set(name, words);
    else if (!held.delete(name)) return;
    changed();
  },

  held: (): readonly UnsentPage[] => [...held.values()],

  /** Something that counts as unsaved work has changed, which no page says: a file arrived. */
  touch: changed,

  leaving: (): Leaving | null => leaving,

  /** Shows the wait before the pages are closed, as it is now, or ends it with `null`. */
  setLeaving: (next: Leaving | null): void => {
    leaving = next;
    changed();
  },

  /** The person at this browser changes: nothing of the last one stays on screen. */
  erase: (): void => {
    pages.clear();
    held.clear();
    leaving?.decide(false);
    show([]);
  },
};
