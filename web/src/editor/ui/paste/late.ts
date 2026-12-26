import { Selection } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";

import { showToast } from "@/ui";

import type { LazyCleaning } from "./lazy";

/** What of a paste or a drop is kept: the browser gives it only while that happens. */
export interface Held {
  html: string;
  text: string;
}

/** The plain text of a paste or a drop. */
export const plainOf = (data: DataTransfer | null): string => data?.getData("text/plain") ?? "";

/**
 * What a paste holds that can wait for the cleaning. `null` for one that came with files, which is
 * for whoever puts files on the page, and for one that holds neither text nor HTML.
 */
function heldOf(data: DataTransfer | null): Held | null {
  if (!data || data.files.length > 0) return null;
  const held = { html: data.getData("text/html"), text: plainOf(data) };
  return held.html === "" && held.text === "" ? null : held;
}

export const UNCLEANED = "What reads formatted text could not be loaded.";

/** A page that is closed by now, or may only be read, takes nothing. */
const takes = (view: EditorView): boolean => !view.isDestroyed && view.editable;

/** As a paste chooses for itself: the text where there is no HTML, and in code. */
function pasteNow(view: EditorView, { html, text }: Held): void {
  const isInCode = view.state.selection.$from.parent.type.spec.code === true;
  if (text !== "" && (html === "" || isInCode)) view.pasteText(text);
  else view.pasteHTML(html);
}

/** Without the cleaning, HTML of another program is not put on the page: its text is. */
function pasteUncleaned(view: EditorView, { html, text }: Held): void {
  if (text === "") {
    showToast({ title: "Nothing was pasted", description: UNCLEANED, tone: "danger" });
    return;
  }
  view.pasteText(text);
  if (html !== "") showToast({ title: "Pasted without its formatting", description: UNCLEANED });
}

/**
 * Pastes what was kept when the cleaning has come, where the selection is by then, in the way of
 * any other paste: every rule for pasted text applies, and it is one step to take back. Several
 * are pasted in the order they came in. When the cleaning cannot be fetched the plain text is
 * pasted, and the person is told that the formatting is gone.
 */
export function pasteLater(cleaning: LazyCleaning, view: EditorView, held: Held): void {
  cleaning.whenHere(
    () => {
      if (takes(view)) pasteNow(view, held);
    },
    () => {
      if (takes(view)) pasteUncleaned(view, held);
    },
  );
  cleaning.demand();
}

/**
 * Takes a paste that comes before the cleaning, to make it when that is here: a paste can be read
 * only while it happens. One with files is left to whoever takes files, and one in the middle of
 * a composition to the browser. Tells whether the paste was taken.
 */
export function pasteEarly(
  cleaning: LazyCleaning,
  view: EditorView,
  event: ClipboardEvent,
): boolean {
  if (cleaning.here() || !view.editable || view.composing) return false;
  const held = heldOf(event.clipboardData);
  if (!held) return false;
  event.preventDefault();
  pasteLater(cleaning, view, held);
  return true;
}

/**
 * HTML that was dropped before the cleaning is here: the caret goes where it was dropped, and from
 * there on it is a paste that waits.
 */
export function dropLater(
  cleaning: LazyCleaning,
  view: EditorView,
  event: DragEvent,
  html: string,
): void {
  const at = view.posAtCoords({ left: event.clientX, top: event.clientY });
  if (at) {
    const near = Selection.near(view.state.doc.resolve(at.pos));
    view.dispatch(view.state.tr.setSelection(near));
  }
  view.focus();
  pasteLater(cleaning, view, { html, text: plainOf(event.dataTransfer) });
}
