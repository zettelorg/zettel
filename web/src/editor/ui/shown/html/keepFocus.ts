/**
 * The keyboard is the reader's. It goes into a frame when they have pressed the button of ours that
 * lies over it, and at no other time. What asks for it in the frame itself is switched off there
 * until then; a script that finds another way has it for the moment until this is called, and is
 * ended with it.
 */
export function keepFocus(
  frame: HTMLIFrameElement,
  isIn: () => boolean,
  onTaken: () => void,
): () => void {
  let last = document.activeElement;
  const look = () => {
    if (document.activeElement !== frame || isIn()) return;
    if (last instanceof HTMLElement && last.isConnected) last.focus({ preventScroll: true });
    else frame.blur();
    onTaken();
  };
  const onFocus = () => {
    if (document.activeElement !== frame) last = document.activeElement;
  };
  const onBlur = () => {
    look();
    // Some browsers say where the keyboard is only a moment after it has left.
    setTimeout(look);
  };
  document.addEventListener("focusin", onFocus);
  window.addEventListener("blur", onBlur);
  return () => {
    document.removeEventListener("focusin", onFocus);
    window.removeEventListener("blur", onBlur);
  };
}
