import type { Editor } from "@tiptap/core";
import type { Command, EditorState } from "@tiptap/pm/state";

import { linkShowOf } from "../../schema/kinds";
import { focusText } from "../../focusText";
import { asOneStep } from "../steps";
import type { Asked, Entry, Source } from "../suggest/suggest";
import { BLOCK_CHOICES, type BlockChoice, type Make } from "./catalogue";
import { find } from "./filter";
import { insertLeaf, insertTable, makeText } from "./insert";

type Outside = Exclude<Make["is"], "text" | "divider" | "contents" | "table">;

/**
 * What the blocks need that the text alone cannot give: a file, a page. One that is missing is not
 * offered: a document without a server has no files.
 */
export type BlockMakers = Partial<Record<Outside, (editor: Editor) => void>>;

/**
 * What is to begin as soon as the menu offers a block of that kind, for a maker that has to fetch
 * something first: by the time the entry is chosen, it is there.
 */
export type BlockPreparers = Partial<Record<Outside, () => void>>;

const OUTSIDE: readonly Outside[] = [
  "image",
  "file",
  "pageLink",
  "subpage",
  "database",
  "databaseView",
  "goOn",
  "write",
];

/** The kind of block as one that needs something from outside, or `null` for one that does not. */
const outsideOf = (is: Make["is"]): Outside | null => OUTSIDE.find((name) => name === is) ?? null;

/** In a table cell there is room for text only. */
const fitsCell = ({ make }: BlockChoice): boolean => make.is === "pageLink";

/** Whether a kind of text is offered here. Without it, every kind is but those that show a link. */
export type OffersKind = (kind: string) => boolean;

function offered(
  state: EditorState,
  makers: BlockMakers,
  offersKind: OffersKind,
): readonly BlockChoice[] {
  const possible = BLOCK_CHOICES.filter(({ make }) => {
    if (make.is === "text") return offersKind(make.target.kind);
    const needed = outsideOf(make.is);
    return needed === null || makers[needed] !== undefined;
  });
  return state.selection.$from.depth > 1 ? possible.filter(fitsCell) : possible;
}

const toEntry = (
  { id, label, group, look, shortcut, make }: BlockChoice,
  makers: BlockMakers,
): Entry => ({
  id,
  label,
  group,
  look: { is: "block", block: look },
  shortcut,
  pick: (asked, editor) => makeBlock(editor, make, asked, makers),
});

/** A block that the text can make by itself, as a command. */
function commandFor(make: Make): Command | null {
  if (make.is === "text") return makeText(make.target, make.color);
  if (make.is === "divider" || make.is === "contents") return insertLeaf(make.is);
  return make.is === "table" ? insertTable : null;
}

/** Takes the typed words away and makes the block, as one step that one undo takes back. */
export function makeBlock(editor: Editor, make: Make, typed: Asked | null, makers: BlockMakers) {
  const command = commandFor(make);
  asOneStep(editor, "block", () => {
    focusText(editor);
    const chain = editor.chain();
    if (typed) chain.deleteRange(typed);
    if (command) chain.command(({ state, dispatch }) => command(state, dispatch));
    chain.scrollIntoView().run();
  });
  const needed = outsideOf(make.is);
  if (needed !== null) makers[needed]?.(editor);
}

/** The menu behind "/": every block, found by a part of its name. */
export const slashSource = (
  makers: BlockMakers,
  prepare: BlockPreparers = {},
  offersKind: OffersKind = (kind) => linkShowOf(kind) === null,
  /** What else there is at this moment: it can come and go while a page is open. */
  more: () => BlockMakers = () => ({}),
): Source => ({
  name: "blocks",
  sign: "/",
  label: "Blocks",
  entries: (query, state) => {
    const all = { ...makers, ...more() };
    const found = find(offered(state, all, offersKind), query);
    for (const { make } of found) {
      const needed = outsideOf(make.is);
      if (needed !== null) prepare[needed]?.();
    }
    return found.map((choice) => toEntry(choice, all));
  },
});
