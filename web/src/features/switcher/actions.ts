/** What the switcher can do besides opening a page, in the order it lists them. */
export const actionIds = [
  "new_page",
  "home",
  "settings",
  "trash",
  "account",
  "theme",
  "sign_out",
] as const;
export type ActionId = (typeof actionIds)[number];

/**
 * What an action is told apart by: one of the fixed ones, a page to be made with the typed text as
 * its title, or one of the person's other workspaces to go to.
 */
export type ActionKey = ActionId | "new_named" | `workspace:${string}`;

export interface Action {
  id: ActionKey;
  /** What its row says, which is also what it is found by. */
  label: string;
  /** Words it is found by besides those of its label. */
  words: string;
  run: () => void;
}

/** The words each fixed action is found by besides those of its label. */
export const otherWords = {
  new_page: "create add",
  home: "start recent favourites",
  settings: "members preferences workspace",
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

const wordsOf = (text: string) => text.toLocaleLowerCase().split(/\s+/).filter(Boolean);

/** Each typed word begins a word of the action, in any order. */
function matches(typed: readonly string[], { label, words }: Action): boolean {
  const own = wordsOf(`${label} ${words}`);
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

/**
 * The entry that makes a page called what was typed, for a text that is meant for titles. It is
 * always the last one: whoever looked for a page and did not find it is one key from making it.
 */
export function newNamed(typed: Typed, make: ((title: string) => void) | null): Action[] {
  if (make === null || typed.only !== "pages" || !typed.any) return [];
  const title = typed.words;
  return [{ id: "new_named", label: `New page “${title}”`, words: "", run: () => make(title) }];
}
