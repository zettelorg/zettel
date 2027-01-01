import { type Editor, Extension } from "@tiptap/core";
import { NodeSelection, Plugin, PluginKey } from "@tiptap/pm/state";
import type { EditorView, NodeViewConstructor } from "@tiptap/pm/view";

import { focusShown } from "@/lib/focus";
import type { Portals } from "../blocks/portals";
import { blockIndexOf } from "../handle/held";
import { parsePasted } from "../paste/depth";
import type { CopiedFrom } from "../paste/files";
import type { FilesContext } from "./context";
import { CONTROLS } from "./controls";
import { holdsFile } from "./kinds";
import { type FileParts, type LazyFiles, sharedFiles } from "./lazy";
import { insertFiles } from "./place";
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
  const body = parsePasted(html);
  const isPictureOnly = body.textContent.trim() === "" && body.querySelector("img") !== null;
  return isPictureOnly ? files : [];
}

/**
 * Pasted files become blocks at the caret, at once, and the caret goes on below them as after any
 * paste. Tells whether the paste was files.
 */
export function pasted(
  editor: Editor,
  context: FilesContext,
  transfer: Transfer | null,
  lazy: LazyFiles = sharedFiles,
): boolean {
  const files = filesIn(transfer);
  if (files.length === 0) return false;
  insertFiles(editor, context, files, undefined, lazy);
  return true;
}

/**
 * Dropped files become blocks below the block under the pointer, or at the end of the page, at
 * once. The caret stays where it is.
 */
export function dropped(
  editor: Editor,
  context: FilesContext,
  transfer: Transfer | null,
  { clientX, clientY }: { clientX: number; clientY: number },
  lazy: LazyFiles = sharedFiles,
): boolean {
  const files = filesIn(transfer);
  if (files.length === 0) return false;
  const under = blockIndexOf(editor, document.elementFromPoint(clientX, clientY));
  insertFiles(editor, context, files, under ?? editor.state.doc.childCount - 1, lazy);
  return true;
}

/** The first control of the chosen picture or file takes the keyboard. Escape gives it back. */
function enterBlock(view: EditorView): boolean {
  const { selection } = view.state;
  if (!(selection instanceof NodeSelection)) return false;
  if (!holdsFile(selection.node.type.name)) return false;
  const block = view.nodeDOM(selection.from);
  const first = block instanceof Element ? block.querySelector(CONTROLS) : null;
  if (!(first instanceof HTMLElement)) return false;
  focusShown(first);
  return true;
}

/** By this name the plugin is found, to give an open editor another one. */
const key = new PluginKey("fileBlocks");

/**
 * What makes pictures and files work in an editor: how they are drawn, dropped, pasted and entered,
 * and that a copy of a block whose file is on its way waits for the same file. No file is on its
 * way before what sends files has been fetched, and nothing is asked of it until then. The blocks
 * of files that are pasted or dropped are made here, at once.
 */
export function filePlugin(
  editor: Editor,
  context: FilesContext,
  portals: Portals,
  lazy: LazyFiles = sharedFiles,
): Plugin {
  const views = Object.entries(fileViews(context, portals, lazy));
  const nodeViews = Object.fromEntries(
    views.map(([name, make]): [string, NodeViewConstructor] => [
      name,
      (node, _view, getPos) => make({ node, editor, getPos }),
    ]),
  );
  const recordNow = (parts: FileParts) => parts.pageFilesOf(editor, context.files)?.record ?? null;
  // Read from the HTML of a paste, for the blocks that are made of it a moment later.
  let copiedFrom: CopiedFrom = [];
  return new Plugin({
    key,
    appendTransaction: (transactions, _before, state) => {
      const parts = lazy.here();
      const record = parts && recordNow(parts);
      return record ? parts.nameDuplicates(record, transactions, state) : null;
    },
    props: {
      nodeViews,
      transformPastedHTML: (html) => {
        copiedFrom = lazy.here()?.readCopiedFrom(html) ?? [];
        return html;
      },
      transformPasted: (slice) => {
        const [from, parts] = [copiedFrom, lazy.here()];
        copiedFrom = [];
        const record = parts && recordNow(parts);
        return record ? parts.followCopied(record, slice, from) : slice;
      },
      handlePaste: (_view, event) => pasted(editor, context, event.clipboardData, lazy),
      // A block of the page that is dragged is moved by the text itself.
      handleDrop: (_view, event, _slice, moved) =>
        !moved && dropped(editor, context, event.dataTransfer, event, lazy),
      handleKeyDown: (view, event) => event.key === "Enter" && enterBlock(view),
    },
  });
}

/**
 * Pictures and files as blocks: drawn with their state, put on the page by dropping, pasting or
 * choosing them, and worked with the keyboard. Their React parts are drawn by `BlockPortals` for the
 * same `portals`. What is on its way to a block is kept with the document, in its `PageRecord`, and
 * arrives whether or not this editor is still open. All but the room of the blocks is fetched by
 * `lazy` when a page first needs it.
 */
export const FileBlocks = Extension.create<{
  context: FilesContext | null;
  portals: Portals | null;
  /** Without one, what every page fetches. */
  lazy: LazyFiles | null;
}>({
  name: "fileBlocks",
  priority: 970,
  addOptions: () => ({ context: null, portals: null, lazy: null }),
  addProseMirrorPlugins() {
    const { context, portals, lazy } = this.options;
    if (!context || !portals) return [];
    return [filePlugin(this.editor, context, portals, lazy ?? sharedFiles)];
  },
});
