import { type Editor, Extension } from "@tiptap/core";
import { DOMSerializer, type Fragment, Slice } from "@tiptap/pm/model";
import { Plugin, PluginKey } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";

import type { PageId } from "@/api/types";
import { isApple } from "@/lib/platform";

import { asArrived, marksOfCopy } from "../../schema/copy";
import { fileIdOf } from "../files/kinds";
import { type LazyFiles, sharedFiles } from "../files/lazy";
import type { PageRecord } from "../files/record";
import type { FileStore } from "../files/store";
import { caretAfterPaste } from "./caret";
import { cleanHtml } from "./clean";
import { pasteAddress } from "./link";

/** The attribute that says on a copied block with a file which page the file is from. */
export const FROM_PAGE = "data-from-page";

/**
 * Says on every block with a file which page it is copied from: this one, or for a file that still
 * waits for its copy here, the page it came from. Without a record no file waits for anything.
 */
export function markSource(copied: ParentNode, page: PageId, record: PageRecord | null): void {
  for (const block of copied.querySelectorAll<HTMLElement>("[data-file-id]")) {
    const file = fileIdOf(block.dataset["fileId"]);
    const copy = file === null ? undefined : record?.copies.get().get(file);
    block.setAttribute(FROM_PAGE, copy?.from ?? page);
  }
}

/**
 * Writes copied blocks as the schema does, without the comments, and says on those with a file which
 * page they are from. A page without files of its own says that of none.
 */
class SourceSerializer extends DOMSerializer {
  private readonly editor: Editor;
  private readonly store: FileStore | null;
  private readonly lazy: LazyFiles;

  constructor(editor: Editor, store: FileStore | null, lazy: LazyFiles) {
    super(DOMSerializer.nodesFromSchema(editor.schema), marksOfCopy(editor.schema));
    this.editor = editor;
    this.store = store;
    this.lazy = lazy;
  }

  override serializeFragment(
    fragment: Fragment,
    options?: { document?: Document },
    target?: HTMLElement | DocumentFragment,
  ): HTMLElement | DocumentFragment {
    const copied = super.serializeFragment(fragment, options, target);
    if (this.store === null) return copied;
    // Files are copied here only by what is fetched with pictures and files: before, none waits.
    const page = this.lazy.here()?.pageFilesOf(this.editor, this.store);
    markSource(copied, this.store.page, page?.record ?? null);
    return copied;
  }
}

export interface PasteOptions {
  /** The files of the page. Without them nothing is copied from page to page. */
  files: FileStore | null;
  /** What copies them, once it is fetched. Without one, what every page fetches. */
  lazy: LazyFiles | null;
}

/**
 * Whether what is dragged stays where it was, and a second piece of it is dropped: with the key that
 * the system has for that. The editor asks this as well, so both know the same answer.
 */
const dropCopies = (event: DragEvent): boolean => (isApple() ? event.altKey : event.ctrlKey);

/**
 * Whether a drop moves text of this page: it was dragged from here, without the key for a copy, and
 * it is still what is selected. The editor takes the selection out when text is moved, whatever is
 * selected by then. If that is not the text that was dragged any more, because somebody clicked or
 * another person changed those words, the dragged text would stay where it was and be put down a
 * second time, with its comment and its mention.
 */
function movesText(view: EditorView, event: DragEvent): boolean {
  const dragged = view.dragging;
  if (dragged === null || dropCopies(event)) return false;
  return view.state.selection.content().eq(dragged.slice);
}

/** By this name the plugin is found, to give an open editor another one. */
const key = new PluginKey("pasteCleaning");

/**
 * The plugin of `PasteCleaning`, for an editor that is open already. A paste is made at once, where
 * the selection is when the key is pressed: what reads it is part of the editor itself and is never
 * waited for.
 */
export function pastePlugin(
  editor: Editor,
  files: FileStore | null,
  lazy: LazyFiles = sharedFiles,
): Plugin {
  // The HTML of a paste or a drop, for the blocks that are made of it a moment later. Only pasted
  // HTML makes blocks with files, and each such paste reads its own: what an earlier one left
  // here, because somebody else took it, is forgotten when the next one begins.
  let pasted = "";
  const taken = (): string => {
    const html = pasted;
    pasted = "";
    return html;
  };
  const forget = (): boolean => {
    pasted = "";
    return false;
  };
  // Whether the drop that is being handled moves text of this page. Then it is the same text in
  // another place, with its comments and its mentions. Anything else that arrives is a copy, and
  // so is whatever comes after that drop: a paste, also one in the middle of the next drag.
  let moved = false;
  return new Plugin({
    key,
    appendTransaction: (transactions, _before, state) => caretAfterPaste(transactions, state),
    props: {
      handleDOMEvents: {
        paste: () => {
          moved = false;
          return forget();
        },
        drop: (view, event) => {
          moved = movesText(view, event);
          // For this drop alone, which the editor handles before anything else can happen.
          queueMicrotask(() => {
            moved = false;
          });
          return forget();
        },
      },
      // The editor asks at the start of a drag and again at the drop, where it must take nothing
      // out of the page for a copy.
      dragCopies: (event) => (event.type === "drop" ? !moved : dropCopies(event)),
      transformPasted: (slice, view) =>
        moved && view.dragging !== null
          ? slice
          : new Slice(asArrived(slice.content, view.state.doc), slice.openStart, slice.openEnd),
      transformPastedText: (text) => {
        pasted = "";
        return text;
      },
      transformPastedHTML: (html) => {
        pasted = html;
        return cleanHtml(html);
      },
      handlePaste: (_view, _event, slice) => {
        const html = taken();
        if (pasteAddress(editor, slice)) return true;
        // Blocks that say which page their files are from. Their files are copied here when what
        // copies them has come; a paste without such blocks fetches nothing.
        if (files && html.includes(FROM_PAGE)) {
          lazy.whenHere((parts) => parts.copyPasted(editor, files, slice, parts.readSources(html)));
          lazy.demand();
        }
        // The blocks themselves are pasted like anything else, now.
        return false;
      },
      clipboardSerializer: new SourceSerializer(editor, files, lazy),
    },
  });
}

/**
 * What is pasted arrives as blocks of ours: HTML of other programs is said in our words first, an
 * address that is pasted alone becomes a link, and blocks copied from another page are inserted at
 * once and get their files copied to this page behind them.
 */
export const PasteCleaning = Extension.create<PasteOptions>({
  name: "pasteCleaning",
  addOptions: () => ({ files: null, lazy: null }),
  addProseMirrorPlugins() {
    const { files, lazy } = this.options;
    return [pastePlugin(this.editor, files, lazy ?? sharedFiles)];
  },
});
