import type { Editor } from "@tiptap/core";
import type { Command, EditorState } from "@tiptap/pm/state";

import { asOneStep } from "../steps";
import type { Asked, Entry, Source } from "../suggest/suggest";
import { BLOCK_CHOICES, type BlockChoice, choiceOf, type Make } from "./catalogue";
import { find } from "./filter";
import { insertLeaf, insertTable, makeText } from "./insert";

/** What the blocks need that the text alone cannot give: a file, a page. */
export interface BlockMakers {
  image: (editor: Editor) => void;
  file: (editor: Editor) => void;
  pageLink: (editor: Editor) => void;
  subpage: (editor: Editor) => void;
}

/** In a table cell there is room for text only. */
const fitsCell = ({ make }: BlockChoice): boolean => make.is === "pageLink";

function offered(state: EditorState): readonly BlockChoice[] {
  return state.selection.$from.depth > 1 ? BLOCK_CHOICES.filter(fitsCell) : BLOCK_CHOICES;
}

const toEntry = ({ id, label, hint, group, icon, shortcut }: BlockChoice): Entry => ({
  id,
  label,
  hint,
  group,
  icon,
  shortcut,
});

/** A block that the text can make by itself, as a command. */
function commandFor(make: Make): Command | null {
  if (make.is === "text") return makeText(make.target, make.color);
  if (make.is === "divider") return insertLeaf("divider");
  return make.is === "table" ? insertTable : null;
}

/** Takes the typed words away and makes the block, as one step that one undo takes back. */
export function makeBlock(editor: Editor, make: Make, typed: Asked | null, makers: BlockMakers) {
  const command = commandFor(make);
  asOneStep(editor, () => {
    const chain = editor.chain().focus();
    if (typed) chain.deleteRange(typed);
    if (command) chain.command(({ state, dispatch }) => command(state, dispatch));
    chain.run();
  });
  if (!command && make.is !== "text" && make.is !== "divider" && make.is !== "table") {
    makers[make.is](editor);
  }
}

/** The menu behind "/": every block, found by a part of its name. */
export const slashSource = (makers: BlockMakers): Source => ({
  name: "blocks",
  sign: "/",
  label: "Blocks",
  entries: (query, state) => find(offered(state), query).map(toEntry),
  pick: (id, asked, editor) => {
    const choice = choiceOf(id);
    if (choice) makeBlock(editor, choice.make, asked, makers);
  },
});
