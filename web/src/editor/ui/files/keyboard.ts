import type { Editor } from "@tiptap/core";

import { focusStill } from "@/lib/focus";
import { focusText } from "../../focusText";
import { backToText } from "./controls";

/** Whether the keyboard is on nothing: the next key would start from the top of the page. */
const isFree = (): boolean => {
  const active = document.activeElement;
  return active === null || active === document.body;
};

/**
 * Follows the keyboard in the controls of one block, and calls `handOn` when the control that has
 * it goes away: "Cancel" when the file has arrived, "Try again" once it was pressed, the whole block
 * when somebody deletes it. A browser leaves the keyboard on nothing then. `byPointer`: the last
 * thing the person did in the block was done with a mouse or a finger. Returns how to stop, which
 * hands the keyboard on once more if the block still had it.
 */
export function keepKeyboard(mount: HTMLElement, handOn: (byPointer: boolean) => void): () => void {
  // The keyboard may be in the block already: on "Try again", which fetched what follows it here.
  let held: Element | null = mount.contains(document.activeElement) ? document.activeElement : null;
  let byPointer = false;
  const lost = () => {
    const had = held;
    held = null;
    if (had && isFree()) handOn(byPointer);
  };
  const onFocusIn = ({ target }: FocusEvent) => {
    held = target instanceof Element ? target : null;
  };
  // Leaving a control that stays where it is is nothing to mend. Some browsers say that a control
  // was left when it is taken away, and it is still there while they say so.
  const onFocusOut = ({ target }: FocusEvent) => {
    queueMicrotask(() => {
      if (held !== null && held === target && held.isConnected) held = null;
    });
  };
  const onPointer = () => {
    byPointer = true;
  };
  const onKey = () => {
    byPointer = false;
  };
  const observer = new MutationObserver(() => {
    if (held && !held.isConnected) lost();
  });
  observer.observe(mount, { childList: true, subtree: true });
  mount.addEventListener("focusin", onFocusIn);
  mount.addEventListener("focusout", onFocusOut);
  mount.addEventListener("pointerdown", onPointer, true);
  mount.addEventListener("keydown", onKey, true);
  return () => {
    observer.disconnect();
    mount.removeEventListener("focusin", onFocusIn);
    mount.removeEventListener("focusout", onFocusOut);
    mount.removeEventListener("pointerdown", onPointer, true);
    mount.removeEventListener("keydown", onKey, true);
    // After whatever takes the block away has been drawn.
    queueMicrotask(lost);
  };
}

/** The button that goes on with what the lost one began. Those on a picture are for the picture. */
const NEXT = "button:not(:disabled, .blk-align *)";

/** A block that holds a file, as its element in the text knows it. */
export interface Attended {
  editor: Editor;
  /** Where its controls are drawn. */
  mount: HTMLElement;
  getPos: () => number | undefined;
}

/**
 * Keeps the keyboard in a block whose control goes away. Whoever worked it by the keyboard goes on
 * with the button that stands in the block now, or with the block itself, chosen in the text;
 * whoever pressed it with the mouse goes on writing. A block that is gone leaves the keyboard to the
 * text. Returns how to stop.
 */
export function attend({ editor, mount, getPos }: Attended): () => void {
  return keepKeyboard(mount, (byPointer) => {
    if (editor.isDestroyed) return;
    const stays = mount.isConnected && !byPointer;
    const next = stays ? mount.querySelector<HTMLElement>(NEXT) : null;
    if (next) focusStill(next);
    else if (stays) backToText({ editor, getPos });
    else focusText(editor);
  });
}
