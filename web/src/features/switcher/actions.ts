/** What the switcher can do besides opening a page. */
export const actionIds = ["new_page", "settings", "trash", "theme"] as const;
export type ActionId = (typeof actionIds)[number];

export interface Action {
  id: ActionId;
  /** What its row says, which is also what it is found by. */
  label: string;
  run: () => void;
}

/** Words an action is found by besides those of its label. */
const otherWords = {
  new_page: "create add",
  settings: "settings members preferences workspace",
  trash: "bin deleted",
  theme: "theme dark light appearance",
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
function matches(typed: readonly string[], { id, label }: Action): boolean {
  const own = wordsOf(`${label} ${otherWords[id]}`);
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
