import { type Editor, Extension } from "@tiptap/core";
import { DOMSerializer, type Fragment, type Schema } from "@tiptap/pm/model";
import { Plugin } from "@tiptap/pm/state";

import type { FileStore } from "../files/store";
import { cleanHtml } from "./clean";
import {
  filesIn,
  KnownFiles,
  markSource,
  pasteWithFiles,
  readSources,
  type Sources,
} from "./files";
import { pasteAddress } from "./link";

/** Writes copied blocks as the schema does, and says on those with a file which page they are from. */
class SourceSerializer extends DOMSerializer {
  private readonly store: FileStore;

  constructor(schema: Schema, store: FileStore) {
    super(DOMSerializer.nodesFromSchema(schema), DOMSerializer.marksFromSchema(schema));
    this.store = store;
  }

  override serializeFragment(
    fragment: Fragment,
    options?: { document?: Document },
    target?: HTMLElement | DocumentFragment,
  ): HTMLElement | DocumentFragment {
    const copied = super.serializeFragment(fragment, options, target);
    markSource(copied, this.store.page);
    return copied;
  }
}

export interface PasteOptions {
  /** The files of the page. Without them nothing is copied from page to page. */
  files: FileStore | null;
}

/** The plugin of `PasteCleaning`, for an editor that is open already. */
export function pastePlugin(editor: Editor, files: FileStore | null): Plugin {
  const known = new KnownFiles();
  // Read from the HTML of a paste, for the blocks that are made of it a moment later.
  let sources: Sources = new Map();
  return new Plugin({
    props: {
      transformPastedHTML: (html) => {
        sources = readSources(html);
        return cleanHtml(html);
      },
      handlePaste: (_view, _event, slice) => {
        if (pasteAddress(editor, slice)) return true;
        const named = filesIn(slice);
        if (!files || known.missing(named).length === 0) return false;
        void pasteWithFiles(editor, files, slice, sources, known);
        return true;
      },
      ...(files && { clipboardSerializer: new SourceSerializer(editor.schema, files) }),
    },
  });
}

/**
 * What is pasted arrives as blocks of ours: HTML of other programs is said in our words first, an
 * address that is pasted alone becomes a link, and blocks copied from another page get their files
 * copied to this one before they are inserted.
 */
export const PasteCleaning = Extension.create<PasteOptions>({
  name: "pasteCleaning",
  addOptions: () => ({ files: null }),
  addProseMirrorPlugins() {
    return [pastePlugin(this.editor, this.options.files)];
  },
});
