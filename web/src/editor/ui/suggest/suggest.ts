import { type Editor, Extension } from "@tiptap/core";
import {
  type EditorState,
  Plugin,
  PluginKey,
  TextSelection,
  type Transaction,
} from "@tiptap/pm/state";

import { causedByYjs } from "../../schema/origin";
import type { BlockLook } from "../slash/catalogue";

/** What an entry is drawn with beside its name. The signs are fetched later (`slash/looks.ts`). */
export type Look =
  | { is: "block"; block: BlockLook }
  /** `icon`: the emoji of the page, if it has one. */
  | { is: "page"; icon: string | null; isDatabase: boolean; place: string }
  | { is: "person"; hint: string };

/** One line of a menu that opens while typing. */
export interface Entry {
  id: string;
  label: string;
  group: string;
  look: Look;
  /** What can be typed instead of asking. */
  shortcut: string | null;
  /** Does what the entry stands for. The typed words are still in the text. */
  pick: (asked: Asked, editor: Editor) => void;
}

/** What was typed to ask: the sign and the words behind it, and where they stand. */
export interface Asked {
  source: string;
  from: number;
  to: number;
  query: string;
}

export interface Source {
  name: string;
  /** What is typed to ask. */
  sign: string;
  /** Says what the list is, for a screen reader. */
  label: string;
  entries: (query: string, state: EditorState) => readonly Entry[];
}

export interface Open extends Asked {
  entries: readonly Entry[];
  /** The entry that Enter takes. */
  index: number;
  /** How often in a row nothing was found. */
  misses: number;
}

/** What a transaction tells the menu: to close, to look for what it offers once more, or which entry is meant now. */
type Change = "close" | "again" | number;

export const suggestKey = new PluginKey<Open | null>("suggest");

const LONGEST_QUERY = 48;
/** So many more letters without a result, and the person is plainly writing something else. */
const MISSES = 3;
/** Stands for anything in a line that is no text, such as a page link. */
const NOT_TEXT = "\ufffc";
/** Scripts that are written without spaces between their words. */
const UNSPACED = ["Han", "Hiragana", "Katakana", "Bopomofo", "Thai", "Lao", "Khmer", "Myanmar"]
  .map((script) => String.raw`\p{scx=${script}}`)
  .join("");
/** The wide commas, brackets and marks that such text is written with: "，", "！", "）". */
const WIDE_MARK = String.raw`(?![\p{L}\p{N}])[\uff01-\uff65]`;
/**
 * The text before a sign that lets it ask: nothing, a space, or a character of text that is written
 * without spaces, where a sign is never set apart. Behind a Latin letter or a digit the sign belongs
 * to the word: "and/or", "1/2".
 */
const LETS_ASK = new RegExp(String.raw`(?:^|\s|[${UNSPACED}]|${WIDE_MARK})$`, "u");

/** The caret, when it stands in text that may ask: not in code, and with nothing selected. */
function caretIn({ selection }: EditorState) {
  if (!(selection instanceof TextSelection) || !selection.empty) return null;
  const { $from } = selection;
  return $from.parent.type.spec.code ? null : $from;
}

/** The words typed since the sign, if the caret is still behind them on the same line. */
function queryAt(state: EditorState, source: Source, from: number): string | null {
  const $caret = caretIn(state);
  if (!$caret || from < $caret.start() || $caret.pos < from + source.sign.length) return null;
  const typed = state.doc.textBetween(from, $caret.pos, NOT_TEXT, NOT_TEXT);
  const query = typed.slice(source.sign.length);
  // A space right behind the sign makes it a sign in a sentence: "1 / 2", "km / h", "rent @ home".
  if (!typed.startsWith(source.sign) || /^\s/.test(query)) return null;
  return !query.includes(NOT_TEXT) && query.length <= LONGEST_QUERY ? query : null;
}

const ask = (state: EditorState, source: Source, from: number, misses = 0): Open | null => {
  const query = queryAt(state, source, from);
  if (query === null) return null;
  const entries = source.entries(query, state);
  const missed = entries.length === 0 ? misses + 1 : 0;
  if (missed > MISSES) return null;
  const to = from + source.sign.length + query.length;
  return { source: source.name, from, to, query, entries, index: 0, misses: missed };
};

/**
 * Typing is the only thing that opens a menu. Not a word that an input method is still composing,
 * whose letters are not final; not what others write; and not what is pasted, cut or dropped, which
 * ProseMirror names as the event it came from.
 */
const isTyped = (tr: Transaction): boolean =>
  tr.docChanged &&
  tr.getMeta("composition") === undefined &&
  tr.getMeta("uiEvent") === undefined &&
  !causedByYjs([tr]);

function opened(sources: readonly Source[], tr: Transaction, state: EditorState): Open | null {
  const $caret = isTyped(tr) ? caretIn(state) : null;
  if (!$caret) return null;
  const before = $caret.parent.textBetween(0, $caret.parentOffset, NOT_TEXT, NOT_TEXT);
  for (const source of sources) {
    const start = before.length - source.sign.length;
    if (before.endsWith(source.sign) && LETS_ASK.test(before.slice(0, start)))
      return ask(state, source, $caret.pos - source.sign.length);
  }
  return null;
}

