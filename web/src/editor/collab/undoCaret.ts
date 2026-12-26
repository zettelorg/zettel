import { type Selection, TextSelection } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";
import {
  type ProsemirrorBinding,
  relativePositionToAbsolutePosition,
  ySyncPluginKey,
  yUndoPluginKey,
} from "@tiptap/y-tiptap";
import type * as Y from "yjs";

type Entry = Y.UndoManager["undoStack"][number];
type Place = NonNullable<ProsemirrorBinding["beforeTransactionSelection"]>;

/** Where that is on the page now, or `null` if it is gone. */
function find(view: EditorView, binding: ProsemirrorBinding, place: Place): Selection | null {
  const page = view.state.doc;
  const { doc, type, mapping } = binding;
  const anchor = relativePositionToAbsolutePosition(doc, type, place.anchor, mapping);
  const head = relativePositionToAbsolutePosition(doc, type, place.head, mapping);
  if (anchor === null || head === null) return null;
  return TextSelection.between(page.resolve(anchor), page.resolve(head));
}

/**
 * An undo puts the caret where it was before the edit. The binding does that while the guard is still
 * putting the page right: it finds no place then, and the caret keeps its number in a page that has
 * changed around it, or it finds one behind the end of the page and throws. So it is not asked, and the
 * caret is put there when the undo is complete. If the place is gone, the caret goes where its text
 * went, for which `keep` remembers it. A selection of whole blocks or cells is left to the binding.
 */
export class UndoCaret {
  private readonly view: EditorView;
  private readonly keep: () => () => void;
  private readonly manager: Y.UndoManager;
  private readonly binding: ProsemirrorBinding;
  /** Where the caret was before each edit, or each undo. */
  private readonly places = new WeakMap<Entry, Place>();
  /** The selection when the undo began, to which its own undo leads back. */
  private former: Place | null = null;
  private follow: (() => void) | null = null;

  constructor(view: EditorView, keep: () => () => void) {
    const manager = yUndoPluginKey.getState(view.state)?.undoManager;
    const binding = ySyncPluginKey.getState(view.state)?.binding;
    if (!manager || !binding) throw new Error("The caret needs an undo manager and a binding");
    this.view = view;
    this.keep = keep;
    this.manager = manager;
    this.binding = binding;
  }

  /** Returns how to stop. */
  start(): () => void {
    const { manager, begin, draw, added, end } = this;
    manager.doc.on("beforeTransaction", begin);
    manager.doc.on("beforeObserverCalls", draw);
    manager.on("stack-item-added", added);
    manager.on("stack-item-popped", end);
    return () => {
      manager.doc.off("beforeTransaction", begin);
      manager.doc.off("beforeObserverCalls", draw);
      manager.off("stack-item-added", added);
      manager.off("stack-item-popped", end);
    };
  }

  private placeOf(entry: Entry | null): Place | undefined {
    return entry ? this.places.get(entry) : undefined;
  }

  private readonly begin = ({ origin }: Y.Transaction) => {
    if (origin === this.manager) this.follow = this.keep();
  };

  /** The page is about to be drawn. */
  private readonly draw = ({ origin }: Y.Transaction) => {
    if (origin !== this.manager) return;
    this.former = this.binding.beforeTransactionSelection;
    if (this.placeOf(this.manager.currStackItem)) this.binding.beforeTransactionSelection = null;
  };

  /** The undo plugin has noted the place for the binding already. */
  private readonly added = ({ stackItem }: { stackItem: Entry }) => {
    const { undoing, redoing } = this.manager;
    const edited = yUndoPluginKey.getState(this.view.state)?.prevSel;
    const place = undoing || redoing ? this.former : edited;
    if (place?.type !== "text") return;
    this.places.set(stackItem, place);
    stackItem.meta.delete(this.binding);
  };

  private readonly end = ({ stackItem }: { stackItem: Entry }) => {
    const { view } = this;
    const place = this.placeOf(stackItem);
    const found = place ? find(view, this.binding, place) : null;
    if (!found) this.follow?.();
    else if (!found.eq(view.state.selection)) view.dispatch(view.state.tr.setSelection(found));
    this.follow = null;
  };
}
