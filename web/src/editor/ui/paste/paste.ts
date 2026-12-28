import { type Editor, Extension } from "@tiptap/core";
import { DOMSerializer, type Fragment, Slice } from "@tiptap/pm/model";
import { Plugin, PluginKey } from "@tiptap/pm/state";

import type { PageId } from "@/api/types";
import { isApple } from "@/lib/platform";

import { asCopy } from "../../schema/copy";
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

/** Writes copied blocks as the schema does, and says on those with a file which page they are from. */
class SourceSerializer extends DOMSerializer {
  private readonly editor: Editor;
  private readonly store: FileStore;
  private readonly lazy: LazyFiles;

  constructor(editor: Editor, store: FileStore, lazy: LazyFiles) {
    super(
      DOMSerializer.nodesFromSchema(editor.schema),
      DOMSerializer.marksFromSchema(editor.schema),
    );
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
  // another place, with its comments and its mentions. Anything else that arrives is a copy.
  let moved = false;
  return new Plugin({
    key,
    appendTransaction: (transactions, _before, state) => caretAfterPaste(transactions, state),
    props: {
      handleDOMEvents: {
        paste: forget,
        drop: (view, event) => {
          moved = view.dragging !== null && !dropCopies(event);
          return forget();
        },
      },
      dragCopies: dropCopies,
      transformPasted: (slice, view) =>
        moved && view.dragging !== null
          ? slice
          : new Slice(asCopy(slice.content), slice.openStart, slice.openEnd),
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
      ...(files && { clipboardSerializer: new SourceSerializer(editor, files, lazy) }),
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
