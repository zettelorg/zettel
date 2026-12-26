import { type Editor, Extension } from "@tiptap/core";
import { DOMSerializer, type Fragment } from "@tiptap/pm/model";
import { Plugin, PluginKey } from "@tiptap/pm/state";

import type { PageId } from "@/api/types";

import { fileIdOf } from "../files/kinds";
import { type LazyFiles, sharedFiles } from "../files/lazy";
import type { PageRecord } from "../files/record";
import type { FileStore } from "../files/store";
import { wantWhenIdle } from "../lazy";
import { dropLater, pasteEarly, pasteLater, plainOf } from "./late";
import { type LazyCleaning, sharedCleaning } from "./lazy";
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
  /** What reads the HTML of other programs, once it is fetched. Without one, what every page fetches. */
  cleaning: LazyCleaning | null;
}

/** By this name the plugin is found, to give an open editor another one. */
const key = new PluginKey("pasteCleaning");

/**
 * The plugin of `PasteCleaning`, for an editor that is open already. What cleans pasted HTML is
 * fetched when the browser has nothing else to do. A paste before it has come is kept and made
 * when it is here, so no HTML of another program is ever read without it.
 */
export function pastePlugin(
  editor: Editor,
  files: FileStore | null,
  lazy: LazyFiles = sharedFiles,
  cleaning: LazyCleaning = sharedCleaning,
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
  return new Plugin({
    key,
    view: () => ({ destroy: wantWhenIdle(cleaning) }),
    props: {
      handleDOMEvents: {
        paste: (view, event) => {
          pasted = "";
          return pasteEarly(cleaning, view, event);
        },
        drop: () => {
          pasted = "";
          return false;
        },
      },
      transformPastedText: (text) => {
        pasted = "";
        return text;
      },
      transformPastedHTML: (html) => {
        pasted = html;
        // Without the cleaning nothing is made of it: it is kept below, for when that has come.
        return cleaning.here()?.cleanHtml(html) ?? "";
      },
      handlePaste: (view, event, slice) => {
        const html = taken();
        // HTML that came with files which nobody took, before the cleaning that reads it.
        if (html !== "" && !cleaning.here()) {
          pasteLater(cleaning, view, { html, text: plainOf(event.clipboardData) });
          return true;
        }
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
      // Dropped HTML is cleaned as pasted HTML is, and waits for the cleaning in the same way.
      handleDrop: (view, event) => {
        const html = taken();
        if (html === "" || cleaning.here()) return false;
        dropLater(cleaning, view, event, html);
        return true;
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
  addOptions: () => ({ files: null, lazy: null, cleaning: null }),
  addProseMirrorPlugins() {
    const { files, lazy, cleaning } = this.options;
    return [pastePlugin(this.editor, files, lazy ?? sharedFiles, cleaning ?? sharedCleaning)];
  },
});
