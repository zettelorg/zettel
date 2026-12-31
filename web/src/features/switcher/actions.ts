/** What the switcher can do besides opening a page, in the order it lists them. */
export const actionIds = [
  "new_page_here",
  "new_page",
  "new_space",
  "home",
  "settings",
  "invite",
  "trash",
  "account",
  "theme",
  "sign_out",
] as const;
export type ActionId = (typeof actionIds)[number];

/**
 * The offers to make a page called what was typed: inside the page that is open, and where the
 * person keeps their own. In the order they are listed.
 */
export const offerIds = ["new_named_here", "new_named"] as const;
export type OfferId = (typeof offerIds)[number];

/**
 * What an action is told apart by: one of the fixed ones, an offer to make a page with the typed
 * text as its title, or one of the person's other workspaces to go to.
 */
export type ActionKey = ActionId | OfferId | `workspace:${string}`;

/** Whether an action is an offer to make a page of what was typed, and so no find. */
export const isOffer = (id: ActionKey): boolean => offerIds.some((offer) => offer === id);

/**
 * What running an action does: it `opens` a screen, which Back undoes, or it `changes` something,
 * as making a page, another theme and signing out do. The switcher never selects by itself what
 * changes something: see `SwitcherModel`.
 */
export type ActionEffect = "opens" | "changes";

export interface Action {
  id: ActionKey;
  /** What its row says. */
  label: string;
  /** Every word it is found by: see `foundBy`. */
  words: string;
  effect: ActionEffect;
  run: () => void;
}

/** What each fixed action does. A new one has to say so here, or nothing compiles. */
export const effects = {
  new_page_here: "changes",
  new_page: "changes",
  // Its dialog is no screen, and Back does not undo it.
  new_space: "changes",
  home: "opens",
  settings: "opens",
  invite: "opens",
  trash: "opens",
  account: "opens",
  theme: "changes",
  sign_out: "changes",
} as const satisfies Record<ActionId, ActionEffect>;

/** The words each fixed action is found by besides those of its label. */
export const otherWords = {
  new_page_here: "new page create",
  new_page: "new page create",
  new_space: "create section topic",
  home: "start recent favourites",
  settings: "members preferences workspace",
  invite: "invites people members add share",
  trash: "bin deleted",
  account: "profile password security devices",
  theme: "theme dark light appearance",
  sign_out: "log out leave",
} as const satisfies Record<ActionId, string>;

/** What somebody typed: words for titles, or after a `>` words for actions alone. */
export interface Typed {
  only: "pages" | "actions";
  words: string;
  /** Whether there is anything to look for. */
  any: boolean;
}

export function readText(text: string): Typed {
  const trimmed = text.trim();
  const only = trimmed.startsWith(">") ? "actions" : "pages";
  const words = only === "actions" ? trimmed.slice(1).trim() : trimmed;
  return { only, words, any: words !== "" };
}

/** The actions whose label names a place, which is the person's own text and not the action's. */
const namesAPlace = {
  new_page_here: true,
  new_page: true,
  new_space: false,
  home: false,
  settings: false,
  invite: false,
  trash: false,
  account: false,
  theme: false,
  sign_out: false,
} as const satisfies Record<ActionId, boolean>;

/**
 * The words a fixed action is found by: those of its label and a few more. An action whose label
 * names a place is found by its own words alone, never by the place: "private" finds pages, and
 * not the action that makes one in Private.
 */
export function foundBy(id: ActionId, label: string): string {
  return namesAPlace[id] ? otherWords[id] : `${label} ${otherWords[id]}`;
}

const wordsOf = (text: string) => text.toLocaleLowerCase().split(/\s+/).filter(Boolean);

/** Each typed word begins one of the action's words, in any order. */
function matches(typed: readonly string[], { words }: Action): boolean {
  const own = wordsOf(words);
  return typed.every((word) => own.some((candidate) => candidate.startsWith(word)));
}

/**
 * The actions to list for what was typed, in the order of `available`. After a `>` all of them
 * until a word narrows them down. Among titles only those the words clearly mean: one letter
 * begins too many words.
 */
export function matchingActions(typed: Typed, available: readonly Action[]): Action[] {
  const words = wordsOf(typed.words);
  if (typed.only === "pages" && typed.words.length < 2) return [];
  return available.filter((action) => matches(words, action));
}

/** A place where a page called what was typed can be made. */
export interface Offer {
  id: OfferId;
  /** As it reads after "in": the row says where, and so who will be able to read the page. */
  place: string;
  make: (title: string) => void;
}

/**
 * The entries that make a page called what was typed, for a text that is meant for titles: one
 * for each place. They are always the last ones, and never chosen by Enter alone: whoever looked
 * for a page and did not find it is two keys from making it, and nobody makes one by mistake.
 */
export function newNamed(typed: Typed, offers: readonly Offer[]): Action[] {
  if (typed.only !== "pages" || !typed.any) return [];
  const title = typed.words;
  return offers.map(({ id, place, make }) => ({
    id,
    label: `New page “${title}” in ${place}`,
    words: "",
    effect: "changes",
    run: () => make(title),
  }));
}