/**
 * Where the sign stands after a change. What others write arrives as a new block in place of the old
 * one, which no position survives; the caret does, and the sign is as far before it as it was.
 */
function signAfter(open: Open, tr: Transaction, state: EditorState): number {
  if (!causedByYjs([tr])) return tr.mapping.map(open.from, -1);
  return state.selection.from - (open.to - open.from);
}

function followed(sources: readonly Source[], open: Open, tr: Transaction, state: EditorState) {
  const source = sources.find(({ name }) => name === open.source);
  if (!source) return null;
  const next = ask(state, source, signAfter(open, tr, state), open.misses);
  // The same words find the same entries, and the one that was meant stays meant.
  return next?.query === open.query ? { ...next, index: open.index } : next;
}

/** The same words, for which there can be more entries by now. The one that was meant stays meant. */
function lookedUpAgain(sources: readonly Source[], open: Open, state: EditorState): Open {
  const entries =
    sources.find(({ name }) => name === open.source)?.entries(open.query, state) ?? [];
  const meant = open.entries[open.index]?.id;
  const index = Math.max(
    0,
    entries.findIndex(({ id }) => id === meant),
  );
  return { ...open, entries, index, misses: entries.length === 0 ? open.misses : 0 };
}

function apply(sources: readonly Source[], tr: Transaction, open: Open | null, state: EditorState) {
  const change: unknown = tr.getMeta(suggestKey);
  if (change === "again") return open && lookedUpAgain(sources, open, state);
  if (change === "close") return null;
  if (typeof change === "number") return open && { ...open, index: change };
  if (!tr.docChanged && !tr.selectionSet) return open;
  return open ? followed(sources, open, tr, state) : opened(sources, tr, state);
}

export const openMenu = (state: EditorState): Open | null => suggestKey.getState(state) ?? null;

const tell = (editor: Editor, change: Change): void => {
  editor.view.dispatch(editor.state.tr.setMeta(suggestKey, change));
};

export const closeMenu = (editor: Editor): void => {
  if (openMenu(editor.state)) tell(editor, "close");
};

/** For whoever offers something that was not there yet when somebody began to type: nobody has to type on to see it. */
export const lookAgain = (editor: Editor): void => {
  if (!editor.isDestroyed && openMenu(editor.state)) tell(editor, "again");
};

export const pointAt = (editor: Editor, index: number): void => {
  if (openMenu(editor.state)?.index !== index) tell(editor, index);
};

/** Takes the entry at `index`: closes the menu, then lets the entry do the rest. */
export function pick(editor: Editor, index: number): boolean {
  const open = openMenu(editor.state);
  const entry = open?.entries[index];
  if (!open || !entry) return false;
  tell(editor, "close");
  entry.pick(open, editor);
  return true;
}

function step(editor: Editor, by: 1 | -1): boolean {
  const open = openMenu(editor.state);
  if (!open?.entries.length) return false;
  const count = open.entries.length;
  tell(editor, (open.index + by + count) % count);
  return true;
}

type Key = (editor: Editor) => boolean;

const KEYS: Record<string, Key> = {
  ArrowDown: (editor) => step(editor, 1),
  ArrowUp: (editor) => step(editor, -1),
  Enter: (editor) => pick(editor, openMenu(editor.state)?.index ?? 0),
  Tab: (editor) => pick(editor, openMenu(editor.state)?.index ?? 0),
  Escape: (editor) => {
    closeMenu(editor);
    return true;
  },
};

export const MENU_ID = "editor-suggestions";
export const optionId = (index: number): string => `${MENU_ID}-${index}`;

/**
 * What tells a screen reader that a list belongs to the text, and which line of it is meant. Only
 * while the list is there: a text box may not say that it is "collapsed".
 */
function attributes(state: EditorState): Record<string, string> {
  const open = openMenu(state);
  if (!open) return {};
  return {
    "aria-haspopup": "listbox",
    "aria-controls": MENU_ID,
    "aria-autocomplete": "list",
    ...(open.entries.length > 0 && { "aria-activedescendant": optionId(open.index) }),
  };
}

/**
 * Menus that open while typing: "/" for blocks, "[[" for pages, "@" for people and pages. The focus stays in the text,
 * the arrow keys and Enter go to the menu, and everything else goes on being typed.
 */
export const Suggest = Extension.create<{ sources: readonly Source[] }>({
  name: "suggest",
  priority: 1000,
  addOptions: () => ({ sources: [] }),
  addProseMirrorPlugins() {
    const { editor } = this;
    const { sources } = this.options;
    return [
      new Plugin<Open | null>({
        key: suggestKey,
        state: {
          init: () => null,
          apply: (tr, open, _before, state) => apply(sources, tr, open, state),
        },
        props: {
          attributes,
          handleKeyDown: (view, event) => {
            // A key that an input method takes belongs to the word it composes.
            if (!openMenu(view.state) || event.isComposing || view.composing) return false;
            if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return false;
            return KEYS[event.key]?.(editor) ?? false;
          },
          handleDOMEvents: {
            blur: () => {
              closeMenu(editor);
              return false;
            },
          },
        },
      }),
    ];
  },
});
