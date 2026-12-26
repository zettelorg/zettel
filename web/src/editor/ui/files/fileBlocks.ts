import { type Editor, Extension } from "@tiptap/core";
import { NodeSelection, Plugin, PluginKey } from "@tiptap/pm/state";
import type { EditorView, NodeViewConstructor } from "@tiptap/pm/view";

import { causedByYjs } from "../../schema/origin";
import type { Portals } from "../blocks/portals";
import { blockIndexOf } from "../handle/held";
import type { FilesContext } from "./context";
import { insertFiles } from "./insert";
import { placeAgain } from "./uploads";
import { fileViews } from "./views";

/** The mark ProseMirror puts on what it copies. Its own HTML is pasted as blocks, not as files. */
const OURS = "data-pm-slice";

/** What of a paste or a drop is read here. */
export interface Transfer {
  files: Iterable<File>;
  getData: (type: string) => string;
}

/**
 * The files of a transfer that are to go on the page. A program that copies text sends a picture of
 * it along; then the text is what is meant. A copied picture comes with HTML that is that picture only.
 */
function filesIn(transfer: Transfer | null): File[] {
  const files = [...(transfer?.files ?? [])];
  if (!transfer || files.length === 0) return [];
  const html = transfer.getData("text/html");
  if (html === "") return files;
  if (html.includes(OURS)) return [];
  const { body } = new DOMParser().parseFromString(html, "text/html");
  const isPictureOnly = body.textContent.trim() === "" && body.querySelector("img") !== null;
  return isPictureOnly ? files : [];
}

/** Pasted files become blocks at the caret. Tells whether the paste was files. */
export function pasted(editor: Editor, context: FilesContext, transfer: Transfer | null): boolean {
  const files = filesIn(transfer);
  if (files.length > 0) insertFiles(editor, context, files);
  return files.length > 0;
}

/** Dropped files become blocks below the block under the pointer, or at the end of the page. */
export function dropped(
  editor: Editor,
  context: FilesContext,
  transfer: Transfer | null,
  { clientX, clientY }: { clientX: number; clientY: number },
): boolean {
  const files = filesIn(transfer);
  if (files.length === 0) return false;
  const under = blockIndexOf(editor, document.elementFromPoint(clientX, clientY));
  insertFiles(editor, context, files, under ?? editor.state.doc.childCount - 1);
  return true;
}

/** The first control of the chosen picture or file takes the keyboard. Escape gives it back. */
function enterBlock(view: EditorView): boolean {
  const { selection } = view.state;
  if (!(selection instanceof NodeSelection)) return false;
  if (!["image", "file"].includes(selection.node.type.name)) return false;
  const block = view.nodeDOM(selection.from);
  const first =
    block instanceof Element ? block.querySelector('button, input, a, [role="slider"]') : null;
  if (!(first instanceof HTMLElement)) return false;
  first.focus();
  return true;
}

/** Counts the changes of others, each of which may have moved a block away from its file. */
const key = new PluginKey<number>("fileBlocks");

/** What makes pictures and files work in an editor: how they are drawn, dropped, pasted and entered. */
export function filePlugin(
  editor: Editor,
  context: FilesContext,
  portals: Portals,
): Plugin<number> {
  const views = Object.entries(fileViews(context, portals));
  const nodeViews = Object.fromEntries(
    views.map(([name, make]): [string, NodeViewConstructor] => [
      name,
      (node, _view, getPos) => make({ node, editor, getPos }),
    ]),
  );
  return new Plugin<number>({
    key,
    state: {
      init: () => 0,
      apply: (tr, count) => (tr.docChanged && causedByYjs([tr]) ? count + 1 : count),
    },
    view: () => ({
      update: (view, before) => {
        if (key.getState(view.state) === key.getState(before) || context.placed.size === 0) return;
        // As a change of its own, after this one: only then does it reach the others.
        queueMicrotask(() => placeAgain(editor, context));
      },
    }),
    props: {
      nodeViews,
      handlePaste: (_view, event) => pasted(editor, context, event.clipboardData),
      // A block of the page that is dragged is moved by the text itself.
      handleDrop: (_view, event, _slice, moved) =>
        !moved && dropped(editor, context, event.dataTransfer, event),
      handleKeyDown: (view, event) => event.key === "Enter" && enterBlock(view),
    },
  });
}

/**
 * Pictures and files as blocks: drawn with their state, put on the page by dropping, pasting or
 * choosing them, and worked with the keyboard. Their React parts are drawn by `BlockPortals` for the
 * same `portals`.
 */
export const FileBlocks = Extension.create<{
  context: FilesContext | null;
  portals: Portals | null;
}>({
  name: "fileBlocks",
  priority: 970,
  addOptions: () => ({ context: null, portals: null }),
  addProseMirrorPlugins() {
    const { context, portals } = this.options;
    return context && portals ? [filePlugin(this.editor, context, portals)] : [];
  },
});
