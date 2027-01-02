/**
 * Formulas in the lines of a page. It is a file of its own, which a page asks for when it first has one (`later.ts`), and
 * the library that reads them is another one behind it.
 */
import type { Editor } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import { type EditorState, TextSelection } from "@tiptap/pm/state";
import { Decoration, DecorationSet, type EditorView } from "@tiptap/pm/view";

import { together } from "@/lib/together";
import { drawInto } from "@/ui/shown/formula/element";

import { focusText } from "../../focusText";
import type { Drawing } from "../drawnLater";
import { canEdit } from "../steps";

/** A stretch of text that is one formula, by places in the block that it is in. */
interface Run {
  from: number;
  to: number;
  source: string;
}

const isFormula = (node: Node): boolean =>
  node.isText && node.marks.some(({ type }) => type.name === "math");

/** The formulas of a block that changes never again: what changes is another node. */
const known = new WeakMap<Node, readonly Run[]>();

/** The formulas in a block. Pieces that touch are one, also where a part of it is bold: for a reader as well (`InlineText`). */
function runsIn(block: Node): readonly Run[] {
  const before = known.get(block);
  if (before) return before;
  const runs: Run[] = [];
  const line = (text: Node, start: number) => {
    let from = start;
    for (const nodes of together(text.children, isFormula)) {
      const to = nodes.reduce((end, { nodeSize }) => end + nodeSize, from);
      const source = nodes.map(({ text: words }) => words ?? "").join("");
      if (nodes.some(isFormula)) runs.push({ from, to, source });
      from = to;
    }
  };
  if (block.inlineContent) line(block, 0);
  // The cells of a table.
  block.descendants((node, pos) => {
    if (node.inlineContent) line(node, pos + 1);
    return !node.inlineContent;
  });
  known.set(block, runs);
  return runs;
}

/**
 * Whether somebody is in a formula or right beside it, so that its source is to be seen. Also behind its end, where the
 * next letter is no part of it any more: a browser takes the caret out of a text that is hidden, and the letter went
 * in front of the formula.
 */
const isOpen = ({ selection }: EditorState, from: number, to: number): boolean =>
  selection.to >= from && selection.from <= to;

/** A press on a formula opens it, with the caret at its end. */
function open(editor: Editor, view: EditorView, at: number | undefined): void {
  if (at === undefined || !canEdit(editor)) return;
  const $at = view.state.doc.resolve(at);
  const start = $at.start();
  const run = runsIn($at.parent).find(({ from }) => start + from === at);
  if (!run) return;
  const end = start + run.to;
  view.dispatch(view.state.tr.setSelection(TextSelection.create(view.state.doc, end)));
  focusText(editor);
}

/** What stops a formula that is still on its way, by the element that it is drawn in. */
const stops = new WeakMap<globalThis.Node, () => void>();

const widget = (editor: Editor, at: number, source: string): Decoration =>
  Decoration.widget(
    at,
    (view, getPos) => {
      const place = document.createElement("span");
      place.className = "formula";
      place.contentEditable = "false";
      place.addEventListener("mousedown", (event) => {
        event.preventDefault();
        open(editor, view, getPos());
      });
      stops.set(place, drawInto(place, { source, isDisplay: false }));
      return place;
    },
    {
      // The same formula keeps its element, wherever it goes.
      key: `formula ${source}`,
      side: -1,
      ignoreSelection: true,
      destroy: (place) => stops.get(place)?.(),
    },
  );

/** With `isEntered` somebody has been in the text. Until then its selection is only where a page begins. */
function decorationsOf(editor: Editor, state: EditorState, isEntered: boolean): DecorationSet {
  const canOpen = editor.isEditable && isEntered;
  const all: Decoration[] = [];
  state.doc.forEach((block, pos) => {
    for (const { from, to, source } of runsIn(block)) {
      const [start, end] = [pos + 1 + from, pos + 1 + to];
      const isHidden = source.trim() !== "" && !(canOpen && isOpen(state, start, end));
      if (isHidden) all.push(widget(editor, start, source));
      const look = isHidden ? "formula-source is-drawn" : "formula-source";
      all.push(Decoration.inline(start, end, { class: look }));
    }
  });
  return all.length === 0 ? DecorationSet.empty : DecorationSet.create(state.doc, all);
}

/** Draws each formula of a page in the place of its source, but for the one that the caret is in. */
export function formulaDrawing(editor: Editor): Drawing {
  let isEntered = editor.isFocused;
  return {
    draw: (state, was) => {
      if (was && !was.tr.docChanged && !was.tr.selectionSet) return was.now;
      return decorationsOf(editor, state, isEntered);
    },
    begin: (again) => {
      // Whoever may not write any more has no source open. "update" comes with every change of the text, too, which
      // `draw` has drawn by then.
      let was = editor.isEditable;
      const look = () => {
        if (editor.isEditable === was) return;
        was = editor.isEditable;
        again();
      };
      let soon = 0;
      const enter = () => {
        if (isEntered) return;
        isEntered = true;
        // A press gives the focus first and then the caret, which draws by itself: nothing may move below it before that.
        soon = requestAnimationFrame(again);
      };
      editor.on("update", look);
      editor.on("focus", enter);
      return () => {
        cancelAnimationFrame(soon);
        editor.off("update", look);
        editor.off("focus", enter);
      };
    },
  };
}
