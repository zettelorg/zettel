import { type Editor, Extension } from "@tiptap/core";
import { NodeSelection, Plugin, PluginKey } from "@tiptap/pm/state";
import type { EditorView, NodeViewConstructor } from "@tiptap/pm/view";

import { showToast } from "@/ui";

import type { Portals } from "../blocks/portals";
import { blockIndexOf } from "../handle/held";
import { parsePasted } from "../paste/depth";
import type { CopiedFrom } from "../paste/files";
import { blockWithId, idAt } from "../steps";
import type { FilesContext } from "./context";
import { CONTROLS } from "./controls";
import { type FileBlockKind, holdsFile } from "./kinds";
import { type FileParts, type LazyFiles, sharedFiles } from "./lazy";
import { plainName } from "./names";
import { UNLOADED } from "./room";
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

const CLOSED = "The page was closed before they could be added.";

/** Files that somebody gave the page did not get onto it: said at the window's edge. */
function sayLost(files: readonly File[], why: string): void {
  const [first] = files;
  const title =
    first && files.length === 1
      ? `${plainName(first.name)} was not added`
      : `${files.length} files were not added`;
  showToast({ title, description: why, tone: "danger" });
}

/**
 * Puts files on the page with what is fetched for that: at once when it is here, else when it has
 * come. A paste or a drop can be read only while it happens, so the files are held here meanwhile,
 * and whoever gave them is told when they did not get onto the page after all.
 */
function putLater(
  lazy: LazyFiles,
  editor: Editor,
  files: readonly File[],
  put: (parts: FileParts) => void,
): void {
  lazy.whenHere(
    (parts) => {
      if (editor.isDestroyed) sayLost(files, CLOSED);
      else put(parts);
    },
    () => sayLost(files, `${UNLOADED}.`),
  );
  lazy.demand();
}

/** Pasted files become blocks at the caret, where it is when they do. Tells whether the paste was files. */
export function pasted(
  editor: Editor,
  context: FilesContext,
  transfer: Transfer | null,
  lazy: LazyFiles = sharedFiles,
): boolean {
  const files = filesIn(transfer);
  if (files.length === 0) return false;
  putLater(lazy, editor, files, (parts) => parts.insertFiles(editor, context, files));
  return true;
}

/**
 * Dropped files become blocks below the block under the pointer, or at the end of the page. The
 * block is remembered by its id: it is found where it is when the blocks are made.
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
  const block = under === null ? null : idAt(editor, under);
  putLater(lazy, editor, files, (parts) => {
    const below = blockWithId(editor, block)?.index ?? editor.state.doc.childCount - 1;
    parts.insertFiles(editor, context, files, below);
  });
  return true;
}

/**
 * The picker for new blocks, as the menu of blocks opens it: within the key press that chose the
 * entry whenever what opens it is here, which the menu began to fetch when it opened.
 */
export function pickLater(
  lazy: LazyFiles,
  editor: Editor,
  context: FilesContext,
  kind: FileBlockKind,
): void {
  lazy.whenHere(
    (parts) => parts.pickFiles(editor, context, kind),
    () => showToast({ title: UNLOADED, tone: "danger" }),
  );
  lazy.demand();
}

/** The first control of the chosen picture or file takes the keyboard. Escape gives it back. */
function enterBlock(view: EditorView): boolean {
  const { selection } = view.state;
  if (!(selection instanceof NodeSelection)) return false;
  if (!holdsFile(selection.node.type.name)) return false;
  const block = view.nodeDOM(selection.from);
  const first = block instanceof Element ? block.querySelector(CONTROLS) : null;
  if (!(first instanceof HTMLElement)) return false;
  first.focus();
  return true;
}

/** By this name the plugin is found, to give an open editor another one. */
const key = new PluginKey("fileBlocks");

/**
 * What makes pictures and files work in an editor: how they are drawn, dropped, pasted and entered,
 * and that a copy of a block whose file is on its way waits for the same file. No file is on its
 * way before what sends files has been fetched, and nothing is asked of it until then.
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
