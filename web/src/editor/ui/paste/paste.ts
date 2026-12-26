import { type Editor, Extension } from "@tiptap/core";
import { DOMSerializer, type Fragment } from "@tiptap/pm/model";
import { Plugin } from "@tiptap/pm/state";

import { docOf, recordOf } from "../files/record";
import type { FileStore } from "../files/store";
import { cleanHtml } from "./clean";
import { copyPasted, markSource, readSources, type Sources } from "./files";
import { pasteAddress } from "./link";

/** Writes copied blocks as the schema does, and says on those with a file which page they are from. */
class SourceSerializer extends DOMSerializer {
  private readonly editor: Editor;
  private readonly store: FileStore;

  constructor(editor: Editor, store: FileStore) {
    super(
      DOMSerializer.nodesFromSchema(editor.schema),
      DOMSerializer.marksFromSchema(editor.schema),
    );
    this.editor = editor;
    this.store = store;
  }

  override serializeFragment(
    fragment: Fragment,
    options?: { document?: Document },
    target?: HTMLElement | DocumentFragment,
  ): HTMLElement | DocumentFragment {
    const copied = super.serializeFragment(fragment, options, target);
    const doc = docOf(this.editor);
    markSource(copied, this.store.page, doc && recordOf(doc));
    return copied;
  }
}

export interface PasteOptions {
  /** The files of the page. Without them nothing is copied from page to page. */
  files: FileStore | null;
}

/** The plugin of `PasteCleaning`, for an editor that is open already. */
export function pastePlugin(editor: Editor, files: FileStore | null): Plugin {
  // Read from the HTML of a paste, for the blocks that are made of it a moment later. Only pasted
  // HTML makes blocks with files, and each such paste reads its own.
  let sources: Sources = new Map();
  return new Plugin({
    props: {
      transformPastedHTML: (html) => {
        sources = readSources(html);
        return cleanHtml(html);
      },
      handlePaste: (_view, _event, slice) => {
        if (pasteAddress(editor, slice)) return true;
        copyPasted(editor, files, slice, sources);
        // The blocks themselves are pasted like anything else, now.
        return false;
      },
      ...(files && { clipboardSerializer: new SourceSerializer(editor, files) }),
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
  addOptions: () => ({ files: null }),
  addProseMirrorPlugins() {
    return [pastePlugin(this.editor, this.options.files)];
  },
});
