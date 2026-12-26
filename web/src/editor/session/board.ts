import type { PageId, PresentPerson } from "@/api/types";

import type { CopyOffer, UnsentText } from "./copy-offer";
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

/** The question before the pages are closed over changes that are not saved. */
export interface Leaving {
  unsent: readonly UnsentPage[];
  /** `true`: close them and lose the changes. `false`: keep everything open. */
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

  closeOffer: (id: number): void => {
    offers = offers.filter((offer) => offer.id !== id);
    changed();
  },

  leaving: (): Leaving | null => leaving,

  /** Asks whether the pages may be closed over what is unsent. Resolves with the answer. */
  askToLeave: (unsent: readonly UnsentPage[]): Promise<boolean> => {
    return new Promise((resolve) => {
      leaving?.decide(false);
      leaving = {
        unsent,
        decide: (leave) => {
          leaving = null;
          changed();
          resolve(leave);
        },
      };
      changed();
    });
  },

  /** The person at this browser changes: nothing of the last one stays on screen. */
  erase: (): void => {
    pages.clear();
    offers = [];
    leaving?.decide(false);
    changed();
  },
};
