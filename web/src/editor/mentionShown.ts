import type { Editor } from "@tiptap/core";
import { TextSelection } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";

import type { BlockId } from "@/api/types";
import { leadThere } from "@/lib/focus";

/** So long a mention may take to arrive that the text does not have yet. */
const ARRIVES_IN = 5_000;

/** Where the mention with this id is in the text, or `null` if it is not there. */
function placeOf({ state }: Editor, id: BlockId): number | null {
  let place: number | null = null;
  state.doc.descendants(({ type, attrs }, pos) => {
    if (place === null && type.name === "mention" && attrs["id"] === id) place = pos;
    return place === null;
  });
  return place;
}

/**
 * Makes the mention stand out until the person does something. It is drawn over the text and is no
 * selection: the next letter would take the place of what is selected, for everybody.
 */
function standsOut(editor: Editor, id: BlockId): () => void {
  editor.view.setProps({
    decorations: ({ doc }) => {
      const at = placeOf(editor, id);
      const node = at === null ? null : doc.nodeAt(at);
      if (at === null || node === null) return DecorationSet.empty;
      return DecorationSet.create(doc, [
        Decoration.node(at, at + node.nodeSize, { "data-led": "" }),
      ]);
    },
  });
  const end = () => {
    document.removeEventListener("keydown", end, true);
    document.removeEventListener("pointerdown", end, true);
    if (!editor.isDestroyed) editor.view.setProps({ decorations: () => null });
  };
  document.addEventListener("keydown", end, true);
  document.addEventListener("pointerdown", end, true);
  return end;
}

/** What becomes of a link to a mention. One of the two is called, once. */
export interface Led {
  /** It is in view, stands out and has the caret behind it. `line`: what is said around it. */
  shown: (line: string) => void;
  /** The text does not have it, and nothing jumps there any more. */
  gone: () => void;
}

/**
 * Leads somebody to a mention that they were told of: at once, or as soon as it arrives within a few
 * seconds, because a text that is open already can be a moment behind. Returns how to give it up.
 */
export function leadTo(editor: Editor, id: BlockId, led: Led): () => void {
  let end: (() => void) | null = null;
  const show = (): boolean => {
    const place = placeOf(editor, id);
    if (place === null) return false;
    const { state, view } = editor;
    view.dispatch(state.tr.setSelection(TextSelection.create(state.doc, place + 1)));
    end = standsOut(editor, id);
    const drawn = view.nodeDOM(place);
    if (drawn instanceof Element) leadThere(drawn);
    led.shown((drawn?.parentElement ?? view.dom).textContent.trim());
    return true;
  };
  if (show()) return () => end?.();
  const stop = () => {
    clearTimeout(timer);
    editor.off("update", look);
  };
  const look = () => {
    if (placeOf(editor, id) === null) return;
    stop();
    show();
  };
  const timer = setTimeout(() => {
    stop();
    led.gone();
  }, ARRIVES_IN);
  editor.on("update", look);
  return () => {
    stop();
    end?.();
  };
}
