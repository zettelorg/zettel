import { Editor, type JSONContent } from "@tiptap/core";
import { type Command, TextSelection } from "@tiptap/pm/state";
import { act } from "@testing-library/react";
import { afterEach } from "vitest";
import * as Y from "yjs";

import { openBody, pageBodyOptions } from "../collab/body";
import type { MergeGuard } from "../collab/mergeGuard";
import { readBlocks } from "../flat/model";
import { shownPage } from "../fuzz/page";
import { madeId } from "../schema/ids";
import { storedPage } from "../fuzz/seed";
import { sharedFiles } from "./files/lazy";
import { sharedFormat } from "./format/lazy";
import { sharedHandle } from "./handle/lazy";
import { blockUi } from "./index";
import { fetched } from "./lazy";

// A test finds pictures and files, the bar for marked text and the handle beside a block fetched,
// as a page does a moment after it has opened. One that is about that moment gives its page a way
// of its own to fetch them.
await fetched(sharedFiles);
await fetched(sharedFormat);
await fetched(sharedHandle);

/** `">>todo:text"`: a level per `>`, the kind unless it is a paragraph, the text. */
export function blockOf(line: string, index: number): JSONContent {
  const [, levels = "", name = "paragraph", text = ""] = /^(>*)(?:(\w+):)?(.*)$/s.exec(line) ?? [];
  const attrs = { id: `b${index}`, indent: levels.length };
  const content = text === "" ? [] : [{ type: "text", text }];
  const isNode = ["codeBlock", "divider", "image", "file", "pageBlock"].includes(name);
  return isNode
    ? { type: name, attrs, ...(name === "codeBlock" && { content }) }
    : { type: "textBlock", attrs: { ...attrs, kind: name }, content };
}

export interface OpenPage {
  editor: Editor;
  doc: Y.Doc;
  guard: MergeGuard;
}

/** jsdom lays nothing out. Whatever asks where the caret is gets the corner of the window. */
const nowhere = { top: 0, bottom: 0, left: 0, right: 0, width: 0, height: 0, x: 0, y: 0 };
Object.assign(Range.prototype, {
  getClientRects: () => [nowhere],
  getBoundingClientRect: () => nowhere,
});
Object.assign(Element.prototype, { scrollIntoView: () => undefined });
Object.assign(document, { elementFromPoint: () => null });

const open: OpenPage[] = [];

/** Closes the pages of each test of the file that calls it. */
export function closePagesAfterEach(): void {
  afterEach(async () => {
    // What the pages drew outside their text goes a moment after them, and before the window is emptied.
    await act(async () => {
      for (const { editor, doc } of open.splice(0)) {
        editor.destroy();
        doc.destroy();
      }
      await Promise.resolve();
    });
    document.body.replaceChildren();
    Object.assign(document, { elementFromPoint: () => null });
  });
}

interface PageOptions {
  clientId?: number;
  ui?: Parameters<typeof blockUi>;
  /** Something to do with the document before an editor is opened on it. */
  prepare?: (doc: Y.Doc) => void;
}

/** A page with everything a person sees around its blocks, in the document of the test. */
export function openStored(
  page: Uint8Array,
  { clientId = 100, ui = [], prepare }: PageOptions = {},
) {
  const doc = new Y.Doc();
  doc.clientID = clientId;
  Y.applyUpdate(doc, page);
  prepare?.(doc);
  let created = 0;
  const { guard, extensions } = openBody(doc, () => madeId(`n${clientId}-${created++}`));
  const element = document.createElement("div");
  document.body.append(element);
  const made: Editor[] = [];
  act(() => {
    const all = [...extensions, ...blockUi(...ui)];
    made.push(new Editor({ ...pageBodyOptions, element, extensions: all }));
  });
  const [editor] = made;
  if (!editor) throw new Error("The editor did not open");
  const opened = { editor, doc, guard };
  open.push(opened);
  return opened;
}

