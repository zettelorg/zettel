import { type Editor, Extension, InputRule } from "@tiptap/core";
import type { EditorState } from "@tiptap/pm/state";
import { yUndoPluginKey } from "@tiptap/y-tiptap";

import { type Target, turnInto } from "../flat/turnInto";
import { displayLevel, START } from "../schema/kinds";
import { caretBlock, insertLeaf } from "./slash/insert";

/** The block a line becomes, and what else is set on it. `null` is a divider above the line. */
interface Made {
  target: Target;
  more: Record<string, unknown>;
}

type Read = (match: RegExpMatchArray) => Made | null;

const kind =
  (target: Target, more: Made["more"] = {}): Read =>
  () => ({ target, more });

/** A list that begins with another number than 1 says so. */
const numbered: Read = ([, digits = "1"]) => {
  const start = Number(digits);
  const isOther = start !== 1 && start >= START.min && start <= START.max;
  return { target: { kind: "numbered" }, more: isOther ? { start } : {} };
};

const heading: Read = ([, signs = "#"]) => ({
  target: { kind: "heading", level: displayLevel(signs.length) },
  more: {},
});

/** What is typed at the start of a line, and the block the line becomes. */
const RULES: readonly (readonly [RegExp, Read])[] = [
  [/^(#{1,3}) $/, heading],
  [/^[-*+] $/, kind({ kind: "bulleted" })],
  [/^(\d{1,9})[.)] $/, numbered],
  [/^\[ ?\] $/, kind({ kind: "todo" })],
  [/^\[[xX]\] $/, kind({ kind: "todo" }, { checked: true })],
  [/^> $/, kind({ kind: "toggle" })],
  [/^["“”|] $/, kind({ kind: "quote" })],
  [/^```$/, kind({ kind: "code" })],
  // Only with the space or the Enter behind them: "***" also begins words that are bold and italic.
  [/^(?:---|—-|\*\*\*)[ \n]$/, () => null],
];

/** A line of text of the page reads Markdown, whatever kind it is: code and table cells do not. */
const isLine = (state: EditorState): boolean => caretBlock(state)?.node.type.name === "textBlock";

/** The line changes its kind by its attributes: its text is not written again. */
function turn(state: EditorState, { target, more }: Made): void {
  const pos = caretBlock(state)?.pos;
  turnInto(target)(state, (tr) => {
    if (pos === undefined) return;
    for (const [name, value] of Object.entries(more)) tr.setNodeAttribute(pos, name, value);
  });
}

function rule(editor: Editor, find: RegExp, read: Read): InputRule {
  return new InputRule({
    find,
    handler: ({ state, range, match }) => {
      if (!isLine(state)) return null;
      // A step of its own: one undo gives the signs back.
      yUndoPluginKey.getState(editor.state)?.undoManager.stopCapturing();
      state.tr.delete(range.from, range.to);
      // Tiptap's state shows the page as it was when its transaction was last asked for.
      if (!state.tr.docChanged) return null;
      const made = read(match);
      if (made) turn(state, made);
      else insertLeaf("divider")(state, () => undefined);
      return undefined;
    },
  });
}

/**
 * Markdown at the start of a line makes the block, as in a plain text file: "# ", "- ", "1. ", "[] ",
 * "> ", "```", and "---" or "***" with a space or Enter. The signs go, and the block changes its kind
 * without its text being written again.
 */
export const MarkdownShortcuts = Extension.create({
  name: "markdownShortcuts",
  // Before the keys that split a line: Enter behind "---" makes the divider, and no new line.
  priority: 958,
  addInputRules() {
    return RULES.map(([find, read]) => rule(this.editor, find, read));
  },
});
