import { Extension } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import { Plugin, type Transaction } from "@tiptap/pm/state";
import { type ProsemirrorBinding, ySyncPluginKey } from "@tiptap/y-tiptap";
import type * as Y from "yjs";

/** Writes the page to Yjs as the binding does it, in the transaction that is open. */
type Write = () => void;

/** What is written, and where to. */
export interface Written {
  page: Node;
  /** What ProseMirror did, if that is known. */
  changes: readonly Transaction[] | undefined;
  transaction: Y.Transaction;
  body: Y.XmlFragment;
  /** What the binding shows for each part of the body, until that changes. */
  mapping: ProsemirrorBinding["mapping"];
}

/**
 * An extension that does something before or after the binding writes an editor change to Yjs, in
 * the same transaction, so that nobody ever sees one without the other.
 *
 * `_prosemirrorChanged` is the one place that writes. It is not part of the public interface of
 * y-tiptap, which is why that is pinned exactly.
 */
export const aroundWrites = (
  name: string,
  around: (write: Write, written: Written) => void,
): Extension =>
  Extension.create({
    name,
    addProseMirrorPlugins: () => [
      new Plugin({
        view: (view) => {
          const binding = ySyncPluginKey.getState(view.state)?.binding;
          if (!binding) throw new Error(`${name} needs the collaboration extension`);
          const write = binding._prosemirrorChanged.bind(binding);
          binding._prosemirrorChanged = (page, changes) => {
            binding.doc.transact((transaction) => {
              around(() => write(page, changes), {
                page,
                changes,
                transaction,
                body: binding.type,
                mapping: binding.mapping,
              });
            }, ySyncPluginKey);
          };
          return {
            // A new plugin makes ProseMirror end the views of all others and begin them again. What is
            // left without these is the method of the class.
            destroy: () => {
              Reflect.deleteProperty(binding, "_prosemirrorChanged");
            },
          };
        },
      }),
    ],
  });
