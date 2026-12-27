/**
 * Puts text on the clipboard. `false` when the browser refuses, and it offers no clipboard at all
 * to a page without HTTPS: whoever calls then shows the text selected, for the keys that copy.
 */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

/** What came of a press on a button that copies: nothing yet, a copy, or the text selected. */
export type CopyOutcome = "none" | "copied" | "selected";

/** What is said about each. */
export const copyOutcome: Record<CopyOutcome, string> = {
  none: "",
  copied: "Copied",
  selected: "Press Ctrl+C, or Cmd+C on a Mac, to copy.",
};