export const pageFrom = (lines: readonly string[]): Uint8Array => storedPage(lines.map(blockOf));

export const openPage = (lines: readonly string[], options?: PageOptions): OpenPage =>
  openStored(pageFrom(lines), options);

export const shown = ({ editor }: OpenPage): string[] => shownPage(editor.state);

/** Puts the caret, or a selection, at offsets in blocks counted from the top. */
export function caretAt(
  { editor }: OpenPage,
  [block, offset]: [number, number],
  [toBlock, toOffset]: [number, number] = [block, offset],
  { focus = true } = {},
): void {
  const blocks = readBlocks(editor.state.doc);
  const at = (index: number, into: number) => (blocks[index]?.pos ?? 0) + 1 + into;
  const selection = TextSelection.create(
    editor.state.doc,
    at(block, offset),
    at(toBlock, toOffset),
  );
  act(() => {
    editor.view.dispatch(editor.state.tr.setSelection(selection));
    // Of two pages in one window only one has the focus.
    if (focus) editor.view.focus();
  });
}

/** Types as a keyboard does: each character goes to whatever reads typed text first. */
export function typeText({ editor }: OpenPage, text: string): void {
  for (const char of text) {
    act(() => {
      const { view } = editor;
      const { from, to } = view.state.selection;
      const insert = () => view.state.tr.insertText(char, from, to);
      const isHandled = view.someProp("handleTextInput", (handle) =>
        handle(view, from, to, char, insert),
      );
      if (isHandled !== true) view.dispatch(insert());
    });
  }
}

/** `"Mod-Shift-ArrowUp"`, as a key map names it. Tells whether the editor took the key. */
export function press({ editor }: OpenPage, name: string): boolean {
  const parts = name.split("-");
  const key = parts.at(-1) ?? "";
  const has = (modifier: string) => parts.includes(modifier);
  const event = new KeyboardEvent("keydown", {
    key,
    ctrlKey: has("Mod") || has("Ctrl"),
    shiftKey: has("Shift"),
    altKey: has("Alt"),
    bubbles: true,
    cancelable: true,
  });
  act(() => {
    editor.view.dom.dispatchEvent(event);
  });
  return event.defaultPrevented;
}

/** Runs a command of the editor as a key or a menu would. Tells whether it applied. */
export function run({ editor }: OpenPage, command: Command): boolean {
  let applied = false;
  act(() => {
    applied = command(editor.state, (tr) => editor.view.dispatch(tr), editor.view);
  });
  return applied;
}

/** Where the caret is: the block counted from the top, and the offset in its text. */
export function caret({ editor }: OpenPage): [number, number] {
  const { $head } = editor.state.selection;
  return [$head.index(0), $head.parentOffset];
}

/** Two people on one page. Each edits alone until `sync`. */
export const openPair = (lines: readonly string[], ui: PageOptions["ui"] = []) =>
  openPairOn(pageFrom(lines), ui);

/** The same on a page as it is stored. */
export function openPairOn(page: Uint8Array, ui: PageOptions["ui"] = []) {
  const a = openStored(page, { clientId: 100, ui });
  const b = openStored(page, { clientId: 200, ui });
  const outbox: { a: Uint8Array[]; b: Uint8Array[] } = { a: [], b: [] };
  const collect = (from: OpenPage, into: Uint8Array[]) => {
    from.doc.on("update", (bytes: Uint8Array, _origin: unknown, _doc: Y.Doc, tr: Y.Transaction) => {
      if (tr.local) into.push(bytes);
    });
  };
  collect(a, outbox.a);
  collect(b, outbox.b);
  const sync = () => {
    while (outbox.a.length + outbox.b.length > 0) {
      const [fromA, fromB] = [outbox.a.splice(0), outbox.b.splice(0)];
      act(() => {
        for (const update of fromA) b.guard.applyBatch([update], "remote");
        for (const update of fromB) a.guard.applyBatch([update], "remote");
      });
    }
  };
  return { a, b, sync };
}
